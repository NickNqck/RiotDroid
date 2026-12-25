//! Configuration de RiotDroid (valeurs par défaut + fichier `config.toml` optionnel).

use crate::config_edit::KEYS;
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
    /// Cœurs donnés à Android ; 0 : automatique, selon le PC.
    pub coeurs: u32,
    /// Mémoire donnée à Android, en Go ; 0 : automatique (4 Go).
    pub memoire: u32,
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
    /// Clés du fichier que RiotDroid ne connaît pas (fautes de frappe), ignorées.
    #[serde(skip)]
    pub unknown_keys: Vec<String>,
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
            coeurs: 0,
            memoire: 0,
            camera: true,
            camera_zone: 400,
            maj: true,
            veille: false,
            camera_webcam: None,
            account_name: None,
            unknown_keys: Vec::new(),
        }
    }
}

/// Clés d'anciennes versions, laissées dans le fichier : rien à signaler.
const OLD_KEYS: [&str; 1] = ["obs_path"];

fn unknown_keys(text: &str) -> Vec<String> {
    let table: toml::Table = toml::from_str(text).unwrap_or_default();
    table
        .keys()
        .filter(|k| !KEYS.contains(&k.as_str()) && !OLD_KEYS.contains(&k.as_str()))
        .cloned()
        .collect()
}

/// Ce qui est dit d'une clé inconnue, avec la clé connue la plus proche.
pub fn unknown_key_text(key: &str) -> String {
    let text = format!("Le réglage « {key} » n'existe pas dans config.toml : il est ignoré.");
    let lower = key.to_lowercase();
    match KEYS
        .iter()
        .map(|known| (distance(&lower, known), known))
        .min()
    {
        Some((d, known)) if d <= 2 => format!("{text} Tu voulais dire « {known} » ?"),
        _ => text,
    }
}

/// Nombre de lettres à ajouter, retirer ou changer pour passer de `a` à `b`.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let change = diagonal + usize::from(ca != *cb);
            diagonal = row[j + 1];
            row[j + 1] = change.min(row[j] + 1).min(diagonal + 1);
        }
    }
    row[b.len()]
}

impl Config {
    /// Charge la configuration : fichier absent → valeurs par défaut,
    /// champs absents → valeur par défaut du champ.
    pub fn load_or_default(path: &Path) -> anyhow::Result<Config> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let mut cfg: Config = toml::from_str(&text)
                    .with_context(|| format!("Configuration invalide : {}", path.display()))?;
                cfg.unknown_keys = unknown_keys(&text);
                Ok(cfg)
            }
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
