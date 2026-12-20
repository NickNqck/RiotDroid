//! Enchaînement complet de la commande par défaut : installation si besoin,
//! démarrage, lancement de Riot Mobile, fenêtre, puis arrêt propre.

use crate::app::{self, Launched, PLAY_STORE_MESSAGE};
use crate::avd::avd_complete;
use crate::config::Config;
use crate::emulator;
use crate::runner::CommandRunner;
use crate::sdk::SdkPaths;
use crate::setup;
use std::process::Child;

/// Signature de `emulator::start`.
pub type StartFn<'a> = dyn Fn(&dyn CommandRunner, &Config) -> anyhow::Result<Option<Child>> + 'a;

/// Vrai si `sdkmanager`, `emulator` ou l'appareil virtuel (complet) est absent.
pub fn needs_setup(cfg: &Config) -> bool {
    let paths = SdkPaths::new(&cfg.sdk_dir);
    !paths.sdkmanager.is_file() || !paths.emulator.is_file() || !avd_complete(cfg)
}

/// Installation si besoin, démarrage, lancement de l'appli, fenêtre ; puis arrêt
/// de l'émulateur, mais seulement si RiotDroid l'a lui-même démarré.
pub fn run_all(
    r: &dyn CommandRunner,
    cfg: &Config,
    window: &dyn Fn(&Config) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    run_all_with(r, cfg, window, &setup::run_setup, &emulator::start)
}

pub fn run_all_with(
    r: &dyn CommandRunner,
    cfg: &Config,
    window: &dyn Fn(&Config) -> anyhow::Result<()>,
    setup: &dyn Fn(&dyn CommandRunner, &Config) -> anyhow::Result<()>,
    start: &StartFn<'_>,
) -> anyhow::Result<()> {
    if needs_setup(cfg) {
        setup(r, cfg)?;
    }
    // Le garde arrête l'émulateur démarré par RiotDroid à la sortie de la
    // fonction, y compris si la fenêtre panique.
    let _guard = start(r, cfg)?.map(|child| EmulatorGuard { r, cfg, child });
    // L'erreur de la fenêtre ou du lancement l'emporte sur celle de l'arrêt
    // (affichée seulement).
    app::launch(r, cfg).and_then(|launched| {
        if launched == Launched::PlayStore {
            println!("{PLAY_STORE_MESSAGE}");
        }
        window(cfg)
    })
}

/// Arrête l'émulateur que RiotDroid a démarré quand il est détruit.
struct EmulatorGuard<'a> {
    r: &'a dyn CommandRunner,
    cfg: &'a Config,
    child: Child,
}

impl Drop for EmulatorGuard<'_> {
    fn drop(&mut self) {
        if let Err(e) = emulator::stop(self.r, self.cfg) {
            eprintln!("✘ Arrêt de l'émulateur impossible : {e:#}");
        }
        emulator::wait_or_kill(&mut self.child);
    }
}
