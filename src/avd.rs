//! Appareil virtuel : réglages de `config.ini` et emplacement du dossier `.avd`.

use crate::config::Config;
use std::path::PathBuf;

/// Réglages imposés à l'appareil virtuel (écrasent ceux d'avdmanager).
pub const AVD_OVERRIDES: [(&str, &str); 5] = [
    ("hw.ramSize", "4096"),
    ("disk.dataPartition.size", "8G"),
    ("hw.keyboard", "yes"),
    ("hw.gpu.enabled", "yes"),
    ("hw.gpu.mode", "host"),
];

/// Dossier `ANDROID_AVD_HOME` : `sdk_dir/avd`.
pub fn avd_home(cfg: &Config) -> PathBuf {
    cfg.sdk_dir.join("avd")
}

/// Dossier de l'appareil : `sdk_dir/avd/<avd_name>.avd`.
pub fn avd_dir(cfg: &Config) -> PathBuf {
    avd_home(cfg).join(format!("{}.avd", cfg.avd_name))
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
