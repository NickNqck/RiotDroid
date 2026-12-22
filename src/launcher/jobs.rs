//! Lancer `riotdroid.exe` sans console et suivre sa fin.

use crate::launcher::model::Request;
use anyhow::Context;
use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// Posée sur le RiotDroid relancé après une mise à jour (`main.rs`) : héritée
/// par la fenêtre rouverte, elle empêcherait la recherche suivante.
const UPDATED_VAR: &str = "RIOTDROID_MAJ";

/// Comment lancer `riotdroid.exe` pour une demande.
pub struct Launch {
    pub args: Vec<OsString>,
    /// Texte à écrire sur son entrée ; sans lui, l'entrée est nulle.
    pub stdin: Option<String>,
    /// Dans une nouvelle console, où l'utilisateur lit et répond lui-même.
    pub console: bool,
}

/// La commande de `riotdroid.exe` qui répond à `request`. `file` est le fichier
/// de Riot Mobile, pour `InstallApp` seulement.
pub fn launch(request: &Request, file: Option<&Path>) -> Launch {
    let mut stdin = None;
    let mut console = false;
    let args: Vec<OsString> = match request {
        // Le nom est collé à l'option ou placé après `--` : il peut commencer
        // par « - ».
        Request::Open(name) => vec![format!("--compte={name}").into()],
        Request::Create(name) => vec![format!("--nouveau={name}").into()],
        Request::Remove(name) => {
            // La confirmation a été saisie dans la fenêtre : elle est redonnée
            // à la question de `riotdroid`.
            stdin = Some(format!("{name}\n"));
            vec![
                "compte".into(),
                "supprimer".into(),
                "--".into(),
                name.into(),
            ]
        }
        Request::InstallApp => {
            let mut args: Vec<OsString> = vec!["install".into(), "--".into()];
            args.extend(file.map(OsString::from));
            args
        }
        Request::Camera => vec!["camera".into(), "installer".into()],
        Request::Update => vec!["maj".into()],
        Request::Setup => {
            // Les licences de Google se lisent et s'acceptent à la main.
            console = true;
            vec!["setup".into(), "--attendre".into()]
        }
    };
    Launch {
        args,
        stdin,
        console,
    }
}

/// Un `riotdroid.exe` lancé. Le détruire ne l'arrête pas.
pub struct Job {
    pub request: Request,
    child: Child,
    /// Ses deux sorties ; absent s'il a sa propre console.
    output: Option<File>,
}

impl Job {
    /// Lance `program` pour `request`.
    pub fn start(program: &Path, request: Request, file: Option<&Path>) -> anyhow::Result<Job> {
        let launch = launch(&request, file);
        let failed = || format!("Impossible de lancer {}", program.display());
        let mut command = Command::new(program);
        command.args(&launch.args).env_remove(UPDATED_VAR);
        let output = if launch.console {
            // Entrée et sorties laissées à la nouvelle console.
            new_console(&mut command);
            None
        } else {
            // Un fichier, jamais un tube : la fenêtre fermée, un tube cassé
            // ferait planter Riot Mobile.
            let output = tempfile::tempfile().with_context(failed)?;
            command
                .stdout(output.try_clone().with_context(failed)?)
                .stderr(output.try_clone().with_context(failed)?)
                .stdin(if launch.stdin.is_some() {
                    Stdio::piped()
                } else {
                    Stdio::null()
                });
            no_window(&mut command);
            Some(output)
        };
        let mut child = command.spawn().with_context(failed)?;
        if let (Some(mut input), Some(text)) = (child.stdin.take(), launch.stdin) {
            // Un programme déjà fini ne lit rien : son code et sa sortie diront
            // pourquoi.
            let _ = input.write_all(text.as_bytes());
        }
        Ok(Job {
            request,
            child,
            output,
        })
    }

    /// Le code et la sortie du programme s'il est terminé, sans attendre.
    pub fn poll(&mut self) -> Option<(i32, String)> {
        let code = match self.child.try_wait() {
            Ok(None) => return None,
            // Sans code (arrêté par un signal) ou impossible à suivre : -1.
            Ok(Some(status)) => status.code().unwrap_or(-1),
            Err(_) => -1,
        };
        let mut bytes = Vec::new();
        if let Some(output) = &mut self.output {
            // Sortie illisible : il reste le code.
            let _ = output
                .rewind()
                .and_then(|()| output.read_to_end(&mut bytes));
        }
        Some((code, String::from_utf8_lossy(&bytes).into_owned()))
    }
}

#[cfg(windows)]
fn no_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn no_window(_command: &mut Command) {}

#[cfg(windows)]
fn new_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    command.creation_flags(CREATE_NEW_CONSOLE);
}

#[cfg(not(windows))]
fn new_console(_command: &mut Command) {}
