use clap::{Parser, Subcommand};
use riotdroid::apk;
use riotdroid::camera;
use riotdroid::config::{default_config_path, Config};
use riotdroid::doctor::{run_doctor, Check};
use riotdroid::emulator;
use riotdroid::run_all;
use riotdroid::runner::SystemRunner;
use riotdroid::setup::run_setup;
use riotdroid::shortcut::create_shortcut;
use riotdroid::window::run_window;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    name = "riotdroid",
    version,
    about = "Riot Mobile sur PC via l'émulateur Android officiel"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Vérifie la machine (virtualisation, Java, SDK)
    Doctor,
    /// Installe le SDK Android et crée l'appareil virtuel
    Setup,
    /// Crée le raccourci RiotDroid sur le bureau
    Shortcut,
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

fn setup() -> i32 {
    let result = Config::load_or_default(&default_config_path())
        .and_then(|cfg| run_setup(&SystemRunner, &cfg));
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("✘ {e:#}");
            1
        }
    }
}

fn shortcut() -> i32 {
    let result = std::env::current_exe()
        .map_err(anyhow::Error::from)
        .and_then(|exe| create_shortcut(&SystemRunner, &exe));
    match result {
        Ok(lnk) => {
            println!("Raccourci créé : {}", lnk.display());
            0
        }
        Err(e) => {
            eprintln!("✘ {e:#}");
            1
        }
    }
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

/// Démarre tout, affiche Riot Mobile, puis éteint l'émulateur qu'on a démarré.
fn run() -> i32 {
    let result = Config::load_or_default(&default_config_path()).and_then(|cfg| {
        // Ctrl+C ou fermeture de la console : arrête notre appareil virtuel (sans
        // effet s'il ne tourne pas, ni si adb n'est pas encore installé), ferme
        // l'instance OBS de RiotDroid, puis quitte avec le code habituel 130.
        let handler_cfg = cfg.clone();
        if let Err(e) = ctrlc::set_handler(move || {
            if let Err(e) = emulator::stop_if_installed(&SystemRunner, &handler_cfg) {
                eprintln!("✘ Arrêt de l'émulateur impossible : {e:#}");
            }
            // `exit` ne détruit pas la caméra : fermeture de l'instance OBS et
            // remise du choix de l'utilisateur, comme à la fermeture normale.
            camera::release_active_camera();
            std::process::exit(130);
        }) {
            eprintln!("Ctrl+C ne pourra pas arrêter l'émulateur : {e}");
        }
        run_all(&SystemRunner, &cfg, &run_window)
    });
    match result {
        Ok(()) => 0,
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
    let double_click = std::env::args_os().len() <= 1;
    let cli = Cli::parse();
    let code = match cli.command.unwrap_or(Command::Run) {
        Command::Doctor => doctor(),
        Command::Setup => setup(),
        Command::Shortcut => shortcut(),
        Command::Start => start(),
        Command::Stop => stop(),
        Command::Run => run(),
        Command::Install { fichier } => install(&fichier),
    };
    if double_click {
        wait_for_enter();
    }
    std::process::exit(code);
}
