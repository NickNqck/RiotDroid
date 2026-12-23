//! Lit sur le disque ce que la fenêtre affiche. Rien n'est écrit, sauf le reste
//! d'un `etat.toml` périmé que `state::read` supprime.

use crate::accounts::Registry;
use crate::app;
use crate::camera_install::{self, InstallState};
use crate::config::Config;
use crate::flow::needs_setup;
use crate::launcher::model::Facts;
use crate::state;
use std::path::PathBuf;

/// Les fichiers lus.
pub struct Sources {
    /// `comptes.toml`.
    pub accounts: PathBuf,
    /// `etat.toml`.
    pub state: PathBuf,
    /// `instance.toml`.
    pub instance: PathBuf,
}

/// Les faits du moment. `camera` vient de `camera_state`, lu moins souvent.
pub fn read_facts(sources: &Sources, cfg: &Config, camera: Option<InstallState>) -> Facts {
    Facts {
        accounts: Registry::load(&sources.accounts).map_err(|e| format!("{e:#}")),
        needs_setup: needs_setup(cfg),
        state: state::read(&sources.state, &sources.instance),
        camera,
        app: app::remembered(cfg),
        config: Ok(cfg.clone()),
    }
}

/// L'état de la caméra ; `None` si `camera = false` ou hors de Windows.
pub fn camera_state(cfg: &Config) -> Option<InstallState> {
    camera_install::install_dir()
        .filter(|_| cfg.camera)
        .map(|dir| camera_install::state(&dir))
}
