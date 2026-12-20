//! Caméra de Riot Mobile : instance OBS de RiotDroid, détection de la webcam
//! « OBS Virtual Camera » et sa libération à la fin.

use crate::config::Config;
use crate::doctor::FIX_OBS;
use crate::obs;
use crate::obs_files::{obs_config_dir, primary_monitor_id};
use crate::runner::{CommandRunner, SystemRunner};
use crate::sdk::SdkPaths;
use crate::setup::{env_refs, sdk_env};
use std::ffi::OsStr;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// Attente de la fermeture propre de l'instance OBS avant de la forcer.
const OBS_CLOSE_WAIT: Duration = Duration::from_secs(15);

const MONITOR_WARNING: &str = "Écran principal introuvable : la caméra affichera « Select a display » dans OBS. Ouvre OBS et choisis l'écran dans la source « Écran (RiotDroid) ».";
const NO_WEBCAM_WARNING: &str = "Webcam « OBS Virtual Camera » introuvable : ouvre OBS une fois et clique sur « Démarrer la caméra virtuelle », puis relance RiotDroid.";
const CAMERA_OK: &str = "Caméra : l'écran du PC est la caméra de Riot Mobile.";

/// Webcams listées par `emulator -webcam-list` : (nom, périphérique), depuis les lignes
/// `Camera 'webcam0' is connected to device 'X' on channel 0 ...`. Autres lignes ignorées.
pub fn parse_webcam_list(stdout: &str) -> Vec<(String, String)> {
    stdout
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("Camera '")?;
            let (name, rest) = rest.split_once("' is connected to device '")?;
            let (device, _) = rest.split_once('\'')?;
            Some((name.to_string(), device.to_string()))
        })
        .collect()
}

/// Nom de la première webcam dont le périphérique contient « OBS Virtual Camera ».
pub fn find_obs_webcam(list: &[(String, String)]) -> Option<String> {
    list.iter()
        .find(|(_, device)| device.to_lowercase().contains("obs virtual camera"))
        .map(|(name, _)| name.clone())
}

/// Interroge l'émulateur et renvoie la webcam OBS s'il y en a une.
pub fn detect_obs_webcam(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<Option<String>> {
    let paths = SdkPaths::new(&cfg.sdk_dir);
    let env_owned = sdk_env(cfg);
    let env = env_refs(&env_owned);
    let out = r.run(&paths.emulator, &[OsStr::new("-webcam-list")], &env)?;
    Ok(find_obs_webcam(&parse_webcam_list(&out.stdout)))
}

/// Fermeture de l'instance OBS active (et remise du choix de l'utilisateur),
/// accessible au gestionnaire Ctrl+C qui quitte sans détruire les variables.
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
/// l'instance OBS) est appelé une seule fois, quand elle est détruite.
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

/// Lance l'instance OBS de RiotDroid et trouve sa webcam. `camera = false` →
/// `None` sans rien faire. Tout échec → avertissement et `None` : la caméra
/// n'arrête jamais RiotDroid.
pub fn prepare_camera(r: &dyn CommandRunner, cfg: &Config) -> Option<ActiveCamera> {
    if !cfg.camera {
        return None;
    }
    match try_prepare(r, cfg) {
        Ok(cam) => {
            println!("{CAMERA_OK}");
            Some(cam)
        }
        Err(text) => {
            warn(&text);
            None
        }
    }
}

/// Étapes de la caméra ; l'erreur est l'avertissement à afficher. La
/// fermeture de l'instance est enregistrée dans la caméra globale (sans
/// emprunt, d'où `SystemRunner`, le seul exécuteur de `prepare_camera` en
/// vrai) : le garde et Ctrl+C passent tous deux par `release_active_camera`.
fn try_prepare(r: &dyn CommandRunner, cfg: &Config) -> Result<ActiveCamera, String> {
    if !cfg.obs_path.is_file() {
        return Err(format!(
            "OBS Studio introuvable ({}). {FIX_OBS}",
            cfg.obs_path.display()
        ));
    }
    let obs_dir =
        obs_config_dir().ok_or("Dossier de configuration d'OBS introuvable. Caméra désactivée.")?;
    std::fs::create_dir_all(&obs_dir).map_err(|e| {
        format!(
            "Dossier de configuration d'OBS inutilisable ({}) : {e}. Caméra désactivée.",
            obs_dir.display()
        )
    })?;
    let monitor_id = primary_monitor_id(r);
    if monitor_id.is_none() {
        warn(MONITOR_WARNING);
    }
    let inst = obs::launch(r, cfg, &obs_dir, monitor_id.as_deref())
        .map_err(|e| format!("OBS n'a pas pu être lancé : {e:#}. Caméra désactivée."))?;
    // Enregistrée dès le lancement : Ctrl+C pendant la détection la ferme aussi.
    register_active_camera(Box::new(move || {
        obs::close(&SystemRunner, inst, OBS_CLOSE_WAIT)
    }));
    match detect_obs_webcam(r, cfg) {
        Ok(Some(webcam)) => Ok(ActiveCamera::new(webcam, Box::new(release_active_camera))),
        Ok(None) => {
            release_active_camera();
            Err(NO_WEBCAM_WARNING.to_string())
        }
        Err(e) => {
            release_active_camera();
            Err(format!(
                "Liste des webcams de l'émulateur impossible : {e:#}. Caméra désactivée."
            ))
        }
    }
}
