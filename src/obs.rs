//! Instance OBS de RiotDroid : lancée à part (`--multi`) sur sa propre
//! collection et son propre profil, caméra virtuelle démarrée, puis fermée
//! proprement ; la collection et le profil de l'utilisateur sont remis après.

use crate::config::Config;
use crate::obs_files::{
    restore_user_choice, snapshot_user_choice, write_riotdroid_files, UserChoice, COLLECTION,
    PROFILE, SCENE,
};
use crate::runner::CommandRunner;
use anyhow::anyhow;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::Child;
use std::time::{Duration, Instant};

/// Intervalle entre deux vérifications de la fin d'OBS.
const POLL: Duration = Duration::from_millis(200);

/// Arguments de l'instance OBS de RiotDroid, un par morceau.
pub fn obs_args() -> Vec<OsString> {
    [
        "--multi",
        "--collection",
        COLLECTION,
        "--profile",
        PROFILE,
        "--scene",
        SCENE,
        "--startvirtualcam",
        "--minimize-to-tray",
        "--disable-missing-files-check",
        "--disable-updater",
    ]
    .iter()
    .map(OsString::from)
    .collect()
}

/// Instance OBS lancée par RiotDroid et choix de l'utilisateur à remettre.
pub struct ObsInstance {
    child: Child,
    choices: Vec<UserChoice>,
}

/// Note le choix de l'utilisateur, écrit les fichiers RiotDroid (écran
/// `monitor_id`) puis lance `obs_path` dans son dossier (OBS l'exige).
pub fn launch(
    r: &dyn CommandRunner,
    cfg: &Config,
    obs_dir: &Path,
    monitor_id: Option<&str>,
) -> anyhow::Result<ObsInstance> {
    let choices = snapshot_user_choice(obs_dir);
    write_riotdroid_files(obs_dir, monitor_id)?;
    let cwd = cfg
        .obs_path
        .parent()
        .ok_or_else(|| anyhow!("Chemin d'OBS invalide : {}", cfg.obs_path.display()))?;
    let args = obs_args();
    let arg_refs: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
    let child = r.spawn_in(&cfg.obs_path, &arg_refs, &[], cwd)?;
    Ok(ObsInstance { child, choices })
}

/// Arguments de `taskkill` : fermeture propre, ou forcée (`/F`).
pub fn close_args(pid: u32, force: bool) -> Vec<OsString> {
    let mut args = Vec::new();
    if force {
        args.push(OsString::from("/F"));
    }
    args.push(OsString::from("/PID"));
    args.push(OsString::from(pid.to_string()));
    args
}

fn taskkill(r: &dyn CommandRunner, pid: u32, force: bool) {
    let args = close_args(pid, force);
    let arg_refs: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
    let _ = r.run(Path::new("taskkill"), &arg_refs, &[]);
}

/// Attend la fin du processus jusqu'à `wait` ; `true` s'il s'est terminé.
fn wait_exit(child: &mut Child, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) => {}
            Err(_) => return false,
        }
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        std::thread::sleep(POLL.min(deadline - now));
    }
}

/// Ferme l'instance : d'abord proprement (sinon OBS croit à un plantage au
/// prochain démarrage), forcée seulement si elle tourne encore après `wait`,
/// puis remet la collection et le profil de l'utilisateur. Jamais d'erreur.
pub fn close(r: &dyn CommandRunner, mut inst: ObsInstance, wait: Duration) {
    let pid = inst.child.id();
    taskkill(r, pid, false);
    if !wait_exit(&mut inst.child, wait) {
        taskkill(r, pid, true);
        let _ = inst.child.kill();
    }
    let _ = inst.child.wait();
    restore_user_choice(&inst.choices);
}
