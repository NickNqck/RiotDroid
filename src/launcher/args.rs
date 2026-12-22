//! Arguments de `riotdroidw.exe`.

use std::ffi::OsString;

/// Ce que demande la ligne de commande.
#[derive(Clone, Debug, PartialEq)]
pub enum Args {
    /// Ouvrir la fenêtre, et ce compte s'il est donné (`--compte`).
    Window(Option<String>),
    /// Écrire la version et sortir.
    Version,
}

/// Lit les arguments, sans le nom du programme. Personne ne lirait une erreur :
/// ce qui est inconnu est ignoré.
pub fn parse(args: impl Iterator<Item = OsString>) -> Args {
    let mut args = args;
    let mut account = None;
    while let Some(arg) = args.next() {
        let arg = arg.to_string_lossy();
        if arg == "--version" {
            return Args::Version;
        }
        if arg == "--compte" {
            account = args.next().map(|name| name.to_string_lossy().into_owned());
        } else if let Some(name) = arg.strip_prefix("--compte=") {
            account = Some(name.to_string());
        }
    }
    Args::Window(account.filter(|name| !name.is_empty()))
}
