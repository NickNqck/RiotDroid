//! Mise en veille d'Android : à la fermeture, l'état de l'émulateur est
//! enregistré (`snapshot save`) ; à l'ouverture suivante, il est repris au lieu
//! d'être redémarré. Une seule reprise : la marque `veille.toml` disparaît dès
//! qu'elle est lue, et une session qui plante ne laisse donc aucune marque.

use crate::avd::avd_dir;
use crate::config::Config;
use crate::emulator::{serial, Boot};
use crate::runner::CommandRunner;
use crate::sdk::{emulator_version, SdkPaths, MIN_EMULATOR};
use crate::state::write_atomically;
use crate::users::LIGHT_VERSION;
use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::path::PathBuf;
use std::time::Duration;

/// Nom de l'instantané enregistré.
pub const SNAPSHOT: &str = "riotdroid";
/// Délai de l'enregistrement de l'instantané.
pub const SAVE_WITHIN: Duration = Duration::from_secs(60);

#[derive(Serialize, Deserialize)]
struct Mark {
    fingerprint: String,
}

fn mark_path(cfg: &Config) -> PathBuf {
    avd_dir(cfg).join("veille.toml")
}

fn snapshot_dir(cfg: &Config) -> PathBuf {
    avd_dir(cfg).join("snapshots").join(SNAPSHOT)
}

/// La mise en veille est possible : clé active, rendu GPU matériel, émulateur assez récent.
pub fn allowed(cfg: &Config) -> bool {
    cfg.veille
        && cfg.gpu == "host"
        && emulator_version(&cfg.sdk_dir).is_some_and(|v| v >= MIN_EMULATOR)
}

/// Empreinte de ce qui doit rester identique pour qu'une reprise soit valable.
pub fn fingerprint(cfg: &Config) -> String {
    let mut h = Sha256::new();
    h.update(cfg.gpu.as_bytes());
    h.update(format!("{:?}", cfg.camera_webcam).as_bytes());
    h.update(format!("{:?}", emulator_version(&cfg.sdk_dir)).as_bytes());
    h.update(std::fs::read(avd_dir(cfg).join("config.ini")).unwrap_or_default());
    h.update(LIGHT_VERSION.to_string().as_bytes());
    format!("{:x}", h.finalize())
}

/// Décide du démarrage et retire la marque, pour qu'elle ne serve qu'une fois.
pub fn take(cfg: &Config) -> Boot {
    let mark: Option<Mark> = std::fs::read_to_string(mark_path(cfg))
        .ok()
        .and_then(|text| toml::from_str(&text).ok());
    let _ = std::fs::remove_file(mark_path(cfg));
    let valid = allowed(cfg)
        && mark.is_some_and(|m| m.fingerprint == fingerprint(cfg))
        && snapshot_dir(cfg).is_dir();
    if valid {
        Boot::Resume
    } else {
        Boot::Cold
    }
}

/// Marque l'instantané comme repris à la prochaine ouverture. À n'appeler
/// qu'après un enregistrement réussi.
pub fn seal(cfg: &Config) -> anyhow::Result<()> {
    if !allowed(cfg) {
        return Ok(());
    }
    let text = toml::to_string(&Mark {
        fingerprint: fingerprint(cfg),
    })
    .context("Marque de veille illisible")?;
    write_atomically(&mark_path(cfg), &text)
}

/// Retire la marque sans toucher à l'instantané.
pub fn unseal(cfg: &Config) {
    let _ = std::fs::remove_file(mark_path(cfg));
}

/// Retire la marque et l'instantané : la prochaine ouverture démarre à froid.
pub fn forget(cfg: &Config) {
    unseal(cfg);
    let _ = std::fs::remove_dir_all(snapshot_dir(cfg));
}

/// Enregistre l'instantané de l'émulateur en marche (60 s au plus).
pub fn save(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<()> {
    let adb = SdkPaths::new(&cfg.sdk_dir).adb;
    let serial = serial(cfg);
    let args: Vec<&OsStr> = vec![
        OsStr::new("-s"),
        OsStr::new(&serial),
        OsStr::new("emu"),
        OsStr::new("avd"),
        OsStr::new("snapshot"),
        OsStr::new("save"),
        OsStr::new(SNAPSHOT),
    ];
    match r.run_within(&adb, &args, &[], SAVE_WITHIN)? {
        Some(o) if o.status == 0 && o.stdout.contains("OK") => Ok(()),
        Some(o) => bail!("L'enregistrement d'Android a échoué : {}", o.stdout.trim()),
        None => bail!(
            "L'enregistrement d'Android a dépassé {} s.",
            SAVE_WITHIN.as_secs()
        ),
    }
}
