//! Caméra de Riot Mobile : détection de la webcam « RiotDroid Camera » et sa
//! libération à la fin.

use crate::config::Config;
use crate::runner::CommandRunner;
use crate::sdk::SdkPaths;
use crate::setup::{env_refs, sdk_env};
use std::ffi::OsStr;
use std::sync::{Mutex, PoisonError};

/// Début du nom de la webcam de RiotDroid (Windows y ajoute un suffixe).
const WEBCAM_NAME: &str = "RiotDroid Camera";

const NOT_AVAILABLE_WARNING: &str = "Caméra pas encore disponible.";

/// Webcams listées par `emulator -webcam-list` : (label `webcamN`, nom). Deux
/// formats de ligne sont lus, les autres lignes sont ignorées :
/// `Camera 'X' can be specified by label as 'webcam0' or by id as ...` et
/// l'ancien `Camera 'webcam0' is connected to device 'X' on channel 0 ...`.
pub fn parse_webcam_list(stdout: &str) -> Vec<(String, String)> {
    stdout.lines().filter_map(parse_webcam_line).collect()
}

fn parse_webcam_line(line: &str) -> Option<(String, String)> {
    let rest = line.trim().strip_prefix("Camera '")?;
    if let Some((name, rest)) = rest.split_once("' can be specified by label as '") {
        let (label, _) = rest.split_once('\'')?;
        return Some((label.to_string(), name.to_string()));
    }
    let (label, rest) = rest.split_once("' is connected to device '")?;
    let (name, _) = rest.split_once('\'')?;
    Some((label.to_string(), name.to_string()))
}

/// Label de la première webcam dont le nom commence par « RiotDroid Camera ».
pub fn find_riotdroid_webcam(list: &[(String, String)]) -> Option<String> {
    list.iter()
        .find(|(_, name)| name.starts_with(WEBCAM_NAME))
        .map(|(label, _)| label.clone())
}

/// Interroge l'émulateur et renvoie la webcam de RiotDroid s'il la voit.
pub fn detect_webcam(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<Option<String>> {
    let paths = SdkPaths::new(&cfg.sdk_dir);
    let env_owned = sdk_env(cfg);
    let env = env_refs(&env_owned);
    let out = r.run(&paths.emulator, &[OsStr::new("-webcam-list")], &env)?;
    Ok(find_riotdroid_webcam(&parse_webcam_list(&out.stdout)))
}

/// Fermeture de la caméra active, accessible au gestionnaire Ctrl+C qui quitte
/// sans détruire les variables.
type GlobalRelease = Box<dyn FnOnce() + Send>;
static ACTIVE_CAMERA: Mutex<Option<GlobalRelease>> = Mutex::new(None);

/// Enregistre la fermeture de la caméra active (remplace la précédente).
pub fn register_active_camera(release: GlobalRelease) {
    *ACTIVE_CAMERA.lock().unwrap_or_else(PoisonError::into_inner) = Some(release);
}

/// Ferme la caméra active, une seule fois : les appels suivants ne font rien.
/// Le verrou est gardé pendant la fermeture : un second appel (Ctrl+C pendant
/// la fermeture normale) attend qu'elle soit finie. Jamais de panique.
pub fn release_active_camera() {
    let mut slot = ACTIVE_CAMERA.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(release) = slot.take() {
        release();
    }
}

/// Caméra active : webcam à passer à l'émulateur ; `release` (fermeture de
/// la caméra) est appelé une seule fois, quand elle est détruite.
pub struct ActiveCamera {
    pub webcam: String,
    release: Option<Box<dyn FnOnce()>>,
}

impl ActiveCamera {
    pub fn new(webcam: String, release: Box<dyn FnOnce()>) -> Self {
        Self {
            webcam,
            release: Some(release),
        }
    }
}

impl Drop for ActiveCamera {
    fn drop(&mut self) {
        if let Some(release) = self.release.take() {
            release();
        }
    }
}

fn warn(text: &str) {
    eprintln!("⚠ {text}");
}

/// Prépare la caméra de Riot Mobile. Elle n'est pas encore disponible :
/// avertissement si `camera = true`, et toujours `None`. La caméra n'arrête
/// jamais RiotDroid.
pub fn prepare_camera(_r: &dyn CommandRunner, cfg: &Config) -> Option<ActiveCamera> {
    if cfg.camera {
        warn(NOT_AVAILABLE_WARNING);
    }
    None
}
