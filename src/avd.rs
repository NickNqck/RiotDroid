//! Appareil virtuel : réglages de `config.ini` et emplacement du dossier `.avd`.

use crate::config::Config;
use anyhow::Context;
use std::path::PathBuf;

/// Réglages imposés à l'appareil virtuel (écrasent ceux d'avdmanager).
pub const AVD_OVERRIDES: [(&str, &str); 6] = [
    ("hw.ramSize", "4096"),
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
    let logical = std::thread::available_parallelism().map_or(4, |n| n.get());
    let cores = cores_for(logical).to_string();
    let mut profile = AVD_OVERRIDES.to_vec();
    profile.push(("hw.cpu.ncore", &cores));
    let patched = patch_config_ini(&original, &profile);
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
