use clap::{Parser, Subcommand};
use riotdroid::config::{default_config_path, Config};
use riotdroid::doctor::{run_doctor, Check};
use riotdroid::emulator;
use riotdroid::runner::SystemRunner;
use riotdroid::setup::run_setup;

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
    /// Démarre l'émulateur
    Start,
    /// Arrête l'émulateur
    Stop,
    /// Démarre et affiche Riot Mobile (commande par défaut)
    Run,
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

fn main() {
    let cli = Cli::parse();
    let name = match cli.command.unwrap_or(Command::Run) {
        Command::Doctor => std::process::exit(doctor()),
        Command::Setup => std::process::exit(setup()),
        Command::Start => std::process::exit(start()),
        Command::Stop => std::process::exit(stop()),
        Command::Run => "run",
    };
    println!("La commande « {name} » n'est pas encore implémentée.");
}
