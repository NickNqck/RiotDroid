use anyhow::{bail, Context};
use clap::{Parser, Subcommand};
use directories::BaseDirs;
use riotdroid::account_ops;
use riotdroid::accounts::{accounts_path, Registry};
use riotdroid::apk;
use riotdroid::app;
use riotdroid::bench::{self, Bench};
use riotdroid::camera;
use riotdroid::camera_install;
use riotdroid::campaign::{self, Campaign};
use riotdroid::config::{default_config_path, unknown_key_text, Config};
use riotdroid::doctor::{run_doctor, Check};
use riotdroid::emulator;
use riotdroid::flow::{needs_setup, Hooks};
use riotdroid::installation::{
    after_install, before_uninstall, installed_dir, unreadable_config_warning, After, DataDirs,
};
use riotdroid::instance::{instance_path, is_open, join, Inbox, Instance, Role};
use riotdroid::launcher::jobs::hold_work;
use riotdroid::loader::Step;
use riotdroid::menu::{self, select_named, select_new, Selection};
use riotdroid::preload;
use riotdroid::prerequis::Ready;
use riotdroid::run_all;
use riotdroid::runner::SystemRunner;
use riotdroid::settings::settings_path;
use riotdroid::setup::run_setup;
use riotdroid::shortcut::{account_shortcuts, create_shortcut, remove_shortcut};
use riotdroid::state::{self, published, state_path, Phase, Publisher, State};
use riotdroid::switch::open_account;
use riotdroid::update::{self, Outcome};
use riotdroid::window::{with_window, OpenAccount, WindowScreen};
use std::cell::RefCell;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Posée sur le RiotDroid relancé après une mise à jour : il ne cherche pas.
const UPDATED_VAR: &str = "RIOTDROID_MAJ";
/// Attente maximale de la recherche au lancement.
const LAUNCH_SEARCH: Duration = Duration::from_secs(3);
/// Attente maximale de la recherche demandée par `riotdroid maj`.
const COMMAND_SEARCH: Duration = Duration::from_secs(15);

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
    /// Crée ce compte puis l'ouvre (c'est ce qu'utilise la fenêtre des comptes)
    #[arg(long, value_name = "NOM", hide = true, conflicts_with = "compte")]
    nouveau: Option<String>,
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
    /// Cherche et installe une mise à jour
    Maj,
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
    /// Ferme la fenêtre de Riot Mobile ouverte (c'est ce qu'utilise « Redémarrer Android »)
    #[command(hide = true)]
    Fermer,
    /// Démarre et affiche Riot Mobile (commande par défaut)
    Run,
    /// Banc d'essai : mesurer, alléger, nettoyer (sur une copie de l'appareil)
    #[command(hide = true)]
    Banc {
        #[command(subcommand)]
        action: BancAction,
    },
    /// Démarre Android à l'avance (c'est ce qu'utilise la fenêtre des comptes)
    #[command(hide = true)]
    Prechauffe,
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

/// Banc d'essai (commande cachée) : travaille toujours sur une copie de l'appareil.
#[derive(Subcommand)]
enum BancAction {
    /// Mesure l'ouverture du compte (médiane de N ouvertures)
    Mesurer {
        /// Compte à ouvrir pour la mesure
        #[arg(long)]
        compte: String,
        /// Nombre d'ouvertures
        #[arg(long, default_value_t = 5)]
        fois: u32,
        /// Démarrage à froid à chaque ouverture (sans reprise)
        #[arg(long)]
        froid: bool,
    },
    /// Cherche les applis inutiles pour Riot Mobile (essais gardés dans banc.csv)
    Alleger {
        /// Compte à ouvrir pour les essais
        #[arg(long)]
        compte: String,
    },
    /// Vérifie que la mise en veille ne perd rien, même après un arrêt brutal
    Surete {
        /// Compte à ouvrir pour les essais
        #[arg(long)]
        compte: String,
    },
    /// Ouvre le compte sur la copie, dans la fenêtre, pour l'essayer à la main
    Ouvrir {
        /// Compte à ouvrir
        #[arg(long)]
        compte: String,
        /// Sans la webcam RiotDroid
        #[arg(long)]
        sans_camera: bool,
    },
    /// Enchaîne tous les essais sans personne devant le PC
    Campagne {
        /// Compte à ouvrir pour les essais
        #[arg(long)]
        compte: String,
        /// Durée totale
        #[arg(long, default_value_t = 220)]
        minutes: u64,
    },
    /// Supprime la copie du banc
    Nettoyer,
}

#[derive(Subcommand)]
enum InstallationAction {
    /// Raccourcis des comptes et commande `riotdroid`, après la pose des fichiers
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
    /// Renomme un compte (ses données et sa connexion sont gardées)
    Renommer {
        /// Nom actuel du compte
        ancien: String,
        /// Nouveau nom
        nouveau: String,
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

/// Renomme un compte. Riot Mobile doit être fermé ; Android n'est pas touché.
fn rename_account(ancien: &str, nouveau: &str) -> i32 {
    exit_code((|| {
        if riotdroid_busy() {
            anyhow::bail!("Ferme d'abord Riot Mobile.");
        }
        let path = registry_path()?;
        let shortcuts = |old: &str, new: &str| -> anyhow::Result<()> {
            if account_shortcuts(&SystemRunner)?
                .iter()
                .any(|n| n.eq_ignore_ascii_case(old))
            {
                remove_shortcut(&SystemRunner, old)?;
                create_shortcut(&SystemRunner, &std::env::current_exe()?, Some(new))?;
            }
            Ok(())
        };
        let account = account_ops::rename(&path, ancien, nouveau, &shortcuts)?;
        println!("Compte renommé : « {} ».", account.name);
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

fn fermer() -> i32 {
    let Some(path) = riotdroid::instance::instance_path() else {
        eprintln!("✘ Aucun RiotDroid ouvert.");
        return 1;
    };
    match riotdroid::instance::ask_close(&path) {
        Ok(()) => 0,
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

/// Dossier de `comptes.toml`, `config.toml` et `maj.toml`.
fn config_dir() -> Option<PathBuf> {
    default_config_path().parent().map(Path::to_path_buf)
}

/// Vrai si un RiotDroid est ouvert.
fn riotdroid_open() -> bool {
    instance_path().is_some_and(|path| is_open(&path))
}

/// Vrai si un RiotDroid ouvert empêche un travail. Un Android prêt et sans
/// compte ne gêne pas : installer et supprimer s'en servent.
fn riotdroid_busy() -> bool {
    let ready = || {
        let (Some(state_file), Some(instance_file)) = (state_path(), instance_path()) else {
            return false;
        };
        state::read(&state_file, &instance_file).is_some_and(|s| s.phase == Phase::Ready)
    };
    riotdroid_open() && !ready()
}

/// Pose une question « (O/n) » dans le terminal.
fn ask_yes(question: &str) -> bool {
    print!("{question} ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).is_ok() && update::is_yes(&line)
}

fn say(line: &str) {
    println!("{line}");
}

/// Avant d'ouvrir RiotDroid : propose la nouvelle version, puis la caméra si
/// elle a changé. Rend le code de sortie s'il ne faut rien ouvrir ; après une
/// mise à jour, relance RiotDroid et ne revient pas.
fn before_run() -> Option<i32> {
    // Lu avant la mise à jour : ensuite, ce programme a changé de nom.
    let exe = std::env::current_exe().ok()?;
    update::clean_old(&exe);
    // Une configuration illisible est signalée par le lancement lui-même.
    let cfg = Config::load_or_default(&default_config_path()).ok()?;
    if !std::io::stdin().is_terminal() || riotdroid_open() {
        return None;
    }
    let config_dir = config_dir()?;
    if cfg.maj && installed_dir(&exe).is_some() && std::env::var_os(UPDATED_VAR).is_none() {
        let base = update::releases();
        let outcome = update::at_launch(
            update::current(),
            &|| update::fetch_latest(&base, LAUNCH_SEARCH),
            &config_dir,
            &ask_yes,
            &|latest| update::apply(&SystemRunner, &base, &exe, &config_dir, latest),
            &say,
        );
        match outcome {
            Outcome::Continue => {}
            Outcome::Stop => return Some(1),
            Outcome::Relaunch => match relaunch(&exe) {
                // Sorti ici : le RiotDroid relancé a déjà tout affiché, et
                // attendu Entrée s'il le fallait.
                Ok(code) => std::process::exit(code),
                Err(e) => return Some(exit_code(Err(e))),
            },
        }
    }
    let camera_dir = camera_install::install_dir().filter(|_| cfg.camera);
    if let Some(dir) = camera_dir {
        update::offer_camera(
            Some(camera_install::state(&dir)),
            &ask_yes,
            &|| camera_install::request_install(&SystemRunner, &exe, &dir),
            &say,
        );
    }
    None
}

/// Lance le nouveau `exe` avec les mêmes arguments, dans ce terminal, et rend
/// son code de sortie.
fn relaunch(exe: &Path) -> anyhow::Result<i32> {
    // Ctrl+C arrive aux deux : au nouveau d'agir, celui-ci ne fait qu'attendre.
    let _ = ctrlc::set_handler(|| {});
    let status = std::process::Command::new(exe)
        .args(std::env::args_os().skip(1))
        .env(UPDATED_VAR, "1")
        .status()
        .context("RiotDroid est à jour, mais n'a pas pu être relancé : ouvre-le de nouveau")?;
    Ok(status.code().unwrap_or(1))
}

/// `riotdroid maj` : cherche et installe, même une version refusée.
fn update_command() -> i32 {
    exit_code((|| {
        let exe = std::env::current_exe()?;
        if installed_dir(&exe).is_none() {
            bail!(
                "Cette copie n'a pas été posée par l'installateur : elle ne se met pas à jour \
                 toute seule."
            );
        }
        if riotdroid_open() {
            bail!("Ferme RiotDroid, puis relance « riotdroid maj ».");
        }
        let config_dir =
            config_dir().ok_or_else(|| anyhow::anyhow!("Dossier de configuration introuvable."))?;
        let base = update::releases();
        let latest = update::fetch_latest(&base, COMMAND_SEARCH)?;
        if latest.version <= update::current() {
            println!("RiotDroid est à jour ({}).", update::current());
            return Ok(());
        }
        update::apply(&SystemRunner, &base, &exe, &config_dir, &latest)?;
        println!("RiotDroid {} est installé.", latest.version);
        Ok(())
    })())
}

/// Comment le compte à ouvrir est désigné.
enum Choice<'a> {
    /// Menu de la console.
    Menu,
    /// `--compte <nom>`.
    Named(&'a str),
    /// `--nouveau <nom>`.
    New(&'a str),
}

/// De quoi annoncer où en est une session.
struct Stage<'a> {
    screen: &'a WindowScreen,
    /// Écrit la phase, et son compte, dans `etat.toml`.
    publish: &'a dyn Fn(Phase, Option<&str>),
}

/// Ce qui distingue `run` et `prechauffe` : le compte connu d'avance, ou demandé
/// plus tard. Appelés dans le fil de travail.
struct Steps<'a> {
    /// Le compte déjà choisi, nommé par un échec survenu avant son ouverture.
    /// Sans lui, ceux demandés pendant le démarrage d'Android sont suivis.
    chosen: Option<&'a Selection>,
    /// Android va démarrer.
    starting: &'a (dyn Fn(&Stage) + Sync),
    /// Android est prêt : le compte à ouvrir ; `None` : tout éteindre. Reçoit
    /// le dernier compte demandé pendant le démarrage, fenêtre encore ouverte.
    choose: &'a (dyn Fn(&Stage, Option<Selection>) -> Option<Selection> + Sync),
}

/// Démarre tout, ouvre le compte choisi, affiche Riot Mobile, puis éteint
/// l'émulateur qu'on a démarré. Publie où elle en est dans `etat.toml`, si
/// `instance` reçoit les demandes. Rend l'instance à la fin, donc après l'arrêt
/// de l'émulateur.
fn session(
    cfg: &Config,
    reg_path: PathBuf,
    instance: Option<Instance>,
    steps: &Steps<'_>,
) -> anyhow::Result<Ready> {
    // Seul celui qui reçoit les demandes publie son état.
    let publisher = instance
        .as_ref()
        .and_then(|_| state_path())
        .map(Publisher::new);
    let publish = |phase, account: Option<&str>| {
        if let Some(publisher) = &publisher {
            publisher.publish(&State {
                phase,
                account: account.map(str::to_string),
                message: None,
            });
        }
    };
    let inbox = instance.as_ref().map(|i| i.inbox.clone());
    let closing = {
        let inbox = inbox.clone();
        let publisher = publisher.clone();
        let published_closing = Arc::new(AtomicBool::new(false));
        move || {
            if let Some(inbox) = &inbox {
                inbox.close();
            }
            if let Some(publisher) = &publisher {
                if !published_closing.swap(true, Ordering::SeqCst) {
                    publisher.publish(&State {
                        phase: Phase::Closing,
                        account: None,
                        message: None,
                    });
                }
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
    let handler_publisher = publisher.clone();
    if let Err(e) = ctrlc::set_handler(move || {
        handler_closing();
        if let Err(e) = emulator::stop_if_installed(&SystemRunner, &handler_cfg) {
            eprintln!("✘ Arrêt de l'émulateur impossible : {e:#}");
        }
        // `exit` ne détruit pas la caméra : elle est fermée ici, comme à la
        // fermeture normale.
        camera::release_active_camera();
        // `exit` ne détruit pas non plus l'instance : son fichier est retiré
        // ici, comme l'état publié. Le verrou, lui, est rendu par Windows.
        if let Some(publisher) = &handler_publisher {
            publisher.clear();
        }
        if let Some(claim) = &handler_claim {
            claim.remove_file();
        }
        std::process::exit(130);
    }) {
        eprintln!("Ctrl+C ne pourra pas arrêter l'émulateur : {e}");
    }
    let chosen = Mutex::new(steps.chosen.cloned());
    let choose = |sel: &Selection| {
        *chosen.lock().unwrap_or_else(PoisonError::into_inner) = Some(sel.clone());
    };
    let android_ready = AtomicBool::new(false);
    // « Ouvrir » pendant qu'Android démarre : la fenêtre s'ouvre tout de suite.
    let follow_early = |screen: &WindowScreen, inbox: &Inbox| {
        let early = preload::follow_early(inbox, &android_ready, &|sel| {
            choose(sel);
            publish(Phase::Starting, Some(sel.name()));
            screen.show(Step::Android(Some(sel.name().to_string())));
        });
        if early.is_some() && screen.closed() {
            // Annulé : Android ne s'éteindra qu'une fois démarré.
            publish(Phase::Closing, None);
        }
        early
    };
    // La fenêtre tourne sur ce fil ; tout le reste se fait dans un autre.
    let result = with_window(settings_path(), inbox.clone(), |screen| {
        let stage = Stage {
            screen,
            publish: &publish,
        };
        let closed = screen.closed_check();
        let mut open: OpenAccount = {
            let (cfg, closed) = (cfg.clone(), closed.clone());
            Arc::new(move |sel: &Selection| {
                let shortcut =
                    |n: &str| create_shortcut(&SystemRunner, &std::env::current_exe()?, Some(n));
                open_account(&SystemRunner, &cfg, &reg_path, sel, &shortcut, &*closed)
            })
        };
        if let Some(publisher) = &publisher {
            open = published(open, publisher.clone(), closed);
        }
        std::thread::scope(|scope| {
            // Fini avec la boîte, que `closing` ferme quoi qu'il arrive.
            let follower = RefCell::new(None);
            run_all(
                &SystemRunner,
                cfg,
                &Hooks {
                    starting: &|| {
                        (steps.starting)(&stage);
                        if let (None, Some(inbox)) = (steps.chosen, &inbox) {
                            let screen = screen.clone();
                            let follow_early = &follow_early;
                            follower
                                .replace(Some(scope.spawn(move || follow_early(&screen, inbox))));
                        }
                    },
                    choose: &|| {
                        android_ready.store(true, Ordering::SeqCst);
                        let early = follower.take().and_then(|thread| {
                            thread
                                .join()
                                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                        });
                        if early.is_some() && screen.closed() {
                            return None;
                        }
                        let sel = (steps.choose)(&stage, early)?;
                        choose(&sel);
                        Some(sel)
                    },
                    closed: &|| {
                        let closed = screen.closed();
                        if !closed {
                            // Riot Mobile est lancé juste après.
                            screen.show(Step::App);
                        }
                        closed
                    },
                    window: &|c| {
                        // Fermée pendant le lancement : rien à annoncer.
                        if screen.closed() {
                            return Ok(());
                        }
                        publish(Phase::Open, c.account_name.as_deref());
                        screen.run(c, inbox.clone(), open.clone())
                    },
                    // Après un échec aussi, la fenêtre se ferme sans attendre
                    // l'arrêt d'Android.
                    closing: &|| {
                        closing();
                        screen.close();
                    },
                },
            )
        })
    })
    .and_then(|result| result);
    // Avant la destruction de l'instance, donc tant que le verrou est tenu.
    if let Some(publisher) = &publisher {
        let failed = result.as_ref().err().and_then(|e| {
            let chosen = chosen.into_inner().unwrap_or_else(PoisonError::into_inner);
            // Une demande acceptée avant l'échec n'aura pas d'autre réponse.
            let pending = chosen.or_else(|| inbox.as_ref().and_then(Inbox::close_and_take));
            preload::failure(pending, e)
        });
        match failed {
            Some(state) => publisher.publish(&state),
            None => publisher.clear(),
        }
    }
    result
}

/// Annonce l'ouverture de `sel`, dans l'état publié et dans la fenêtre.
fn open_step(stage: &Stage, sel: &Selection) {
    (stage.publish)(Phase::Opening, Some(sel.name()));
    stage.screen.show(Step::Account(sel.name().to_string()));
}

/// Démarre Android à l'avance, puis attend le compte que la fenêtre des comptes
/// demandera. Elle tient l'entrée de ce programme : une fois fermée sans compte
/// demandé, Android s'éteint, après le travail en cours s'il y en a un. Ne
/// fait rien si Android n'est pas installé ou si un RiotDroid est déjà ouvert.
fn preload_command() -> i32 {
    let window_closed = preload::watch(std::io::stdin());
    exit_code((|| {
        let cfg = Config::load_or_default(&default_config_path())?;
        if needs_setup(&cfg) {
            return Ok(());
        }
        let reg_path = registry_path()?;
        let instance_file = instance_path()
            .ok_or_else(|| anyhow::anyhow!("Dossier de configuration introuvable."))?;
        let instance = match Instance::start(&instance_file) {
            Ok(instance) => instance,
            Err(_) if is_open(&instance_file) => return Ok(()),
            Err(e) => return Err(e),
        };
        let inbox = instance.inbox.clone();
        let work = instance_file.with_file_name("travail.lock");
        session(
            &cfg,
            reg_path,
            Some(instance),
            &Steps {
                chosen: None,
                starting: &|stage| (stage.publish)(Phase::Warming, None),
                choose: &|stage, early| {
                    if let Some(sel) = early {
                        open_step(stage, &sel);
                        return Some(sel);
                    }
                    if let Ok(installed) = app::is_installed(&SystemRunner, &cfg) {
                        app::remember(&cfg, installed);
                    }
                    (stage.publish)(Phase::Ready, None);
                    // `travail.lock`, gardé jusqu'à ce que l'état publié refuse les
                    // travaux.
                    let held = RefCell::new(None);
                    let gone = || {
                        preload::gone(
                            window_closed.load(Ordering::SeqCst),
                            emulator::running(&cfg),
                            &work,
                            &held,
                        )
                    };
                    let Some(sel) = preload::wait_choice(&inbox, &gone) else {
                        (stage.publish)(Phase::Closing, None);
                        return None;
                    };
                    open_step(stage, &sel);
                    Some(sel)
                },
            },
        )
        .map(|_| ())
    })())
}

/// Choisit le compte selon `choice`. Si un RiotDroid est déjà ouvert, il le lui
/// transmet ; sinon il ouvre lui-même la session.
fn run(choice: Choice<'_>, double_click: bool) -> i32 {
    if let Some(code) = before_run() {
        return code;
    }
    let result =
        Config::load_or_default(&default_config_path()).and_then(|cfg| open_choice(&cfg, choice));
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

/// Ouvre le compte choisi sur l'appareil de `cfg`, ou le transmet au RiotDroid ouvert.
fn open_choice(cfg: &Config, choice: Choice<'_>) -> anyhow::Result<Ready> {
    for key in &cfg.unknown_keys {
        eprintln!("⚠ {}", unknown_key_text(key));
    }
    // Registre lu et compte choisi avant le démarrage de l'émulateur : un
    // compte inconnu ou un registre illisible n'allume rien.
    let reg_path = registry_path()?;
    let reg = Registry::load(&reg_path)?;
    let sel = match choice {
        Choice::Named(name) => select_named(&reg, name)?,
        Choice::New(name) => select_new(&reg, name)?,
        Choice::Menu => menu::choose(&reg, &mut std::io::stdin().lock(), &mut std::io::stdout())?,
    };
    let instance_file =
        instance_path().ok_or_else(|| anyhow::anyhow!("Dossier de configuration introuvable."))?;
    let name = sel.name();
    // Gardée jusqu'à la fin, donc jusqu'après l'arrêt de l'émulateur : un
    // compte lancé pendant la fermeture attend au lieu de démarrer trop tôt.
    let instance = match join(&instance_file, &sel, &|text| println!("{text}"))? {
        Role::Handed => {
            println!("RiotDroid est déjà ouvert : « {name} » s'y ouvre.");
            return Ok(Ready::Continue);
        }
        Role::First(instance) => Some(instance),
        Role::Alone(e) => {
            eprintln!("⚠ Changement de compte indisponible : {e:#}");
            None
        }
    };
    session(
        cfg,
        reg_path,
        instance,
        &Steps {
            chosen: Some(&sel),
            starting: &|stage| {
                (stage.publish)(Phase::Starting, Some(name));
                stage.screen.show(Step::Android(Some(name.to_string())));
            },
            choose: &|stage, _| {
                if stage.screen.closed() {
                    return None;
                }
                stage.screen.show(Step::Account(name.to_string()));
                Some(sel.clone())
            },
        },
    )
}

/// Installe Riot Mobile depuis `file`, en démarrant l'émulateur si besoin.
fn install(file: &Path) -> i32 {
    let result = Config::load_or_default(&default_config_path()).and_then(|cfg| {
        apk::ensure_ready(&cfg)?;
        emulator::with_running(&SystemRunner, &cfg, || {
            apk::install(&SystemRunner, &cfg, file)?;
            app::remember(&cfg, true);
            Ok(())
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
    println!("{}", menu::CLOSE_PROMPT);
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
}

fn main() {
    // Gardé jusqu'à la fin du programme. Sans effet dans un terminal.
    let _work = match hold_work(&riotdroid_busy) {
        Ok(work) => work,
        Err(e) => std::process::exit(exit_code(Err(e))),
    };
    let cli = Cli::parse();
    // Double-clic ou raccourci du bureau (sans commande) : la console reste
    // ouverte à la fin pour qu'on puisse lire un éventuel message d'erreur.
    let double_click = cli.command.is_none();
    let option = match (&cli.compte, &cli.nouveau) {
        (Some(_), _) => Some("--compte"),
        (None, Some(_)) => Some("--nouveau"),
        (None, None) => None,
    };
    if let Some(option) = option {
        if !matches!(cli.command, None | Some(Command::Run)) {
            eprintln!("✘ L'option {option} ne sert qu'au lancement : `riotdroid {option} <nom>`.");
            std::process::exit(2);
        }
    }
    let code = match cli.command.unwrap_or(Command::Run) {
        Command::Doctor => doctor(),
        Command::Setup { attendre } => setup(attendre),
        Command::Shortcut { compte } => shortcut(compte.as_deref()),
        Command::Camera { action } => camera_command(action),
        Command::Maj => update_command(),
        Command::Comptes => list_accounts(),
        Command::Compte {
            action: CompteAction::Ajouter { nom },
        } => add_account(&nom),
        Command::Compte {
            action: CompteAction::Supprimer { nom },
        } => remove_account(&nom),
        Command::Compte {
            action: CompteAction::Renommer { ancien, nouveau },
        } => rename_account(&ancien, &nouveau),
        Command::Banc { action } => banc(action),
        Command::Start => start(),
        Command::Stop => stop(),
        Command::Fermer => fermer(),
        Command::Run => {
            let choice = match (&cli.compte, &cli.nouveau) {
                (Some(name), _) => Choice::Named(name),
                (None, Some(name)) => Choice::New(name),
                (None, None) => Choice::Menu,
            };
            run(choice, double_click)
        }
        Command::Prechauffe => preload_command(),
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

/// Lance le banc d'essai : tout se passe sur une copie de l'appareil.
fn banc(action: BancAction) -> i32 {
    exit_code((|| {
        let cfg = Config::load_or_default(&default_config_path())?;
        bench::ensure_closed(riotdroid_open(), emulator::running(&cfg))?;
        let compte = match &action {
            BancAction::Nettoyer => {
                bench::remove_copy(&cfg)?;
                println!("Copie du banc supprimée.");
                return Ok(());
            }
            BancAction::Mesurer { compte, .. }
            | BancAction::Alleger { compte }
            | BancAction::Surete { compte }
            | BancAction::Campagne { compte, .. }
            | BancAction::Ouvrir { compte, .. } => compte,
        };
        let registry = registry_path()?;
        // Un compte inconnu ne copie rien.
        let account = match select_named(&Registry::load(&registry)?, compte)? {
            Selection::Existing(account) => account,
            Selection::New(name) => bail!("Compte « {name} » inconnu."),
        };
        println!("Préparation de la copie d'Android (plusieurs minutes la première fois)…");
        if let BancAction::Ouvrir { sans_camera, .. } = action {
            let copy = bench::ensure_copy(&cfg)?;
            let copy = Config {
                camera: copy.camera && !sans_camera,
                ..copy
            };
            return open_choice(&copy, Choice::Named(compte)).map(|_| ());
        }
        let copy_name = Config {
            avd_name: bench::copy_name(&cfg),
            ..cfg.clone()
        };
        if let Err(e) = ctrlc::set_handler(move || {
            if let Err(e) = emulator::stop_if_installed(&SystemRunner, &copy_name) {
                eprintln!("✘ Arrêt de l'émulateur impossible : {e:#}");
            }
            std::process::exit(130);
        }) {
            eprintln!("Ctrl+C ne pourra pas arrêter l'émulateur : {e}");
        }
        let bench = Bench {
            r: &SystemRunner,
            start: &emulator::start,
            sleep: &std::thread::sleep,
            registry: &registry,
            account: &account,
            ready_within: bench::READY_WITHIN,
            until: None,
        };
        let begin = Instant::now();
        let say = |text: &str| println!("[{:>3} min] {text}", begin.elapsed().as_secs() / 60);
        match action {
            BancAction::Mesurer { fois, froid, .. } => {
                let openings = bench.measure(&bench::ensure_copy(&cfg)?, fois, froid, &say)?;
                let all = |f: fn(&bench::Opening) -> Duration| {
                    let ms = openings.iter().map(|o| f(o).as_millis() as u64);
                    bench::median(ms.collect()).unwrap_or(0)
                };
                println!(
                    "Médiane de {} ouvertures : {} ms, dont Riot Mobile {} ms.",
                    openings.len(),
                    all(|o| o.total),
                    all(|o| o.app)
                );
            }
            BancAction::Alleger { .. } => {
                let found = bench.lighten(&cfg, &cfg.sdk_dir.join("banc.csv"), &say)?;
                println!(
                    "Désactivables ({}) : {}",
                    found.useless.len(),
                    found.useless.join(", ")
                );
                println!(
                    "Nécessaires ({}) : {}",
                    found.needed.len(),
                    found.needed.join(", ")
                );
                println!(
                    "Services Google, gardés : Riot Mobile {} sans eux.",
                    if found.google_needed {
                        "ne s'ouvre pas"
                    } else {
                        "s'ouvre"
                    }
                );
            }
            BancAction::Surete { .. } => {
                let copy = bench::ensure_copy(&cfg)?;
                bench.safety(&copy, &|child| kill_tree(child, &copy), &say)?;
                println!("Mise en veille sûre : les trois essais ont réussi.");
            }
            BancAction::Campagne { minutes, .. } => {
                campaign::keep_awake();
                let until = begin + Duration::from_secs(minutes * 60);
                let campaign = Campaign {
                    bench: Bench {
                        until: Some(until),
                        ..bench
                    },
                    real: &cfg,
                    kill: &|child| kill_tree(child, &cfg),
                    say: &say,
                    until,
                };
                // Un peu plus de la moitié du temps reste aux applis.
                campaign.run(begin + Duration::from_secs(minutes * 60 * 45 / 100));
                say("Campagne terminée.");
            }
            BancAction::Ouvrir { .. } | BancAction::Nettoyer => {}
        }
        Ok(())
    })())
}

/// Tue l'émulateur sans prévenir, comme une coupure, et attend la fin de tous ses
/// programmes : `emulator.exe` n'est que le lanceur de la machine virtuelle.
fn kill_tree(child: &mut std::process::Child, cfg: &Config) {
    #[cfg(windows)]
    {
        let pid = child.id().to_string();
        let args = ["/F", "/T", "/PID", &pid].map(std::ffi::OsStr::new);
        let _ =
            riotdroid::runner::CommandRunner::run(&SystemRunner, Path::new("taskkill"), &args, &[]);
    }
    let _ = child.kill();
    let _ = child.wait();
    let deadline = Instant::now() + Duration::from_secs(30);
    while emulator::running(cfg) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    /// Chaque commande visible du terminal, avec le bouton qui la remplace dans la
    /// fenêtre (« la liste » : rien à cliquer, la liste est là).
    const IN_WINDOW: &[(&str, &str)] = &[
        ("doctor", "Vérifier l'ordinateur"),
        ("setup", "Réparer Android"),
        ("shortcut", "Recréer le raccourci du bureau"),
        ("camera installer", "Installer la caméra"),
        ("camera desinstaller", "Retirer la caméra"),
        ("maj", "Chercher une mise à jour"),
        ("comptes", "la liste"),
        ("compte ajouter", "Ajouter un compte"),
        ("compte renommer", "Renommer"),
        ("compte supprimer", "Supprimer"),
        ("start", "Préparer Android à l'avance"),
        ("stop", "Éteindre Android"),
        ("run", "Ouvrir"),
        ("install", "Installer Riot Mobile…"),
    ];

    /// Les commandes visibles, « camera installer » pour une sous-commande.
    fn visible(cmd: &clap::Command, prefix: &str, out: &mut Vec<String>) {
        for sub in cmd.get_subcommands() {
            let name = sub.get_name();
            if sub.is_hide_set() || name == "help" {
                continue;
            }
            let full = format!("{prefix}{name}");
            if sub.has_subcommands() {
                visible(sub, &format!("{full} "), out);
            } else {
                out.push(full);
            }
        }
    }

    #[test]
    fn every_visible_command_has_its_button() {
        let mut found = Vec::new();
        visible(&Cli::command(), "", &mut found);
        found.sort();
        let mut known: Vec<String> = IN_WINDOW.iter().map(|(c, _)| c.to_string()).collect();
        known.sort();
        assert_eq!(found, known);
    }
}
