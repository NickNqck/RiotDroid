//! Configuration de RiotDroid (valeurs par défaut + fichier `config.toml` optionnel).

use anyhow::Context;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub sdk_dir: PathBuf,
    pub avd_name: String,
    pub package: String,
    pub console_port: u16,
    pub grpc_port: u16,
    pub boot_timeout_secs: u64,
}

fn project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("fr", "nicknqck", "RiotDroid")
}

impl Default for Config {
    fn default() -> Self {
        let sdk_dir = project_dirs()
            .map(|d| d.data_local_dir().join("sdk"))
            .unwrap_or_else(|| PathBuf::from("sdk"));
        Config {
            sdk_dir,
            avd_name: "riotdroid".to_string(),
            package: "com.riotgames.mobile.leagueconnect".to_string(),
            console_port: 5554,
            grpc_port: 8554,
            boot_timeout_secs: 180,
        }
    }
}

impl Config {
    /// Charge la configuration : fichier absent → valeurs par défaut,
    /// champs absents → valeur par défaut du champ.
    pub fn load_or_default(path: &Path) -> anyhow::Result<Config> {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text)
                .with_context(|| format!("Configuration invalide : {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e).with_context(|| {
                format!("Impossible de lire la configuration : {}", path.display())
            }),
        }
    }
}

/// Chemin du fichier de configuration : `config_dir()\config.toml`.
pub fn default_config_path() -> PathBuf {
    project_dirs()
        .map(|d| d.config_dir().join("config.toml"))
        .unwrap_or_else(|| PathBuf::from("config.toml"))
}
