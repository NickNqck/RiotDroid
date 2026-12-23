//! Configuration de RiotDroid (valeurs par défaut + fichier `config.toml` optionnel).

use anyhow::Context;
use directories::BaseDirs;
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
    /// Retourne les lignes de l'image de l'écran (si l'émulateur la livre à l'envers).
    pub flip_frames: bool,
    /// Mode graphique de l'émulateur (`-gpu`) : `host` par défaut,
    /// `swiftshader_indirect` en secours (rendu logiciel).
    pub gpu: String,
    /// Caméra de Riot Mobile = la zone de l'écran autour de la souris.
    pub camera: bool,
    /// Côté de cette zone, en pixels réels (200 à 1000).
    pub camera_zone: u32,
    /// Cherche une mise à jour de RiotDroid au lancement.
    pub maj: bool,
    /// Met Android en veille à la fermeture : la prochaine ouverture le reprend au lieu
    /// de le redémarrer. Désactivée : après une reprise, Android peut se figer.
    pub veille: bool,
    /// Webcam de l'émulateur à utiliser (déterminée à l'exécution, jamais lue du fichier).
    #[serde(skip)]
    pub camera_webcam: Option<String>,
    /// Compte Riot ouvert, affiché dans le titre de la fenêtre (déterminé à
    /// l'exécution, jamais lu du fichier).
    #[serde(skip)]
    pub account_name: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        // Windows : %LOCALAPPDATA%\RiotDroid\sdk
        let sdk_dir = BaseDirs::new()
            .map(|d| d.data_local_dir().join("RiotDroid").join("sdk"))
            .unwrap_or_else(|| PathBuf::from("sdk"));
        Config {
            sdk_dir,
            avd_name: "riotdroid".to_string(),
            package: "com.riotgames.mobile.leagueconnect".to_string(),
            console_port: 5554,
            grpc_port: 8554,
            boot_timeout_secs: 180,
            flip_frames: false,
            gpu: "host".to_string(),
            camera: true,
            camera_zone: 400,
            maj: true,
            veille: false,
            camera_webcam: None,
            account_name: None,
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

/// Chemin du fichier de configuration : `config_dir()\RiotDroid\config.toml`.
pub fn default_config_path() -> PathBuf {
    BaseDirs::new()
        .map(|d| d.config_dir().join("RiotDroid").join("config.toml"))
        .unwrap_or_else(|| PathBuf::from("config.toml"))
}
