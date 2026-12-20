//! Enchaînement complet de la commande par défaut : installation si besoin,
//! démarrage, lancement de Riot Mobile, fenêtre, puis arrêt propre.

use crate::app::{self, Launched, PLAY_STORE_MESSAGE};
use crate::avd::avd_dir;
use crate::config::Config;
use crate::emulator;
use crate::runner::CommandRunner;
use crate::sdk::SdkPaths;
use crate::setup;
use std::process::Child;
use std::time::{Duration, Instant};

/// Délai laissé au processus de l'émulateur pour se terminer après `emu kill`.
const EXIT_WAIT: Duration = Duration::from_secs(10);

/// Signature de `emulator::start`.
pub type StartFn<'a> = dyn Fn(&dyn CommandRunner, &Config) -> anyhow::Result<Option<Child>> + 'a;

/// Vrai si `sdkmanager`, `emulator` ou l'appareil virtuel est absent.
pub fn needs_setup(cfg: &Config) -> bool {
    let paths = SdkPaths::new(&cfg.sdk_dir);
    !paths.sdkmanager.is_file() || !paths.emulator.is_file() || !avd_dir(cfg).is_dir()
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
    let child = start(r, cfg)?;
    let result = app::launch(r, cfg).and_then(|launched| {
        if launched == Launched::PlayStore {
            println!("{PLAY_STORE_MESSAGE}");
        }
        window(cfg)
    });
    if let Some(mut child) = child {
        // L'erreur de la fenêtre ou du lancement l'emporte sur celle de l'arrêt.
        if let Err(e) = emulator::stop(r, cfg) {
            eprintln!("✘ Arrêt de l'émulateur impossible : {e:#}");
        }
        wait_or_kill(&mut child);
    }
    result
}

fn wait_or_kill(child: &mut Child) {
    let deadline = Instant::now() + EXIT_WAIT;
    while Instant::now() < deadline {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
}
