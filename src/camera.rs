//! Caméra de Riot Mobile : détection de la webcam « RiotDroid Camera » et sa
//! libération à la fin.

use crate::camera_install::{self, InstallState, HELPER_NAME};
use crate::config::Config;
use crate::emulator::wait_or_kill_within;
use crate::runner::{CommandRunner, Output};
use crate::sdk::SdkPaths;
use crate::setup::{env_refs, sdk_env};
use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin};
use std::sync::{mpsc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Début du nom de la webcam de RiotDroid (Windows y ajoute un suffixe).
const WEBCAM_NAME: &str = "RiotDroid Camera";

const MISSING_WARNING: &str =
    "Caméra non installée : lance « riotdroid camera installer » pour scanner les QR codes.";
const OUTDATED_WARNING: &str = "Caméra à mettre à jour : relance « riotdroid camera installer ».";
const NOT_SEEN_WARNING: &str =
    "La webcam RiotDroid n'apparaît pas dans l'émulateur. Relance « riotdroid camera installer ».";

const HELPER_STOPPED: &str = "L'assistant de la caméra s'est arrêté.";
const HELPER_SILENT: &str = "L'assistant de la caméra ne répond pas.";

/// Attente de la ligne « PRET » de l'assistant.
const READY_TIMEOUT: Duration = Duration::from_secs(10);
/// Recherche de la webcam dans l'émulateur : durée et intervalle.
const DETECT_TIMEOUT: Duration = Duration::from_secs(5);
const DETECT_INTERVAL: Duration = Duration::from_millis(500);
/// Durée laissée à l'émulateur pour lister les webcams.
const LIST_TIMEOUT: Duration = Duration::from_secs(10);
/// Délai laissé à l'assistant pour s'arrêter avant d'être tué.
const CLOSE_WAIT: Duration = Duration::from_secs(3);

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
    Ok(list_webcams(r, cfg)?.and_then(|out| riotdroid_in(&out)))
}

/// Sortie de `emulator -webcam-list` ; `None` s'il s'est figé.
fn list_webcams(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<Option<Output>> {
    let paths = SdkPaths::new(&cfg.sdk_dir);
    let env_owned = sdk_env(cfg);
    let env = env_refs(&env_owned);
    let args = [OsStr::new("-webcam-list")];
    r.run_within(&paths.emulator, &args, &env, LIST_TIMEOUT)
}

fn riotdroid_in(out: &Output) -> Option<String> {
    find_riotdroid_webcam(&parse_webcam_list(&out.stdout))
}

/// Cherche la webcam de RiotDroid dans l'émulateur, pendant 5 s au plus ; une
/// liste figée fait abandonner aussitôt. L'erreur est l'avertissement à
/// afficher.
pub fn wait_webcam(
    r: &dyn CommandRunner,
    cfg: &Config,
    sleep: &dyn Fn(Duration),
    now: &dyn Fn() -> Instant,
) -> Result<String, String> {
    let deadline = now() + DETECT_TIMEOUT;
    loop {
        let failure = match list_webcams(r, cfg) {
            Ok(Some(out)) => match riotdroid_in(&out) {
                Some(webcam) => return Ok(webcam),
                None => NOT_SEEN_WARNING.to_string(),
            },
            Ok(None) => return Err(NOT_SEEN_WARNING.to_string()),
            Err(e) => format!("Impossible de demander ses webcams à l'émulateur : {e:#}"),
        };
        if now() >= deadline {
            return Err(failure);
        }
        sleep(DETECT_INTERVAL);
    }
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

/// Arguments de l'assistant : `--zone <côté>`, ramené entre 200 et 1000.
pub fn helper_args(cfg: &Config) -> Vec<OsString> {
    vec![
        "--zone".into(),
        cfg.camera_zone.clamp(200, 1000).to_string().into(),
    ]
}

/// Attend la première ligne de l'assistant : « PRET », ou « ERREUR <texte> »
/// dont le texte est rendu. La lecture se fait dans un fil à part : un
/// assistant muet ne bloque pas plus de `timeout`.
pub fn wait_ready(out: impl Read + Send + 'static, timeout: Duration) -> Result<(), String> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = Vec::new();
        // Une erreur de lecture vaut une fin de flux : la ligne reste vide.
        let _ = BufReader::new(out).read_until(b'\n', &mut line);
        // Personne n'écoute plus après le délai.
        let _ = send.send(String::from_utf8_lossy(&line).trim().to_string());
    });
    let line = receive
        .recv_timeout(timeout)
        .map_err(|_| HELPER_SILENT.to_string())?;
    match line.as_str() {
        "PRET" => Ok(()),
        "" => Err(HELPER_STOPPED.to_string()),
        other => Err(other
            .strip_prefix("ERREUR ")
            .unwrap_or(HELPER_SILENT)
            .to_string()),
    }
}

/// Entrée de l'assistant en cours : « ZONE <n> » y change la zone filmée.
static ZONE_INPUT: Mutex<Option<ChildStdin>> = Mutex::new(None);

/// Change la zone filmée de la caméra active, sans la relancer. Sans caméra, ne fait rien.
pub fn set_zone(zone: u32) {
    let mut slot = ZONE_INPUT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(input) = slot.as_mut() {
        let _ = send_zone(input, zone);
    }
}

/// Écrit « ZONE <n> » (n entre 200 et 1000) puis vide la sortie.
pub fn send_zone(out: &mut impl Write, zone: u32) -> io::Result<()> {
    writeln!(out, "ZONE {}", zone.clamp(200, 1000))?;
    out.flush()
}

/// Arrête l'assistant : la fermeture de son entrée le lui demande, et il est
/// tué s'il tourne encore après `wait`.
pub fn close_helper(mut child: Child, wait: Duration) {
    drop(child.stdin.take());
    wait_or_kill_within(&mut child, wait);
}

/// Prépare la caméra de Riot Mobile. La caméra n'arrête jamais RiotDroid : un
/// échec donne un avertissement et `None`.
pub fn prepare_camera(r: &dyn CommandRunner, cfg: &Config) -> Option<ActiveCamera> {
    let dir = camera_install::install_dir();
    prepare_camera_with(r, cfg, dir.as_deref(), &std::thread::sleep, &Instant::now)
}

/// Comme `prepare_camera`, avec le dossier d'installation et l'horloge fournis.
pub fn prepare_camera_with(
    r: &dyn CommandRunner,
    cfg: &Config,
    dir: Option<&Path>,
    sleep: &dyn Fn(Duration),
    now: &dyn Fn() -> Instant,
) -> Option<ActiveCamera> {
    if !cfg.camera {
        return None;
    }
    let installed = dir.map(|dir| (dir, camera_install::state(dir)));
    let dir = match installed {
        Some((dir, InstallState::Ready)) => dir,
        Some((_, InstallState::Outdated)) => {
            warn(OUTDATED_WARNING);
            return None;
        }
        Some((_, InstallState::Missing)) | None => {
            warn(MISSING_WARNING);
            return None;
        }
    };
    match start_camera(r, cfg, &dir.join(HELPER_NAME), sleep, now) {
        Ok(webcam) => Some(ActiveCamera::new(webcam, Box::new(release_active_camera))),
        Err(text) => {
            warn(&text);
            release_active_camera();
            None
        }
    }
}

/// Lance l'assistant, l'enregistre aussitôt pour qu'il soit fermé même sur
/// Ctrl+C, puis rend la webcam vue par l'émulateur.
fn start_camera(
    r: &dyn CommandRunner,
    cfg: &Config,
    helper: &Path,
    sleep: &dyn Fn(Duration),
    now: &dyn Fn() -> Instant,
) -> Result<String, String> {
    let args = helper_args(cfg);
    let args: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
    let mut child = r
        .spawn_piped(helper, &args)
        .map_err(|e| format!("Caméra impossible à lancer : {e:#}"))?;
    let out = child.stdout.take();
    *ZONE_INPUT.lock().unwrap_or_else(PoisonError::into_inner) = child.stdin.take();
    register_active_camera(Box::new(move || {
        // L'entrée se ferme avant l'attente : l'assistant s'arrête alors seul.
        ZONE_INPUT
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        close_helper(child, CLOSE_WAIT);
    }));
    let out = out.ok_or(HELPER_SILENT)?;
    wait_ready(out, READY_TIMEOUT)?;
    wait_webcam(r, cfg, sleep, now)
}
