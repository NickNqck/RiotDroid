//! `reglages.toml` : les cases de « Réglages ». Séparé de `config.toml`, que
//! l'utilisateur écrit à la main ; la fenêtre n'y change que les clés réglées.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::accounts::accounts_path;
use crate::state::write_atomically;

/// Les réglages de la fenêtre des comptes, tous cochés par défaut.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub animations: bool,
    /// Préparer Android à l'avance.
    #[serde(rename = "prechargement")]
    pub preload: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            animations: true,
            preload: true,
        }
    }
}

/// À côté de `comptes.toml`.
pub fn settings_path() -> Option<PathBuf> {
    accounts_path().map(|p| p.with_file_name("reglages.toml"))
}

impl Settings {
    /// Fichier absent ou illisible, clé manquante : la valeur par défaut.
    pub fn load(path: &Path) -> Settings {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        write_atomically(path, &toml::to_string(self)?)
    }
}
