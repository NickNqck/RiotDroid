//! Mise en veille d'Android : à la fermeture, l'état de l'émulateur est
//! enregistré (`snapshot save`) ; à l'ouverture suivante, il est repris au lieu
//! d'être redémarré. Une seule reprise : la marque `veille.toml` disparaît dès
//! qu'elle est lue, et une session qui plante ne laisse donc aucune marque.

use crate::avd::avd_dir;
use crate::config::Config;
use crate::emulator::{self, emulator_args, serial, Boot};
use crate::runner::CommandRunner;
use crate::sdk::{emulator_version, SdkPaths, MIN_EMULATOR};
use crate::state::write_atomically;
use crate::users::LIGHT_VERSION;
use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::Child;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Nom de l'instantané enregistré.
pub const SNAPSHOT: &str = "riotdroid";
/// Délai de l'enregistrement de l'instantané.
pub const SAVE_WITHIN: Duration = Duration::from_secs(60);
/// Délai de son effacement par l'émulateur.
const DELETE_WITHIN: Duration = Duration::from_secs(20);
/// Délai de lecture de l'heure d'Android.
const CLOCK_WITHIN: Duration = Duration::from_secs(10);
/// Retard d'Android sur le PC, en secondes, au-delà duquel il est figé.
const LATE: i64 = 5;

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

/// Empreinte de ce qui doit rester identique pour qu'une reprise soit valable :
/// arguments (dont webcam, carte graphique et ports), version de l'émulateur,
/// profil de l'appareil, applis désactivées.
pub fn fingerprint(cfg: &Config) -> String {
    let mut h = Sha256::new();
    h.update(format!("{:?}", emulator_args(cfg, Boot::Resume)).as_bytes());
    h.update(format!("{:?}", emulator_version(&cfg.sdk_dir)).as_bytes());
    h.update(std::fs::read(avd_dir(cfg).join("config.ini")).unwrap_or_default());
    // Le profil voulu, pas encore écrit dans `config.ini` après un changement.
    h.update(format!("{:?}", crate::avd::profile(cfg)).as_bytes());
    h.update(LIGHT_VERSION.to_string().as_bytes());
    format!("{:x}", h.finalize())
}

/// Vrai si la prochaine ouverture reprendrait la veille.
pub fn ready(cfg: &Config) -> bool {
    let mark: Option<Mark> = std::fs::read_to_string(mark_path(cfg))
        .ok()
        .and_then(|text| toml::from_str(&text).ok());
    allowed(cfg)
        && mark.is_some_and(|m| m.fingerprint == fingerprint(cfg))
        && snapshot_dir(cfg).is_dir()
}

/// Décide du démarrage et retire la marque, pour qu'elle ne serve qu'une fois.
/// Sans mise en veille voulue, l'instantané ne garde pas des gigaoctets.
pub fn take(cfg: &Config) -> Boot {
    let resume = ready(cfg);
    unseal(cfg);
    if !cfg.veille {
        let _ = std::fs::remove_dir_all(snapshot_dir(cfg));
    }
    if resume {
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

/// Vrai si une veille est marquée, quelle que soit la webcam de son démarrage.
pub fn marked(cfg: &Config) -> bool {
    mark_path(cfg).is_file() && kept(cfg)
}

/// Vrai si l'instantané est là : une reprise ratée l'a supprimé.
pub fn kept(cfg: &Config) -> bool {
    snapshot_dir(cfg).is_dir()
}

/// Retire la marque sans toucher à l'instantané.
pub fn unseal(cfg: &Config) {
    let _ = std::fs::remove_file(mark_path(cfg));
}

/// Retire la marque et l'instantané : la prochaine ouverture démarre à froid.
/// L'émulateur, s'il tourne, l'efface aussi du disque d'Android, qui en garde une part.
pub fn forget(r: &dyn CommandRunner, cfg: &Config) {
    unseal(cfg);
    let serial = serial(cfg);
    let args = ["-s", &serial, "emu", "avd", "snapshot", "delete", SNAPSHOT].map(OsStr::new);
    let adb = SdkPaths::new(&cfg.sdk_dir).adb;
    if let Ok(None) = r.run_within(&adb, &args, &[], DELETE_WITHIN) {
        eprintln!("⚠ L'émulateur n'a pas confirmé l'effacement de la mise en veille.");
    }
    let _ = std::fs::remove_dir_all(snapshot_dir(cfg));
}

/// Arrête l'émulateur `child`. Avec `keep`, son état est enregistré d'abord ;
/// il n'est marqué que si l'enregistrement a réussi et si l'émulateur s'est
/// arrêté seul. `cfg` doit être celle du démarrage (même webcam). Rend vrai si
/// la prochaine ouverture peut reprendre.
pub fn close(r: &dyn CommandRunner, cfg: &Config, child: &mut Child, keep: bool) -> bool {
    let mut saved = false;
    if keep && allowed(cfg) {
        if emulator::sync_disk(r, cfg, &serial(cfg)) && awake(r, cfg) {
            match save(r, cfg) {
                Ok(()) => saved = true,
                Err(e) => eprintln!("⚠ Android n'est pas mis en veille : {e:#}"),
            }
        } else {
            // Enregistré figé, il serait repris figé à chaque ouverture.
            eprintln!("⚠ Android ne répond plus : il redémarrera à froid.");
            forget(r, cfg);
        }
    }
    let stopped = match emulator::stop(r, cfg) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("✘ Arrêt de l'émulateur impossible : {e:#}");
            false
        }
    };
    let ended_alone = emulator::wait_or_kill(child);
    if !(saved && stopped && ended_alone) {
        return false;
    }
    match seal(cfg) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("⚠ Mise en veille non retenue : {e:#}");
            false
        }
    }
}

/// Vrai si l'heure d'Android suit celle du PC : figé après une reprise, il peut
/// encore répondre, mais son heure n'avance plus.
fn awake(r: &dyn CommandRunner, cfg: &Config) -> bool {
    let adb = SdkPaths::new(&cfg.sdk_dir).adb;
    let serial = serial(cfg);
    let args = ["-s", &serial, "shell", "date", "+%s"].map(OsStr::new);
    let Ok(Some(o)) = r.run_within(&adb, &args, &[], CLOCK_WITHIN) else {
        return false;
    };
    let Ok(pc) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return false;
    };
    let android = o.stdout.trim().parse::<i64>();
    android.is_ok_and(|android| pc.as_secs() as i64 - android <= LATE)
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

/// Vrai si l'heure d'Android a avancé comme celle du PC entre deux lectures (en
/// secondes) : figé après une reprise, il répond encore mais n'avance plus.
pub fn keeps_time(android: i64, android_after: i64, pc: i64, pc_after: i64) -> bool {
    ((pc_after - pc) - (android_after - android)).abs() <= 3
}
