//! Enchaînement complet de la commande par défaut : installation si besoin,
//! démarrage, ouverture du compte choisi, lancement de Riot Mobile, fenêtre,
//! puis arrêt propre.

use crate::account_ops;
use crate::accounts::{accounts_path, Account, Registry};
use crate::app;
use crate::avd::{avd_complete, uses_play_store};
use crate::camera::{self, ActiveCamera};
use crate::chrono::{self, Step};
use crate::config::Config;
use crate::emulator;
use crate::hibernate;
use crate::menu::{resolve, Selection};
use crate::prerequis::Ready;
use crate::runner::{Bounded, CommandRunner};
use crate::sdk::SdkPaths;
use crate::setup;
use crate::shortcut::create_shortcut;
use std::process::Child;
use std::time::Duration;

/// Signature de `emulator::start`.
pub type StartFn<'a> = dyn Fn(&dyn CommandRunner, &Config) -> anyhow::Result<Option<Child>> + 'a;

/// Signature de `camera::prepare_camera`.
pub type CameraFn<'a> = dyn Fn(&dyn CommandRunner, &Config) -> Option<ActiveCamera> + 'a;

/// Signature de l'ouverture du compte choisi (`account_ops::enter`, registre
/// et raccourci déjà fixés).
pub type EnterFn<'a> =
    dyn Fn(&dyn CommandRunner, &Config, &Selection) -> anyhow::Result<Account> + 'a;

/// Ce que `run_all` demande ou annonce à celui qui le lance.
pub struct Hooks<'a> {
    /// Après l'installation d'Android, avant la caméra.
    pub starting: &'a dyn Fn(),
    /// Android est prêt : le compte à ouvrir ; `None` : tout éteindre.
    pub choose: &'a dyn Fn() -> Option<Selection>,
    /// Le compte est ouvert : vrai si la fenêtre a été fermée entre-temps ;
    /// Riot Mobile n'est alors pas lancé et tout s'éteint.
    pub closed: &'a dyn Fn() -> bool,
    /// Riot Mobile est lancé : bloque jusqu'à la fermeture de la fenêtre.
    pub window: &'a dyn Fn(&Config) -> anyhow::Result<()>,
    /// Appelé dès que la fermeture est décidée, quelle qu'en soit la cause,
    /// avant l'arrêt de l'émulateur. Il peut être appelé deux fois.
    pub closing: &'a dyn Fn(),
}

/// Attente maximale de chaque réponse d'Android juste après une reprise de veille.
const RESUMED_ANSWER: Duration = Duration::from_secs(30);

const REUSE_WARNING: &str =
    "La caméra sera active au prochain démarrage de l'émulateur (`riotdroid stop` puis relance).";

const CAMERA_READY: &str =
    "Caméra prête : un cadre vert suivra la souris dès que Riot Mobile ouvrira la caméra.";

/// Message de succès, seulement si l'émulateur vient d'être démarré (`started`)
/// avec la caméra.
pub fn ready_text(camera_active: bool, started: bool) -> Option<&'static str> {
    (camera_active && started).then_some(CAMERA_READY)
}

/// Avertissement quand la caméra est active mais que l'émulateur, réutilisé
/// (`started` faux), a démarré sans elle.
pub fn reuse_warning(camera_active: bool, started: bool) -> Option<&'static str> {
    (camera_active && !started).then_some(REUSE_WARNING)
}

/// Vrai si `sdkmanager`, `emulator` ou l'appareil virtuel (complet) est absent,
/// ou si l'appareil a été fait avec l'image Play Store.
pub fn needs_setup(cfg: &Config) -> bool {
    let paths = SdkPaths::new(&cfg.sdk_dir);
    !paths.sdkmanager.is_file()
        || !paths.emulator.is_file()
        || !avd_complete(cfg)
        || uses_play_store(cfg)
}

/// Appelle son action à la destruction.
struct OnDrop<'a>(&'a dyn Fn());

impl Drop for OnDrop<'_> {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// Installation si besoin, caméra, démarrage, ouverture du compte choisi,
/// lancement de l'appli, fenêtre ; puis arrêt de l'émulateur (seulement si
/// RiotDroid l'a lui-même démarré) et enfin libération de la caméra.
///
/// Rend `Reboot`, sans rien démarrer, si l'installation attend un redémarrage
/// de Windows.
pub fn run_all(r: &dyn CommandRunner, cfg: &Config, hooks: &Hooks<'_>) -> anyhow::Result<Ready> {
    let reg_path =
        accounts_path().ok_or_else(|| anyhow::anyhow!("Dossier de configuration introuvable."))?;
    let shortcut = |name: &str| create_shortcut(r, &std::env::current_exe()?, Some(name));
    let enter = |r: &dyn CommandRunner, cfg: &Config, sel: &Selection| {
        // Registre relu : il a pu changer pendant le démarrage d'Android.
        let sel = resolve(&Registry::load(&reg_path)?, sel)?;
        account_ops::enter(r, cfg, &reg_path, &sel, &shortcut)
    };
    run_all_with(
        r,
        cfg,
        hooks,
        &setup::run_setup,
        &emulator::start,
        &camera::prepare_camera,
        &enter,
    )
}

pub fn run_all_with(
    r: &dyn CommandRunner,
    cfg: &Config,
    hooks: &Hooks<'_>,
    setup: &dyn Fn(&dyn CommandRunner, &Config) -> anyhow::Result<Ready>,
    start: &StartFn<'_>,
    camera: &CameraFn<'_>,
    enter: &EnterFn<'_>,
) -> anyhow::Result<Ready> {
    // Sorties avant que l'émulateur soit à nous (installation, démarrage).
    let _closing_early = OnDrop(hooks.closing);
    if needs_setup(cfg) && setup(r, cfg)? == Ready::Reboot {
        return Ok(Ready::Reboot);
    }
    (hooks.starting)();
    chrono::reset();
    // Déclarée avant le garde de l'émulateur : détruite après lui, donc la
    // caméra n'est libérée qu'une fois l'émulateur arrêté.
    let mut camera = camera(r, cfg);
    chrono::mark(Step::Camera);
    let with_webcam;
    let start_cfg = match &camera {
        Some(cam) => {
            with_webcam = Config {
                camera_webcam: Some(cam.webcam.clone()),
                ..cfg.clone()
            };
            &with_webcam
        }
        None => cfg,
    };
    let was_ready = hibernate::ready(start_cfg);
    let child = start(r, start_cfg)?;
    // Une reprise ratée a déjà laissé place à un démarrage à froid.
    let mut resumed = was_ready && child.is_some() && hibernate::kept(start_cfg);
    chrono::mark(Step::Emulator);
    if let Some(text) = ready_text(camera.is_some(), child.is_some()) {
        println!("{text}");
    }
    if let Some(text) = reuse_warning(camera.is_some(), child.is_some()) {
        eprintln!("⚠ {text}");
        // L'émulateur réutilisé n'a pas la caméra : elle ne servirait
        // à rien pendant cette session, elle est fermée tout de suite.
        drop(camera.take());
    }
    // Le garde arrête l'émulateur démarré par RiotDroid à la sortie de la
    // fonction, y compris si la fenêtre panique.
    let mut guard = child.map(|child| EmulatorGuard {
        r,
        cfg: start_cfg,
        child,
        save: false,
    });
    // Déclarée après le garde : détruite avant lui.
    let _closing = OnDrop(hooks.closing);
    let Some(sel) = (hooks.choose)() else {
        return Ok(Ready::Continue);
    };
    chrono::skip();
    // Compte ouvert puis Riot Mobile lancé ; `None` si la fenêtre a été fermée avant.
    let open = |r: &dyn CommandRunner| -> anyhow::Result<Option<Account>> {
        let account = enter(r, cfg, &sel).inspect_err(|e| app::remember_refusal(cfg, e))?;
        if (hooks.closed)() {
            return Ok(None);
        }
        app::launch_as(r, cfg, account.user, hooks.closed)?;
        Ok(Some(account))
    };
    // Une erreur de l'ouverture du compte, du lancement ou de la fenêtre
    // l'emporte sur celle de l'arrêt (affichée seulement).
    let launched = loop {
        let bounded = Bounded {
            inner: r,
            limit: RESUMED_ANSWER,
        };
        match open(if resumed { &bounded } else { r }) {
            // Repris de veille, Android peut se figer juste après : une seule fois,
            // il est redémarré à froid et le compte rouvert.
            Err(e) if resumed && !(hooks.closed)() => {
                eprintln!("⚠ Android ne va pas bien après sa mise en veille, redémarrage : {e:#}");
                resumed = false;
                // Arrête l'émulateur sans l'enregistrer.
                drop(guard.take());
                hibernate::forget(r, start_cfg);
                guard = start(r, start_cfg)?.map(|child| EmulatorGuard {
                    r,
                    cfg: start_cfg,
                    child,
                    save: false,
                });
            }
            result => break result,
        }
    };
    let window_cfg = match &launched {
        Ok(None) => return Ok(Ready::Continue),
        Ok(Some(account)) => Config {
            account_name: Some(account.name.clone()),
            ..cfg.clone()
        },
        Err(_) => cfg.clone(),
    };
    if launched.is_ok() {
        // Un journal impossible à écrire ne gêne pas l'ouverture.
        let _ = chrono::write(&cfg.sdk_dir.join("demarrage.csv"));
    }
    let shown = launched.and_then(|_| (hooks.window)(&window_cfg));
    // Seule une fermeture normale de la fenêtre enregistre l'état d'Android.
    if shown.is_ok() {
        if let Some(g) = guard.as_mut() {
            g.save = true;
        }
    }
    shown?;
    Ok(Ready::Continue)
}

/// Arrête l'émulateur que RiotDroid a démarré quand il est détruit. Si la
/// fenêtre s'est fermée normalement, l'état d'Android est enregistré d'abord.
struct EmulatorGuard<'a> {
    r: &'a dyn CommandRunner,
    /// Celle du démarrage, webcam comprise : la veille est marquée pour elle.
    cfg: &'a Config,
    child: Child,
    save: bool,
}

impl Drop for EmulatorGuard<'_> {
    fn drop(&mut self) {
        // Pas pendant une panique : l'état serait peut-être incohérent.
        let keep = self.save && !std::thread::panicking();
        hibernate::close(self.r, self.cfg, &mut self.child, keep);
    }
}
