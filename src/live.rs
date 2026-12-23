//! Relit `config.toml` pendant une session ouverte, pour appliquer aussitôt ce qui peut l'être.

use crate::config::Config;
use std::path::PathBuf;

/// Surveille le fichier de configuration. Un changement réel est rendu une seule fois ; un fichier
/// illisible ou cassé garde la dernière configuration valide ; un fichier absent vaut les réglages d'origine.
pub struct Watcher {
    path: PathBuf,
    current: Config,
}

impl Watcher {
    pub fn new(path: PathBuf, current: Config) -> Self {
        Self { path, current }
    }

    /// La nouvelle configuration, si elle diffère de la précédente.
    pub fn poll(&mut self) -> Option<Config> {
        let next = Config::load_or_default(&self.path).ok()?;
        if next == self.current {
            return None;
        }
        self.current = next.clone();
        Some(next)
    }
}
