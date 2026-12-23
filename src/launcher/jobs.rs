//! Lancer `riotdroid.exe` (ou le désinstalleur) sans console et suivre sa fin.

use crate::instance::lock;
use crate::launcher::model::{Request, BUSY, CLOSE_FIRST};
use anyhow::{bail, Context};
use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Posée sur le RiotDroid relancé après une mise à jour (`main.rs`) : héritée
/// par la fenêtre rouverte, elle empêcherait la recherche suivante.
const UPDATED_VAR: &str = "RIOTDROID_MAJ";

/// Posée par la fenêtre seulement, pour un travail qui interdit tout le reste :
/// le chemin de `travail.lock`, que `riotdroid.exe` tient alors jusqu'à sa fin,
/// même si la fenêtre se ferme.
const WORK_VAR: &str = "RIOTDROID_TRAVAIL";
/// Attente maximale de ce verrou : la fenêtre le rend juste après le lancement,
/// et une seconde fenêtre le garde le temps de lancer un compte.
const WORK_WAIT: Duration = Duration::from_secs(10);
const LOCK_PAUSE: Duration = Duration::from_millis(20);

/// `lock`, réessayé pendant `wait` : regarder si un verrou est tenu le prend
/// pendant un instant.
pub fn lock_within(path: &Path, wait: Duration) -> std::io::Result<Option<File>> {
    let deadline = Instant::now() + wait;
    loop {
        match lock(path) {
            Ok(None) if Instant::now() < deadline => thread::sleep(LOCK_PAUSE),
            result => return result,
        }
    }
}

/// Au départ de `riotdroid.exe` : le verrou à garder jusqu'à sa fin si la fenêtre
/// l'a lancé pour un travail, `None` sinon (terminal, ouverture d'un compte).
/// Erreur si un autre travail dure, ou si `riot_open` (un compte s'est ouvert
/// entre-temps). À appeler avant de créer un fil : la variable est retirée, pour
/// qu'aucun programme lancé ensuite n'en hérite.
pub fn hold_work(riot_open: &dyn Fn() -> bool) -> anyhow::Result<Option<File>> {
    let Some(path) = std::env::var_os(WORK_VAR) else {
        return Ok(None);
    };
    std::env::remove_var(WORK_VAR);
    let work = match lock_within(Path::new(&path), WORK_WAIT) {
        Ok(None) => bail!("{BUSY}"),
        Ok(work) => work,
        // Sans verrou possible (dossier protégé), le travail se fait quand même.
        Err(_) => None,
    };
    if riot_open() {
        bail!("{CLOSE_FIRST}");
    }
    Ok(work)
}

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
        // Le programme est alors `Desinstaller.exe`.
        Request::Uninstall => Vec::new(),
        Request::Rename { account, new } => vec![
            "compte".into(),
            "renommer".into(),
            "--".into(),
            account.into(),
            new.into(),
        ],
        Request::Shortcut(None) => vec!["shortcut".into()],
        Request::Shortcut(Some(name)) => vec!["shortcut".into(), format!("--compte={name}").into()],
        Request::CameraRemove => vec!["camera".into(), "desinstaller".into()],
        Request::Stop => vec!["stop".into()],
        Request::Doctor => vec!["doctor".into()],
        Request::Restart(_) => vec!["fermer".into()],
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
    /// Lance `program` pour `request`. `work` : le verrou qu'il doit tenir
    /// jusqu'à sa fin (`hold_work`).
    pub fn start(
        program: &Path,
        request: Request,
        file: Option<&Path>,
        work: Option<&Path>,
    ) -> anyhow::Result<Job> {
        let launch = launch(&request, file);
        let failed = || format!("Impossible de lancer {}", program.display());
        let mut command = Command::new(program);
        command.args(&launch.args).env_remove(UPDATED_VAR);
        match work {
            Some(path) => command.env(WORK_VAR, path),
            None => command.env_remove(WORK_VAR),
        };
        let output = if launch.console {
            // Entrée et sorties laissées à la nouvelle console.
            new_console(&mut command);
            None
        } else {
            command.stdin(if launch.stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            });
            Some(without_console(&mut command).with_context(failed)?)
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
        ended(&mut self.child, self.output.as_mut())
    }
}

/// `riotdroid prechauffe` : Android démarré à l'avance, gardé tant que ce tube
/// est ouvert. Le détruire ferme le tube sans arrêter le programme, qui éteint
/// Android lui-même si aucun compte ne s'en sert.
pub struct Warm {
    child: Child,
    /// Son entrée ; `None` une fois rendue.
    pipe: Option<ChildStdin>,
    output: File,
}

impl Warm {
    pub fn start(program: &Path) -> anyhow::Result<Warm> {
        let failed = || format!("Impossible de lancer {}", program.display());
        let mut command = Command::new(program);
        command
            .arg("prechauffe")
            .env_remove(UPDATED_VAR)
            .env_remove(WORK_VAR)
            .stdin(Stdio::piped());
        let output = without_console(&mut command).with_context(failed)?;
        let mut child = command.spawn().with_context(failed)?;
        Ok(Warm {
            pipe: child.stdin.take(),
            child,
            output,
        })
    }

    /// Ferme le tube : sans compte demandé, Android s'éteint.
    pub fn release(&mut self) {
        self.pipe = None;
    }

    pub fn is_released(&self) -> bool {
        self.pipe.is_none()
    }

    /// Le code et la sortie du programme s'il est terminé, sans attendre.
    pub fn poll(&mut self) -> Option<(i32, String)> {
        ended(&mut self.child, Some(&mut self.output))
    }
}

/// Sans console, les deux sorties dans un même fichier, qui est rendu. Jamais un
/// tube : la fenêtre fermée, un tube cassé ferait planter Riot Mobile.
fn without_console(command: &mut Command) -> std::io::Result<File> {
    let output = tempfile::tempfile()?;
    command
        .stdout(output.try_clone()?)
        .stderr(output.try_clone()?);
    no_window(command);
    Ok(output)
}

fn ended(child: &mut Child, output: Option<&mut File>) -> Option<(i32, String)> {
    let code = match child.try_wait() {
        Ok(None) => return None,
        // Sans code (arrêté par un signal) ou impossible à suivre : -1.
        Ok(Some(status)) => status.code().unwrap_or(-1),
        Err(_) => -1,
    };
    let mut bytes = Vec::new();
    if let Some(output) = output {
        // Sortie illisible : il reste le code.
        let _ = output
            .rewind()
            .and_then(|()| output.read_to_end(&mut bytes));
    }
    Some((code, String::from_utf8_lossy(&bytes).into_owned()))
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
