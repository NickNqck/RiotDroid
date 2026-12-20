use clap::{Parser, Subcommand};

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

fn main() {
    let cli = Cli::parse();
    let name = match cli.command.unwrap_or(Command::Run) {
        Command::Doctor => "doctor",
        Command::Setup => "setup",
        Command::Start => "start",
        Command::Stop => "stop",
        Command::Run => "run",
    };
    println!("La commande « {name} » n'est pas encore implémentée.");
}
