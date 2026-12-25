//! Appareil virtuel : réglages de `config.ini` et emplacement du dossier `.avd`.

use crate::config::Config;
use anyhow::Context;
use std::path::PathBuf;

/// Réglages imposés à l'appareil virtuel (écrasent ceux d'avdmanager).
pub const AVD_OVERRIDES: [(&str, &str); 5] = [
    ("disk.dataPartition.size", "8G"),
    ("hw.keyboard", "yes"),
    ("hw.gpu.enabled", "yes"),
    ("hw.gpu.mode", "host"),
    ("PlayStore.enabled", "no"),
];

/// Cœurs donnés à Android pour un PC de `logical` processeurs : six ouvrent plus
/// vite que quatre (essais du 25/12/2026), sans dépasser la moitié du PC.
pub fn cores_for(logical: usize) -> usize {
    (logical / 2).clamp(2, 6)
}

/// Mémoire d'Android sans autre choix, en Go.
pub const AUTO_MEMORY: u32 = 4;
/// Ce que l'émulateur accepte sans avertir.
const MAX_MEMORY: u32 = 8;

/// Les cœurs vraiment donnés pour la valeur `chosen` de `config.toml`.
pub fn cores(chosen: u32, logical: usize) -> usize {
    match chosen {
        0 => cores_for(logical),
        n => (n as usize).clamp(2, logical.max(2)),
    }
}

/// La mémoire vraiment donnée, en Go, pour la valeur `chosen` de `config.toml`.
pub fn memory_gb(chosen: u32) -> u32 {
    match chosen {
        0 => AUTO_MEMORY,
        n => n.clamp(2, MAX_MEMORY),
    }
}

/// Les nombres de cœurs proposés sur un PC de `logical` processeurs.
pub fn core_choices(logical: usize) -> Vec<u32> {
    [2, 4, 6, 8, 12, 16]
        .into_iter()
        .filter(|n| *n as usize <= logical.max(2))
        .collect()
}

/// Les mémoires proposées, en Go : au plus la moitié de celle du PC.
pub fn memory_choices(ram_gb: Option<u32>) -> Vec<u32> {
    let most = ram_gb.map_or(MAX_MEMORY, |gb| (gb / 2).max(AUTO_MEMORY));
    [2, 3, 4, 6, 8].into_iter().filter(|n| *n <= most).collect()
}

/// Ce que RiotDroid écrit dans `config.ini` pour cette configuration.
pub fn profile(cfg: &Config) -> Vec<(&'static str, String)> {
    let megabytes = memory_gb(cfg.memoire) * 1024;
    let cores = cores(cfg.coeurs, crate::pc::cores());
    let fixed = AVD_OVERRIDES.map(|(key, value)| (key, value.to_string()));
    let mut profile = vec![("hw.ramSize", megabytes.to_string())];
    profile.extend(fixed);
    profile.push(("hw.cpu.ncore", cores.to_string()));
    profile
}

/// Dossier `ANDROID_AVD_HOME` : `sdk_dir/avd`.
pub fn avd_home(cfg: &Config) -> PathBuf {
    cfg.sdk_dir.join("avd")
}

/// Dossier de l'appareil : `sdk_dir/avd/<avd_name>.avd`.
pub fn avd_dir(cfg: &Config) -> PathBuf {
    avd_home(cfg).join(format!("{}.avd", cfg.avd_name))
}

/// Remet `config.ini` de l'appareil au profil de RiotDroid. Rend vrai si le fichier a changé.
/// Un appareil déjà installé reçoit ainsi les nouvelles valeurs, sans refaire l'installation.
pub fn sync_profile(cfg: &Config) -> anyhow::Result<bool> {
    let ini = avd_dir(cfg).join("config.ini");
    let original = std::fs::read_to_string(&ini)
        .with_context(|| format!("Impossible de lire {}", ini.display()))?;
    let profile = profile(cfg);
    let values: Vec<(&str, &str)> = profile.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let patched = patch_config_ini(&original, &values);
    if patched == original {
        return Ok(false);
    }
    std::fs::write(&ini, patched)
        .with_context(|| format!("Impossible d'écrire {}", ini.display()))?;
    Ok(true)
}

/// Vrai si l'appareil est complet : `avd/<avd_name>.avd/config.ini` et
/// `avd/<avd_name>.ini` existent tous les deux.
pub fn avd_complete(cfg: &Config) -> bool {
    avd_dir(cfg).join("config.ini").is_file()
        && avd_home(cfg)
            .join(format!("{}.ini", cfg.avd_name))
            .is_file()
}

/// Vrai si l'appareil contient des données (dont les comptes) : une entrée dont
/// le nom commence par `userdata-qemu.img` dans le dossier `.avd`. Vrai aussi,
/// par prudence, si ce dossier ne peut pas être lu ; faux s'il n'existe pas.
pub fn has_user_data(cfg: &Config) -> bool {
    let may_exist = |e: std::io::Error| e.kind() != std::io::ErrorKind::NotFound;
    match std::fs::read_dir(avd_dir(cfg)) {
        Ok(mut entries) => entries.any(|entry| match entry {
            Ok(e) => e
                .file_name()
                .to_string_lossy()
                .starts_with("userdata-qemu.img"),
            Err(e) => may_exist(e),
        }),
        Err(e) => may_exist(e),
    }
}

/// Vrai si l'appareil a été fait avec l'image Play Store (`google_apis_playstore`
/// dans `image.sysdir.1`, ou `PlayStore.enabled=yes` dans `config.ini`).
/// Sans `config.ini`, faux.
pub fn uses_play_store(cfg: &Config) -> bool {
    let Ok(text) = std::fs::read_to_string(avd_dir(cfg).join("config.ini")) else {
        return false;
    };
    text.lines().any(|l| match l.split_once('=') {
        Some((k, v)) if k.trim() == "image.sysdir.1" => v.contains("google_apis_playstore"),
        Some((k, v)) if k.trim() == "PlayStore.enabled" => v.trim() == "yes",
        _ => false,
    })
}

/// Remplace la valeur des clés existantes, ajoute les absentes à la fin, garde
/// l'ordre et les autres lignes. Sortie en `\n`.
pub fn patch_config_ini(original: &str, overrides: &[(&str, &str)]) -> String {
    let mut lines: Vec<String> = original.lines().map(str::to_string).collect();
    for (key, value) in overrides {
        let found = lines.iter_mut().find(|l| {
            l.split_once('=')
                .map(|(k, _)| k.trim() == *key)
                .unwrap_or(false)
        });
        match found {
            Some(line) => *line = format!("{key}={value}"),
            None => lines.push(format!("{key}={value}")),
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}
