//! `etat.toml` : où en est le RiotDroid ouvert, pour la fenêtre des comptes.
//!
//! Seul le premier RiotDroid (celui qui tient `instance.lock`) l'écrit. Le
//! fichier peut rester après un arrêt brutal : une phase active n'est crue que
//! si le verrou est tenu.

use crate::instance::{instance_path, is_open};
use crate::menu::Selection;
use crate::window::{Closed, OpenAccount};
use serde::{Deserialize, Serialize};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// Essais de renommage refusés avant d'abandonner, et pause entre deux.
const PERSIST_TRIES: u32 = 50;
const PERSIST_PAUSE: Duration = Duration::from_millis(10);

/// Ce que fait le RiotDroid ouvert.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Android démarre à l'avance, sans compte.
    Warming,
    /// Android est prêt et attend un compte.
    Ready,
    Starting,
    Opening,
    Open,
    Closing,
    Failed,
}

impl Phase {
    /// Vrai si un compte est ouvert, s'ouvre ou se ferme.
    pub fn is_session(self) -> bool {
        !matches!(self, Phase::Warming | Phase::Ready | Phase::Failed)
    }

    fn word(self) -> &'static str {
        match self {
            Phase::Warming => "prechauffage",
            Phase::Ready => "pret",
            Phase::Starting => "demarrage",
            Phase::Opening => "ouverture",
            Phase::Open => "ouvert",
            Phase::Closing => "fermeture",
            Phase::Failed => "echec",
        }
    }

    /// Un mot inconnu (autre version) est lu comme le démarrage.
    fn from_word(word: &str) -> Phase {
        match word {
            "prechauffage" => Phase::Warming,
            "pret" => Phase::Ready,
            "ouverture" => Phase::Opening,
            "ouvert" => Phase::Open,
            "fermeture" => Phase::Closing,
            "echec" => Phase::Failed,
            _ => Phase::Starting,
        }
    }
}

/// État publié.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub phase: Phase,
    pub account: Option<String>,
    pub message: Option<String>,
}

/// Contenu de `etat.toml`.
#[derive(Serialize, Deserialize)]
struct Content {
    phase: String,
    #[serde(rename = "compte")]
    account: Option<String>,
    message: Option<String>,
}

/// Chemin de `etat.toml`, à côté de `instance.toml`.
pub fn state_path() -> Option<PathBuf> {
    instance_path().map(|p| p.with_file_name("etat.toml"))
}

/// Écrit `etat.toml`. L'état est un confort : un échec est ignoré.
#[derive(Clone)]
pub struct Publisher {
    path: PathBuf,
}

impl Publisher {
    pub fn new(path: PathBuf) -> Self {
        Publisher { path }
    }

    pub fn publish(&self, state: &State) {
        let _ = self.write(state);
    }

    pub fn clear(&self) {
        let _ = std::fs::remove_file(&self.path);
    }

    fn write(&self, state: &State) -> anyhow::Result<()> {
        let text = toml::to_string(&Content {
            phase: state.phase.word().to_string(),
            account: state.account.clone(),
            message: state.message.clone(),
        })?;
        write_atomically(&self.path, &text)
    }
}

/// Fichier temporaire dans le même dossier, puis renommage.
pub(crate) fn write_atomically(path: &Path, text: &str) -> anyhow::Result<()> {
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(text.as_bytes())?;
    // Sous Windows, le renommage peut être refusé pendant qu'un autre programme
    // lit le fichier : sa lecture est brève, on réessaie.
    let mut tries = 1;
    loop {
        match tmp.persist(path) {
            Ok(_) => return Ok(()),
            Err(e) if e.error.kind() == ErrorKind::PermissionDenied && tries < PERSIST_TRIES => {
                tries += 1;
                tmp = e.file;
                thread::sleep(PERSIST_PAUSE);
            }
            Err(e) => return Err(e.error.into()),
        }
    }
}

/// Le contenu du fichier, `None` s'il est absent. Illisible : « démarrage ».
fn load(path: &Path) -> Option<State> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return None,
        Err(_) => String::new(),
    };
    Some(match toml::from_str::<Content>(&text) {
        Ok(content) => State {
            phase: Phase::from_word(&content.phase),
            account: content.account,
            message: content.message,
        },
        Err(_) => State {
            phase: Phase::Starting,
            account: None,
            message: None,
        },
    })
}

/// L'état à croire : un échec reste vrai après la fin de son RiotDroid ; toute
/// autre phase demande que le verrou de `instance_file` soit tenu, sinon le
/// fichier est un reste et il est supprimé.
pub fn read(state_file: &Path, instance_file: &Path) -> Option<State> {
    let state = load(state_file)?;
    if state.phase == Phase::Failed || is_open(instance_file) {
        return Some(state);
    }
    // Relu : le RiotDroid a pu publier son échec, puis rendre le verrou, depuis
    // la première lecture.
    let last = load(state_file)?;
    if last.phase == Phase::Failed {
        return Some(last);
    }
    let _ = std::fs::remove_file(state_file);
    None
}

/// `open`, avec chaque changement de compte publié : « ouverture », puis
/// « ouvert » sur ce compte, ou sur aucun avec le texte de l'erreur.
pub fn published(open: OpenAccount, publisher: Publisher, closed: Closed) -> OpenAccount {
    Arc::new(move |sel: &Selection| {
        let name = match sel {
            Selection::Existing(account) => &account.name,
            Selection::New(name) => name,
        };
        publisher.publish(&State {
            phase: Phase::Opening,
            account: Some(name.clone()),
            message: None,
        });
        let result = open(sel);
        // Fenêtre fermée entre-temps : Riot Mobile n'a pas à être dit ouvert.
        if result.is_ok() && closed() {
            return result;
        }
        publisher.publish(&State {
            phase: Phase::Open,
            account: result.as_ref().ok().map(|account| account.name.clone()),
            message: result.as_ref().err().map(|e| format!("{e:#}")),
        });
        result
    })
}
