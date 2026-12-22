use clap::{Parser, Subcommand};
use directories::BaseDirs;
use riotdroid::account_ops;
use riotdroid::accounts::{accounts_path, Registry};
use riotdroid::apk;
use riotdroid::camera;
use riotdroid::camera_install;
use riotdroid::config::{default_config_path, Config};
use riotdroid::doctor::{run_doctor, Check};
use riotdroid::emulator;
use riotdroid::installation::{
    after_install, before_uninstall, unreadable_config_warning, After, DataDirs,
};
use riotdroid::instance::{instance_path, join, Role};
use riotdroid::menu::{self, select_named, Selection};
use riotdroid::prerequis::Ready;
use riotdroid::run_all;
use riotdroid::runner::SystemRunner;
use riotdroid::setup::run_setup;
use riotdroid::shortcut::{create_shortcut, remove_shortcut};
use riotdroid::switch::open_account;
use riotdroid::window::{run_window, OpenAccount};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Parser)]
#[command(
    name = "riotdroid",
    version,
    about = "Riot Mobile sur PC via l'émulateur Android officiel"
)]
struct Cli {
    /// Ouvre directement ce compte Riot, sans menu (c'est ce qu'utilisent les
    /// raccourcis des comptes)
    #[arg(long = "compte", value_name = "NOM")]
    compte: Option<String>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Vérifie la machine (virtualisation, Java, SDK)
    Doctor,
    /// Installe le SDK Android et crée l'appareil virtuel
    Setup {
        /// Attend Entrée à la fin (console ouverte par l'installateur)
        #[arg(long, hide = true)]
        attendre: bool,
    },
    /// Crée le raccourci RiotDroid (ou celui d'un compte) sur le bureau
    Shortcut {
        /// Compte du raccourci (sans ce choix : raccourci du menu)
        #[arg(long = "compte")]
        compte: Option<String>,
    },
    /// Installe ou retire la webcam « RiotDroid Camera »
    Camera {
        #[command(subcommand)]
        action: CameraAction,
    },
    /// Liste les comptes Riot
    Comptes,
    /// Ajoute ou supprime un compte Riot
    Compte {
        #[command(subcommand)]
        action: CompteAction,
    },
    /// Démarre l'émulateur
    Start,
    /// Arrête l'émulateur
    Stop,
    /// Démarre et affiche Riot Mobile (commande par défaut)
    Run,
    /// Installe Riot Mobile depuis un fichier .apk, .xapk ou .apkm
    Install {
        /// Fichier téléchargé (.apk, .xapk ou .apkm)
        fichier: PathBuf,
    },
    /// Commandes de l'installateur
    #[command(hide = true)]
    Installation {
        #[command(subcommand)]
        action: InstallationAction,
    },
}

#[derive(Subcommand)]
enum InstallationAction {
    /// Raccourcis et commande `riotdroid`, après la pose des fichiers
    Apres,
    /// Retrait avant la désinstallation
    Retrait {
        /// Efface aussi Android et les comptes
        #[arg(long)]
        donnees: bool,
    },
}

#[derive(Subcommand)]
enum CameraAction {
    /// Installe la webcam (demande les droits administrateur)
    Installer {
        /// Partie administrateur, lancée par RiotDroid lui-même
        #[arg(long, hide = true)]
        eleve: bool,
    },
    /// Retire la webcam (demande les droits administrateur)
    Desinstaller {
        /// Partie administrateur, lancée par RiotDroid lui-même
        #[arg(long, hide = true)]
        eleve: bool,
    },
}

#[derive(Subcommand)]
enum CompteAction {
    /// Ajoute un compte (et son raccourci sur le bureau)
    Ajouter {
        /// Nom du compte
        nom: String,
    },
    /// Supprime un compte et toutes ses données
    Supprimer {
        /// Nom du compte
        nom: String,
    },
}

/// Code de sortie : 0 si tout va bien, sinon l'erreur affichée et 1.
fn exit_code(result: anyhow::Result<()>) -> i32 {
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("✘ {e:#}");
            1
        }
    }
}

fn registry_path() -> anyhow::Result<PathBuf> {
    accounts_path().ok_or_else(|| anyhow::anyhow!("Dossier de configuration introuvable."))
}

fn doctor() -> i32 {
    let cfg = match Config::load_or_default(&default_config_path()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("✘ {e:#}");
            return 1;
        }
    };
    let mut failed = false;
    for check in run_doctor(&SystemRunner, &cfg) {
        match check {
            Check::Ok(text) => println!("✔ {text}"),
            Check::Fail { what, fix } => {
                failed = true;
                println!("✘ {what}\n    → {fix}");
            }
            Check::Warn { what, fix } => println!("⚠ {what}\n    → {fix}"),
        }
    }
    if failed {
        2
    } else {
        0
    }
}

fn setup(wait: bool) -> i32 {
    let result = Config::load_or_default(&default_config_path())
        .and_then(|cfg| run_setup(&SystemRunner, &cfg));
    let code = exit_code(result.map(|_| ()));
    if wait {
        wait_for_enter();
    }
    code
}

fn shortcut(account: Option<&str>) -> i32 {
    exit_code((|| {
        // Nom exact du registre ; un compte inconnu est une erreur.
        let exact = match account {
            None => None,
            Some(name) => match Registry::load(&registry_path()?)?.find(name) {
                Some(a) => Some(a.name.clone()),
                None => anyhow::bail!("Compte « {name} » inconnu."),
            },
        };
        let exe = std::env::current_exe()?;
        let lnk = create_shortcut(&SystemRunner, &exe, exact.as_deref())?;
        println!("Raccourci créé : {}", lnk.display());
        Ok(())
    })())
}

/// Appelée par l'installateur : 0 fait, 1 échec partiel, 3 autre copie trouvée.
fn installation_after() -> i32 {
    let mut code = 0;
    // Registre illisible : compté comme vide, et jamais touché.
    let reg = registry_path()
        .and_then(|path| Registry::load(&path))
        .unwrap_or_else(|e| {
            code = exit_code(Err(e));
            Registry::default()
        });
    let home = BaseDirs::new().map(|d| d.home_dir().to_path_buf());
    let done = std::env::current_exe()
        .map_err(anyhow::Error::from)
        .and_then(|exe| after_install(&SystemRunner, &exe, &reg, home.as_deref()));
    match done {
        Ok(After::Done) => code,
        Ok(After::OtherCopy(copy)) => {
            println!("Autre copie de RiotDroid : {}", copy.display());
            if code == 0 {
                3
            } else {
                code
            }
        }
        Err(e) => exit_code(Err(e)),
    }
}

/// Appelée par le désinstalleur : 0, ou 1 s'il y a des avertissements.
fn installation_removal(erase: bool) -> i32 {
    let mut warnings = Vec::new();
    // Rien ne bloque la désinstallation : illisible, on continue sans.
    let cfg = Config::load_or_default(&default_config_path()).unwrap_or_else(|e| {
        warnings.push(unreadable_config_warning(&e, erase));
        Config::default()
    });
    let reg = registry_path()
        .and_then(|path| Registry::load(&path))
        .unwrap_or_else(|e| {
            warnings.push(format!("{e:#}"));
            Registry::default()
        });
    let data = BaseDirs::new().map(|d| DataDirs {
        local: d.data_local_dir().join("RiotDroid"),
        roaming: d.config_dir().join("RiotDroid"),
    });
    if erase && data.is_none() {
        warnings.push("Dossiers de données introuvables : rien n'est effacé.".to_string());
    }
    match std::env::current_exe() {
        Ok(exe) => warnings.extend(before_uninstall(
            &SystemRunner,
            &cfg,
            &exe,
            &reg,
            data.as_ref().filter(|_| erase),
        )),
        Err(e) => warnings.push(e.to_string()),
    }
    for warning in &warnings {
        eprintln!("⚠ {warning}");
    }
    i32::from(!warnings.is_empty())
}

/// Installe ou retire la webcam : relance RiotDroid en administrateur, qui fait
/// le travail (`eleve`).
fn camera_command(action: CameraAction) -> i32 {
    let (install, elevated) = match action {
        CameraAction::Installer { eleve } => (true, eleve),
        CameraAction::Desinstaller { eleve } => (false, eleve),
    };
    let code = exit_code((|| {
        let dir = camera_install::install_dir()
            .ok_or_else(|| anyhow::anyhow!("La caméra n'est disponible que sous Windows."))?;
        match (install, elevated) {
            (true, true) => camera_install::install_files(&SystemRunner, &dir),
            (false, true) => camera_install::uninstall_files(&SystemRunner, &dir),
            (true, false) => {
                camera_install::request_install(&SystemRunner, &std::env::current_exe()?, &dir)?;
                println!("Caméra RiotDroid installée.");
                Ok(())
            }
            (false, false) => {
                camera_install::request_uninstall(&SystemRunner, &std::env::current_exe()?, &dir)?;
                let data = camera_install::program_data();
                for line in camera_install::uninstall_report(&dir, data.as_deref()) {
                    println!("{line}");
                }
                Ok(())
            }
        }
    })());
    // La fenêtre administrateur se ferme à la fin : l'erreur doit rester lisible.
    if elevated && code != 0 {
        wait_for_enter();
    }
    code
}

/// Affiche les comptes du registre.
fn list_accounts() -> i32 {
    exit_code((|| {
        let reg = Registry::load(&registry_path()?)?;
        if reg.accounts.is_empty() {
            println!("Aucun compte.");
        }
        for a in &reg.accounts {
            println!("{}", a.name);
        }
        Ok(())
    })())
}

/// Ajoute un compte, en démarrant l'émulateur si besoin (après les vérifications).
fn add_account(name: &str) -> i32 {
    exit_code((|| {
        let cfg = Config::load_or_default(&default_config_path())?;
        let path = registry_path()?;
        account_ops::check_new_name(&path, name)?;
        apk::ensure_ready(&cfg)?;
        let shortcut = |n: &str| create_shortcut(&SystemRunner, &std::env::current_exe()?, Some(n));
        let account = emulator::with_running(&SystemRunner, &cfg, || {
            account_ops::add(&SystemRunner, &cfg, &path, name, &shortcut)
        })?;
        println!("Compte « {} » ajouté.", account.name);
        Ok(())
    })())
}

/// Lit une ligne de la console après la question ; vrai si c'est le nom exact.
fn ask_exact_name(prompt: &str, exact: &str) -> bool {
    print!("{prompt}");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line).is_err() {
        return false;
    }
    account_ops::typed_confirms(&line, exact)
}

/// Supprime un compte : confirmation d'abord, émulateur démarré ensuite.
fn remove_account(name: &str) -> i32 {
    exit_code((|| {
        let cfg = Config::load_or_default(&default_config_path())?;
        let path = registry_path()?;
        // Le nom à taper est le nom exact du registre, cité dans la question.
        let exact = Registry::load(&path)?
            .find(name)
            .map(|a| a.name.clone())
            .unwrap_or_default();
        let confirm = |prompt: &str| ask_exact_name(prompt, &exact);
        let Some(account) = account_ops::confirm_removal(&path, name, &confirm)? else {
            return Ok(());
        };
        apk::ensure_ready(&cfg)?;
        let unshortcut = |n: &str| remove_shortcut(&SystemRunner, n);
        emulator::with_running(&SystemRunner, &cfg, || {
            account_ops::remove_confirmed(&SystemRunner, &cfg, &path, &account, &unshortcut)
        })?;
        println!("Compte « {} » supprimé.", account.name);
        Ok(())
    })())
}

fn start() -> i32 {
    let result = Config::load_or_default(&default_config_path())
        .and_then(|cfg| emulator::start(&SystemRunner, &cfg));
    match result {
        // Le processus de l'émulateur continue de tourner : on lâche seulement le handle.
        Ok(Some(child)) => {
            drop(child);
            println!("Émulateur démarré.");
            0
        }
        Ok(None) => {
            println!("Émulateur déjà démarré.");
            0
        }
        Err(e) => {
            eprintln!("✘ {e:#}");
            1
        }
    }
}

fn stop() -> i32 {
    let result = Config::load_or_default(&default_config_path())
        .and_then(|cfg| emulator::stop(&SystemRunner, &cfg));
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("✘ {e:#}");
            1
        }
    }
}

/// Choisit le compte (`account`, sinon menu de la console). Si un RiotDroid est
/// déjà ouvert, il le lui transmet ; sinon il démarre tout, affiche Riot Mobile,
/// puis éteint l'émulateur qu'on a démarré.
fn run(account: Option<&str>, double_click: bool) -> i32 {
    let result = Config::load_or_default(&default_config_path()).and_then(|cfg| {
        // Registre lu et compte choisi avant le démarrage de l'émulateur : un
        // compte inconnu ou un registre illisible n'allume rien.
        let reg_path = registry_path()?;
        let reg = Registry::load(&reg_path)?;
        let sel = match account {
            Some(name) => select_named(&reg, name)?,
            None => menu::choose(&reg, &mut std::io::stdin().lock(), &mut std::io::stdout())?,
        };
        let instance_file = instance_path()
            .ok_or_else(|| anyhow::anyhow!("Dossier de configuration introuvable."))?;
        // Gardée jusqu'à la fin, donc jusqu'après l'arrêt de l'émulateur : un
        // compte lancé pendant la fermeture attend au lieu de démarrer trop tôt.
        let instance = match join(&instance_file, &sel, &|text| println!("{text}"))? {
            Role::Handed => {
                let name = match &sel {
                    Selection::Existing(account) => &account.name,
                    Selection::New(name) => name,
                };
                println!("RiotDroid est déjà ouvert : « {name} » s'y ouvre.");
                return Ok(Ready::Continue);
            }
            Role::First(instance) => Some(instance),
            Role::Alone(e) => {
                eprintln!("⚠ Changement de compte indisponible : {e:#}");
                None
            }
        };
        let inbox = instance.as_ref().map(|i| i.inbox.clone());
        let closing = {
            let inbox = inbox.clone();
            move || {
                if let Some(inbox) = &inbox {
                    inbox.close();
                }
            }
        };
        // Ctrl+C : arrête notre appareil virtuel (sans effet s'il ne tourne pas,
        // ni si adb n'est pas encore installé), ferme la caméra (l'assistant,
        // lancé sans console, ne reçoit pas Ctrl+C), puis quitte avec le code
        // habituel 130. À la fermeture de la console, ce code est aussi appelé,
        // mais Windows peut couper le processus avant la fin : rien n'est
        // garanti (`riotdroid stop` arrête alors l'émulateur).
        let handler_cfg = cfg.clone();
        let handler_closing = closing.clone();
        let handler_claim = instance.as_ref().map(|i| i.claim());
        if let Err(e) = ctrlc::set_handler(move || {
            handler_closing();
            if let Err(e) = emulator::stop_if_installed(&SystemRunner, &handler_cfg) {
                eprintln!("✘ Arrêt de l'émulateur impossible : {e:#}");
            }
            // `exit` ne détruit pas la caméra : elle est fermée ici, comme à la
            // fermeture normale.
            camera::release_active_camera();
            // `exit` ne détruit pas non plus l'instance : son fichier est retiré
            // ici. Le verrou, lui, est rendu par Windows.
            if let Some(claim) = &handler_claim {
                claim.remove_file();
            }
            std::process::exit(130);
        }) {
            eprintln!("Ctrl+C ne pourra pas arrêter l'émulateur : {e}");
        }
        let open_cfg = cfg.clone();
        let open: OpenAccount = Arc::new(move |sel: &Selection| {
            let shortcut =
                |n: &str| create_shortcut(&SystemRunner, &std::env::current_exe()?, Some(n));
            open_account(&SystemRunner, &open_cfg, &reg_path, sel, &shortcut)
        });
        let window = |c: &Config| run_window(c, inbox.clone(), open.clone());
        run_all(&SystemRunner, &cfg, &window, &sel, &closing)
    });
    match result {
        Ok(ready) => {
            // Console ouverte par un double-clic : la demande de redémarrage
            // doit rester lisible.
            if double_click && ready == Ready::Reboot {
                wait_for_enter();
            }
            0
        }
        Err(e) => {
            eprintln!("✘ {e:#}");
            1
        }
    }
}

/// Installe Riot Mobile depuis `file`, en démarrant l'émulateur si besoin.
fn install(file: &Path) -> i32 {
    let result = Config::load_or_default(&default_config_path()).and_then(|cfg| {
        apk::ensure_ready(&cfg)?;
        emulator::with_running(&SystemRunner, &cfg, || {
            apk::install(&SystemRunner, &cfg, file)
        })
    });
    match result {
        Ok(()) => {
            println!("Riot Mobile installé pour tous les comptes.");
            0
        }
        Err(e) => {
            eprintln!("✘ {e:#}");
            1
        }
    }
}

/// Garde la console ouverte (double-clic) jusqu'à ce que l'utilisateur appuie sur Entrée.
fn wait_for_enter() {
    println!("Appuie sur Entrée pour fermer.");
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
}

fn main() {
    let cli = Cli::parse();
    // Double-clic ou raccourci du bureau (sans commande) : la console reste
    // ouverte à la fin pour qu'on puisse lire un éventuel message d'erreur.
    let double_click = cli.command.is_none();
    if cli.compte.is_some() && !matches!(cli.command, None | Some(Command::Run)) {
        eprintln!("✘ L'option --compte ne sert qu'au lancement : `riotdroid --compte <nom>`.");
        std::process::exit(2);
    }
    let code = match cli.command.unwrap_or(Command::Run) {
        Command::Doctor => doctor(),
        Command::Setup { attendre } => setup(attendre),
        Command::Shortcut { compte } => shortcut(compte.as_deref()),
        Command::Camera { action } => camera_command(action),
        Command::Comptes => list_accounts(),
        Command::Compte {
            action: CompteAction::Ajouter { nom },
        } => add_account(&nom),
        Command::Compte {
            action: CompteAction::Supprimer { nom },
        } => remove_account(&nom),
        Command::Start => start(),
        Command::Stop => stop(),
        Command::Run => run(cli.compte.as_deref(), double_click),
        Command::Install { fichier } => install(&fichier),
        Command::Installation {
            action: InstallationAction::Apres,
        } => installation_after(),
        Command::Installation {
            action: InstallationAction::Retrait { donnees },
        } => installation_removal(donnees),
    };
    // Fermeture normale : rien à lire, la console se ferme toute seule.
    if double_click && code != 0 {
        wait_for_enter();
    }
    std::process::exit(code);
}
