//! Fenêtre RiotDroid : affiche l'écran Android et renvoie souris et clavier à l'émulateur.
//!
//! winit tourne sur le thread principal dès le départ (`with_window`) ; le travail (démarrer
//! Android, ouvrir le compte) se fait dans un autre, qui pilote la fenêtre par `WindowScreen`.
//! Un thread à part détient le runtime tokio et la connexion gRPC. Seule la dernière image compte : elle remplace la précédente dans un
//! `Arc<Mutex<Option<Frame>>>` et un événement sans données réveille la boucle de la fenêtre.
//! Un dernier thread suit les comptes demandés par les autres RiotDroid.

use crate::accounts::Account;
use crate::config::{default_config_path, Config};
use crate::grpc::{flip_rows, Emu, Frame};
use crate::input::{fit, is_paste, paste_text, Action, InputState, Viewport};
use crate::instance::Inbox;
use crate::loader::{fade, Loader, Pace, Step};
use crate::menu::Selection;
use crate::settings::Settings;
use crate::switch::{run_requests, SwitchEvent};
use crate::title::Title;
use anyhow::{anyhow, bail, Context as _};
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use tokio_stream::StreamExt;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState};
use winit::monitor::MonitorHandle;
use winit::window::{Window, WindowAttributes, WindowId};

const RECONNECT_DELAY: Duration = Duration::from_secs(2);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
/// Délai laissé au thread gRPC pour envoyer les dernières actions avant l'arrêt forcé.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(1);
/// Attente, à la fermeture, de la fin d'un changement de compte.
const SWITCH_WAIT: Duration = Duration::from_secs(90);
/// Pause entre deux caractères collés, pour ne pas saturer le clavier d'Android.
const PASTE_DELAY: Duration = Duration::from_millis(5);
/// Durée du fondu de l'écran de chargement vers Android.
const FADE: Duration = Duration::from_millis(250);
/// Intervalle de relecture des réglages pendant le chargement.
const SETTINGS_CHECK: Duration = Duration::from_millis(500);
/// Taille de la fenêtre sans écran connu (pixels logiques).
const FALLBACK_SIZE: (f64, f64) = (540.0, 1200.0);

/// Taille initiale de la fenêtre (pixels logiques) : 85 % de la hauteur de
/// l'écran, largeur = hauteur × 9/20 (format du Pixel 7) ; 540×1200 sans écran.
pub fn initial_size(monitor_h_logical: Option<f64>) -> (f64, f64) {
    match monitor_h_logical {
        Some(mh) => {
            let h = mh * 0.85;
            (h * 9.0 / 20.0, h)
        }
        None => FALLBACK_SIZE,
    }
}

/// Place d'une fenêtre de taille `size` voulue en `at`, ramenée tout entière sur
/// son écran (position, taille). Trop haute, elle est centrée ; plus grande que
/// l'écran, son coin en haut à gauche reste visible.
pub fn placed(at: (i32, i32), size: (u32, u32), monitor: ((i32, i32), (u32, u32))) -> (i32, i32) {
    let ((left, top), (width, height)) = monitor;
    let room = |all: u32, own: u32| all.saturating_sub(own) as i32;
    let (room_x, room_y) = (room(width, size.0), room(height, size.1));
    let x = at.0.clamp(left, left + room_x);
    let y = if (top..=top + room_y).contains(&at.1) {
        at.1
    } else {
        // Au milieu : le bas d'un écran est souvent pris par la barre des tâches.
        top + room_y / 2
    };
    (x, y)
}

/// Le logo de RiotDroid, déjà dans l'exe.
#[cfg(windows)]
fn with_logo(attributes: WindowAttributes) -> WindowAttributes {
    use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
    let icon = |size: u32| {
        winit::window::Icon::from_resource(1, Some(winit::dpi::PhysicalSize::new(size, size))).ok()
    };
    attributes
        .with_window_icon(icon(16))
        .with_taskbar_icon(icon(48))
}

#[cfg(not(windows))]
fn with_logo(attributes: WindowAttributes) -> WindowAttributes {
    attributes
}

/// `initial_size` pour cet écran (hauteur physique convertie en pixels logiques).
fn size_for(monitor: Option<MonitorHandle>) -> (f64, f64) {
    initial_size(monitor.map(|m| f64::from(m.size().height) / m.scale_factor()))
}

/// Pixels d'un défilement fin (pavé tactile) comptés comme une ligne de molette.
const PIXELS_PER_LINE: f32 = 40.0;

/// Événements envoyés à la boucle de la fenêtre par les autres threads.
#[derive(Debug, Clone, PartialEq)]
pub enum UserEvent {
    /// Affiche cette étape du chargement, en créant la fenêtre s'il le faut.
    Show(Step),
    /// Android va s'afficher, avec ce compte ouvert.
    Open(Option<String>),
    /// Ferme la fenêtre, comme la croix.
    Close,
    /// Le travail est terminé : la boucle s'arrête.
    Done,
    /// Une nouvelle image attend dans `Shared::latest`.
    FrameReady,
    /// L'écran de l'émulateur arrive (première connexion ou reconnexion).
    Connected,
    /// La connexion à l'émulateur est perdue.
    Lost,
    /// Où en est un compte demandé par un autre RiotDroid.
    Switch(SwitchEvent),
}

/// Ouvre dans Android le compte demandé et lance Riot Mobile.
pub type OpenAccount = Arc<dyn Fn(&Selection) -> anyhow::Result<Account> + Send + Sync>;

/// Vrai une fois la fenêtre fermée.
pub type Closed = Arc<dyn Fn() -> bool + Send + Sync>;

/// Faux pendant un changement de compte ou un chargement : rien ne doit partir
/// vers Android.
pub fn accepts_input(title: &Title, loading: bool) -> bool {
    title.switching.is_none() && !loading
}

/// Ce que la fenêtre dessine.
#[derive(Debug, Clone, Copy, PartialEq)]
enum View {
    Loader,
    /// L'écran de chargement s'efface devant Android.
    Fade,
    Android,
    Black,
}

/// `frame` : une image d'Android est disponible.
fn shown(loading: bool, fading: bool, frame: bool) -> View {
    match (loading, fading, frame) {
        (true, _, _) => View::Loader,
        (false, true, true) => View::Fade,
        (false, false, true) => View::Android,
        (false, _, false) => View::Black,
    }
}

/// L'écran de chargement et son rythme, sans fenêtre.
struct Loading {
    screen: Loader,
    active: bool,
    /// Un changement de compte est en cours : les images d'Android, qui
    /// continuent d'arriver, ne terminent pas le chargement.
    switching: bool,
    /// Début du fondu.
    fade: Option<Instant>,
    settings: Option<PathBuf>,
    animated: bool,
    next_settings: Instant,
    next_image: Instant,
    pace: Pace,
    /// L'écran de chargement sous Android, pendant le fondu.
    under: Vec<u32>,
}

impl Loading {
    /// `settings` : `reglages.toml` ; sans lui, les réglages par défaut.
    fn new(settings: Option<PathBuf>, now: Instant) -> Loading {
        let mut loading = Loading {
            screen: Loader::new(now),
            active: true,
            switching: false,
            fade: None,
            settings,
            animated: true,
            next_settings: now + SETTINGS_CHECK,
            next_image: now,
            pace: Pace::default(),
            under: Vec::new(),
        };
        loading.read_settings();
        loading
    }

    fn read_settings(&mut self) {
        let settings = self.settings.as_deref().map(Settings::load);
        self.animated = settings.unwrap_or_default().animations;
    }

    /// Une image d'Android est arrivée.
    fn image(&mut self, now: Instant) {
        if !self.switching {
            self.end(now);
        }
    }

    fn switch(&mut self, event: &SwitchEvent, now: Instant) {
        match event {
            SwitchEvent::Started(name) => {
                if !self.active {
                    // Repart de zéro, sinon le trait de progression reculerait.
                    self.screen = Loader::new(now);
                    self.active = true;
                    self.fade = None;
                }
                self.switching = true;
                self.screen.set_step(Step::Account(name.clone()), now);
            }
            SwitchEvent::Opened(_) | SwitchEvent::Failed(_) => {
                self.switching = false;
                self.end(now);
            }
            SwitchEvent::Focus => {}
        }
    }

    fn end(&mut self, now: Instant) {
        if self.active {
            self.active = false;
            self.fade = self.animated.then_some(now);
        }
    }

    /// Opacité d'Android par-dessus l'écran de chargement ; `None` hors fondu.
    fn fade_alpha(&self, now: Instant) -> Option<u8> {
        let elapsed = now.saturating_duration_since(self.fade?);
        (elapsed < FADE).then(|| (elapsed.as_millis() * 255 / FADE.as_millis()) as u8)
    }

    /// Ce qu'il faut faire à `now` : redessiner ou non, et quand revenir.
    fn tick(&mut self, now: Instant) -> (bool, Option<Instant>) {
        let mut redraw = false;
        if self.active && now >= self.next_settings {
            let before = self.animated;
            self.read_settings();
            self.next_settings = now + SETTINGS_CHECK;
            redraw = self.animated != before;
        }
        if self.fade.is_some() && self.fade_alpha(now).is_none() {
            // Le fondu vient de finir : une dernière image, d'Android seul.
            self.fade = None;
            redraw = true;
        }
        let moving = self.fade.is_some() || (self.active && self.animated);
        if moving && now >= self.next_image {
            redraw = true;
            self.next_image += self.pace.interval();
            if self.next_image <= now {
                self.next_image = now + self.pace.interval();
            }
        }
        let image = moving.then_some(self.next_image);
        let settings = self.active.then_some(self.next_settings);
        (redraw, image.into_iter().chain(settings).min())
    }
}

/// Vrai si le thread gRPC doit envoyer `action`. Pendant un changement de
/// compte, seul le relâchement d'un doigt resté posé passe.
fn forwards(action: &Action, switching: bool, finger_down: bool) -> bool {
    !switching || (finger_down && matches!(action, Action::Touch { pressed: false, .. }))
}

/// Données partagées entre le thread gRPC et la fenêtre.
#[derive(Default)]
struct Shared {
    latest: Mutex<Option<Frame>>,
    /// Vrai tant qu'un `FrameReady` est envoyé mais pas encore traité (évite d'empiler).
    wake_pending: AtomicBool,
    /// Vrai pendant un changement de compte. Posé par le thread des comptes
    /// avant qu'il touche à Android, pour arrêter aussi un collage en cours.
    switching: AtomicBool,
    /// Vrai depuis une connexion perdue, jusqu'à la prochaine ouverture réussie
    /// d'un compte.
    lost: AtomicBool,
    session: Mutex<Session>,
    /// Prévient `WindowScreen::run` de la fermeture.
    closing: Condvar,
}

/// Ce qui change à l'ouverture d'Android et à la fermeture de la fenêtre.
#[derive(Default)]
struct Session {
    /// Vers le thread gRPC, tant qu'il tourne.
    actions: Option<mpsc::UnboundedSender<Action>>,
    closed: bool,
}

impl Shared {
    fn session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn closed(&self) -> bool {
        self.session().closed
    }

    /// Envoie `action` à Android, ou la perd s'il n'est pas affiché.
    fn send(&self, action: Option<Action>) {
        if let (Some(action), Some(actions)) = (action, &self.session().actions) {
            // Le thread gRPC peut être en train de se reconnecter : l'action est alors perdue.
            let _ = actions.send(action);
        }
    }

    /// Ferme le canal des actions : le thread gRPC envoie les actions restantes
    /// puis s'arrête de lui-même.
    fn close(&self) {
        let mut session = self.session();
        session.actions = None;
        session.closed = true;
        self.closing.notify_all();
    }

    fn wait_closed(&self) {
        let mut session = self.session();
        while !session.closed {
            session = self
                .closing
                .wait(session)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

fn lock(m: &Mutex<Option<Frame>>) -> MutexGuard<'_, Option<Frame>> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Copie `frame` mise à l'échelle au plus proche dans le rectangle `vp` de `dst`
/// (`dst_w` × `dst_h` pixels `0x00RRGGBB`). Les pixels hors de `vp` restent intacts.
pub fn scale_nearest(frame: &Frame, vp: Viewport, dst: &mut [u32], dst_w: u32, dst_h: u32) {
    let (fw, fh) = (frame.width as usize, frame.height as usize);
    if !drawable(frame) || vp.w == 0 || vp.h == 0 {
        return;
    }
    let (dw, dh) = (dst_w as usize, dst_h as usize);
    let (vx, vy, vw, vh) = (vp.x as usize, vp.y as usize, vp.w as usize, vp.h as usize);
    let x_end = vx.saturating_add(vw).min(dw);
    let y_end = vy.saturating_add(vh).min(dh);
    if vx >= x_end || vy >= y_end {
        return;
    }
    // Colonne source de chaque colonne de destination, calculée une seule fois.
    let cols: Vec<usize> = (vx..x_end)
        .map(|x| ((x - vx) as u64 * fw as u64 / vw as u64) as usize)
        .collect();
    let mut row_cache: Vec<u32> = vec![0; fw];
    let mut cached_row = usize::MAX;
    for y in vy..y_end {
        let start = y * dw + vx;
        let Some(out) = dst.get_mut(start..start + cols.len()) else {
            return;
        };
        let sy = ((y - vy) as u64 * fh as u64 / vh as u64) as usize;
        if sy != cached_row {
            let src = &frame.rgba[sy * fw * 4..(sy + 1) * fw * 4];
            crate::grpc::rgba_to_softbuffer(src, &mut row_cache);
            cached_row = sy;
        }
        for (o, &sx) in out.iter_mut().zip(&cols) {
            *o = row_cache[sx];
        }
    }
}

/// Vrai si l'image a une taille non nulle et assez d'octets pour la dessiner.
fn drawable(frame: &Frame) -> bool {
    let (fw, fh) = (frame.width as u128, frame.height as u128);
    fw != 0 && fh != 0 && frame.rgba.len() as u128 >= fw * fh * 4
}

/// Remplit de `color` les pixels de `dst` (`dst_w` × `dst_h`) hors du rectangle `vp`
/// (les bandes noires) ; l'intérieur de `vp` reste intact.
pub fn fill_outside(dst: &mut [u32], dst_w: u32, dst_h: u32, vp: Viewport, color: u32) {
    let (dw, dh) = (dst_w as usize, dst_h as usize);
    if dw == 0 || dst.len() < dw.saturating_mul(dh) {
        return;
    }
    let x0 = (vp.x as usize).min(dw);
    let x1 = (vp.x as usize).saturating_add(vp.w as usize).min(dw);
    let y0 = (vp.y as usize).min(dh);
    let y1 = (vp.y as usize).saturating_add(vp.h as usize).min(dh);
    for (y, row) in dst.chunks_exact_mut(dw).take(dh).enumerate() {
        if y < y0 || y >= y1 || x0 >= x1 {
            row.fill(color);
        } else {
            row[..x0].fill(color);
            row[x1..].fill(color);
        }
    }
}

/// Attend la fin de `thread`, au plus tard à `deadline`.
fn wait_until(thread: &JoinHandle<()>, deadline: Instant) {
    while !thread.is_finished() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Pilote la fenêtre depuis un autre thread que le sien.
#[derive(Clone)]
pub struct WindowScreen {
    proxy: EventLoopProxy<UserEvent>,
    shared: Arc<Shared>,
}

impl WindowScreen {
    /// Affiche cette étape du chargement ; crée la fenêtre la première fois.
    pub fn show(&self, step: Step) {
        self.send(UserEvent::Show(step));
    }

    /// Vrai une fois la fenêtre fermée, par l'utilisateur ou par une erreur.
    pub fn closed(&self) -> bool {
        self.shared.closed()
    }

    /// `closed`, à garder par un compte qui s'ouvre.
    pub fn closed_check(&self) -> Closed {
        let shared = Arc::clone(&self.shared);
        Arc::new(move || shared.closed())
    }

    /// Ferme la fenêtre, sans attendre.
    pub fn close(&self) {
        self.send(UserEvent::Close);
    }

    fn send(&self, event: UserEvent) {
        // Boucle terminée : plus de fenêtre à prévenir.
        let _ = self.proxy.send_event(event);
    }

    /// Affiche Android et bloque le thread appelant jusqu'à la fermeture. Les
    /// demandes de `inbox` sont suivies avec `open`. Une erreur de la fenêtre
    /// la ferme aussi ; c'est `with_window` qui la rend.
    pub fn run(&self, cfg: &Config, inbox: Option<Inbox>, open: OpenAccount) -> anyhow::Result<()> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .context("impossible de démarrer le runtime tokio")?;
        let (action_tx, action_rx) = mpsc::unbounded_channel::<Action>();
        let (stop_tx, stop_rx) = watch::channel(false);
        {
            let mut session = self.shared.session();
            if session.closed {
                return Ok(());
            }
            session.actions = Some(action_tx);
        }
        self.send(UserEvent::Open(cfg.account_name.clone()));
        let flip = Arc::new(AtomicBool::new(cfg.flip_frames));
        let live_stop = Arc::new(AtomicBool::new(false));
        follow_config(cfg, Arc::clone(&flip), Arc::clone(&live_stop));
        if let Some(inbox) = &inbox {
            follow_close(inbox.clone(), self.proxy.clone(), Arc::clone(&live_stop));
        }
        let link = Link {
            port: cfg.grpc_port,
            flip,
            shared: Arc::clone(&self.shared),
            proxy: self.proxy.clone(),
        };
        let grpc_thread = std::thread::Builder::new()
            .name("riotdroid-grpc".to_string())
            .spawn(move || {
                runtime.block_on(supervise(link, action_rx, stop_rx));
                runtime.shutdown_timeout(Duration::from_millis(500));
            })
            .context("impossible de démarrer le thread gRPC")?;
        let accounts_thread = match inbox {
            Some(inbox) => Some(self.follow_requests(inbox, cfg.account_name.clone(), open)?),
            None => None,
        };

        self.shared.wait_closed();
        // Le canal des actions est fermé : `stop` ne sert qu'en dernier recours.
        let start = Instant::now();
        wait_until(&grpc_thread, start + SHUTDOWN_GRACE);
        let _ = stop_tx.send(true);
        wait_until(&grpc_thread, start + SHUTDOWN_TIMEOUT);
        if grpc_thread.is_finished() {
            let _ = grpc_thread.join();
        }
        // Sinon le thread est abandonné : il s'arrêtera avec le processus.

        live_stop.store(true, Ordering::Relaxed);
        // Un changement de compte en cours se termine avant l'arrêt d'Android.
        if let Some(thread) = accounts_thread {
            wait_until(&thread, Instant::now() + SWITCH_WAIT);
            if thread.is_finished() {
                let _ = thread.join();
            }
        }
        Ok(())
    }

    /// Suit, dans un thread à part, les comptes demandés par les autres RiotDroid.
    fn follow_requests(
        &self,
        inbox: Inbox,
        current: Option<String>,
        open: OpenAccount,
    ) -> anyhow::Result<JoinHandle<()>> {
        let screen = self.clone();
        std::thread::Builder::new()
            .name("riotdroid-comptes".to_string())
            .spawn(move || {
                let shared = &screen.shared;
                let notify = |event: SwitchEvent| {
                    match event {
                        SwitchEvent::Started(_) => shared.switching.store(true, Ordering::SeqCst),
                        SwitchEvent::Opened(_) | SwitchEvent::Failed(_) => {
                            shared.switching.store(false, Ordering::SeqCst)
                        }
                        SwitchEvent::Focus => {}
                    }
                    screen.send(UserEvent::Switch(event));
                };
                run_requests(&|| inbox.next(), current, &shared.lost, &*open, &notify);
            })
            .context("impossible de démarrer le thread des comptes")
    }
}

/// Envoie `Done` à la fin du travail, même s'il panique.
struct DoneOnDrop(EventLoopProxy<UserEvent>);

impl Drop for DoneOnDrop {
    fn drop(&mut self) {
        let _ = self.0.send_event(UserEvent::Done);
    }
}

/// Ferme tout quand la boucle est finie, même sur une panique : plus aucune
/// demande n'est acceptée, et `WindowScreen::run` n'attend plus.
struct CloseOnDrop {
    shared: Arc<Shared>,
    inbox: Option<Inbox>,
}

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        if let Some(inbox) = &self.inbox {
            inbox.close();
        }
        self.shared.close();
    }
}

/// Fait tourner la boucle de la fenêtre sur ce thread (le principal) et `work`
/// dans un autre. Rend ce que rend `work`, une fois les deux terminés, ou
/// l'erreur de la fenêtre. Sans écran, `work` n'est pas appelé.
///
/// `settings` : `reglages.toml`, relu pendant le chargement. `inbox` est fermée
/// avec la fenêtre.
pub fn with_window<T: Send>(
    settings: Option<PathBuf>,
    inbox: Option<Inbox>,
    work: impl FnOnce(&WindowScreen) -> T + Send,
) -> anyhow::Result<T> {
    let shared = Arc::new(Shared::default());
    let close = CloseOnDrop {
        shared: Arc::clone(&shared),
        inbox: inbox.clone(),
    };
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .context("impossible de créer la boucle d'événements de la fenêtre")?;
    let done = DoneOnDrop(event_loop.create_proxy());
    let screen = WindowScreen {
        proxy: event_loop.create_proxy(),
        shared: Arc::clone(&shared),
    };
    let mut app = WindowApp {
        window: None,
        surface: None,
        frame: None,
        input: InputState::default(),
        shared,
        error: None,
        title: Title::default(),
        mods: ModifiersState::empty(),
        inbox,
        loading: Loading::new(settings, Instant::now()),
    };
    let (run_result, worked) = std::thread::scope(|scope| {
        // Détruite avant l'attente de `work`, qui sinon pourrait ne pas finir.
        let close = close;
        let worker = std::thread::Builder::new()
            .name("riotdroid-travail".to_string())
            .spawn_scoped(scope, move || {
                let _done = done;
                work(&screen)
            })
            .context("impossible de démarrer le thread de travail")?;
        let run_result = event_loop.run_app(&mut app);
        // Boucle arrêtée par une erreur : la fenêtre ne doit pas rester figée.
        app.close();
        drop(close);
        anyhow::Ok((run_result, worker.join()))
    })?;
    let value = worked.unwrap_or_else(|panic| std::panic::resume_unwind(panic));
    run_result.context("erreur de la boucle d'événements de la fenêtre")?;
    match app.error {
        Some(e) => Err(e),
        None => Ok(value),
    }
}

/// Ce dont le thread gRPC a besoin pour parler à la fenêtre.
struct Link {
    port: u16,
    /// Lu à chaque image : « Retourner les images » se change pendant la session.
    flip: Arc<AtomicBool>,
    shared: Arc<Shared>,
    proxy: EventLoopProxy<UserEvent>,
}

/// Connecte, puis reconnecte toutes les 2 s après chaque échec, jusqu'à l'arrêt.
async fn supervise(
    link: Link,
    mut actions: mpsc::UnboundedReceiver<Action>,
    mut stop: watch::Receiver<bool>,
) {
    // Doigt posé côté Android (dernier toucher envoyé avec `pressed`), entre deux sessions.
    let mut finger: Option<(i32, i32)> = None;
    loop {
        if *stop.borrow() {
            return;
        }
        // Les actions faites pendant la coupure n'ont plus de sens : on les jette.
        while actions.try_recv().is_ok() {}
        let result = tokio::select! {
            r = session(&link, &mut actions, &mut finger) => r,
            _ = stop.changed() => return,
        };
        if result.is_ok() {
            // Fenêtre fermée (canal des actions ou boucle d'événements terminés).
            return;
        }
        link.shared.lost.store(true, Ordering::SeqCst);
        if link.proxy.send_event(UserEvent::Lost).is_err() {
            return;
        }
        tokio::select! {
            _ = tokio::time::sleep(RECONNECT_DELAY) => {}
            _ = stop.changed() => return,
        }
    }
}

/// Une connexion : lit les images et envoie les actions jusqu'à la première erreur.
/// `Ok(())` signifie que la fenêtre est fermée (canal des actions fermé) ; toute coupure donne `Err`.
async fn session(
    link: &Link,
    actions: &mut mpsc::UnboundedReceiver<Action>,
    finger: &mut Option<(i32, i32)>,
) -> anyhow::Result<()> {
    let mut emu = Emu::connect(link.port).await?;
    // Un doigt resté posé lors de la coupure précédente est relâché d'abord.
    if let Some((x, y)) = *finger {
        emu.touch(x, y, false).await?;
        *finger = None;
    }
    let mut stream = Box::pin(emu.frames(0).await?);
    // Boucle d'événements fermée : la fin de session vient du canal des actions.
    let _ = link.proxy.send_event(UserEvent::Connected);
    let mut input_emu = emu.clone();

    let frames = async {
        while let Some(item) = stream.next().await {
            let mut frame = item?;
            if link.flip.load(Ordering::Relaxed) {
                flip_rows(&mut frame);
            }
            // Verrou relâché avant tout `.await`.
            *lock(&link.shared.latest) = Some(frame);
            if !link.shared.wake_pending.swap(true, Ordering::AcqRel)
                && link.proxy.send_event(UserEvent::FrameReady).is_err()
            {
                // Fenêtre fermée : on laisse `inputs` envoyer les dernières actions
                // (relâcher le doigt) et terminer la session.
                return std::future::pending().await;
            }
        }
        bail!("flux de l'écran terminé par l'émulateur")
    };
    let inputs = async {
        let switching = || link.shared.switching.load(Ordering::SeqCst);
        while let Some(action) = actions.recv().await {
            if !forwards(&action, switching(), finger.is_some()) {
                continue;
            }
            match action {
                Action::Touch { x, y, pressed } => {
                    // Noté avant l'envoi : en cas d'échec, le doigt est supposé posé.
                    *finger = pressed.then_some((x, y));
                    input_emu.touch(x, y, pressed).await?
                }
                Action::Text(s) => input_emu.text(&s).await?,
                Action::Paste(s) => {
                    for c in s.chars() {
                        // Le reste ne doit pas arriver dans l'autre compte.
                        if switching() {
                            break;
                        }
                        input_emu.text(c.encode_utf8(&mut [0; 4])).await?;
                        tokio::time::sleep(PASTE_DELAY).await;
                    }
                }
                Action::Key(k) => input_emu.key(k).await?,
            }
        }
        Ok(())
    };
    tokio::select! {
        r = frames => r,
        r = inputs => r,
    }
}

struct WindowApp {
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    /// Dernière image affichée.
    frame: Option<Frame>,
    input: InputState,
    shared: Arc<Shared>,
    /// Erreur fatale de la fenêtre, rendue par `with_window`.
    error: Option<anyhow::Error>,
    /// Ce que dit le titre de la fenêtre.
    title: Title,
    /// Touches Ctrl, Maj, Alt enfoncées.
    mods: ModifiersState,
    /// Demandes des autres RiotDroid, fermées avec la fenêtre.
    inbox: Option<Inbox>,
    loading: Loading,
}

/// Texte du presse-papiers de Windows.
#[cfg(windows)]
fn read_clipboard() -> Result<String, String> {
    clipboard_win::get_clipboard_string()
        .map_err(|_| "Le presse-papiers ne contient pas de texte.".to_string())
}

#[cfg(not(windows))]
fn read_clipboard() -> Result<String, String> {
    Err("Le collage ne marche que sous Windows.".to_string())
}

impl WindowApp {
    fn create(&mut self, event_loop: &ActiveEventLoop) -> anyhow::Result<()> {
        // Avant sa création, la fenêtre n'a pas d'écran : l'écran principal sert
        // d'estimation, corrigée ensuite si elle s'ouvre sur un autre écran.
        let (w, h) = size_for(event_loop.primary_monitor());
        let attrs = Window::default_attributes()
            .with_title(self.title.text())
            .with_inner_size(LogicalSize::new(w, h))
            .with_resizable(true);
        let window = Rc::new(
            event_loop
                .create_window(with_logo(attrs))
                .context("impossible de créer la fenêtre")?,
        );
        if let Some(current) = window.current_monitor() {
            let (cw, ch) = size_for(Some(current.clone()));
            if (cw, ch) != (w, h) {
                let _ = window.request_inner_size(LogicalSize::new(cw, ch));
            }
            if let Ok(at) = window.outer_position() {
                let (size, place, room) = (window.outer_size(), current.position(), current.size());
                let (x, y) = placed(
                    (at.x, at.y),
                    (size.width, size.height),
                    ((place.x, place.y), (room.width, room.height)),
                );
                if (x, y) != (at.x, at.y) {
                    window.set_outer_position(PhysicalPosition::new(x, y));
                }
            }
        }
        let context = softbuffer::Context::new(Rc::clone(&window))
            .map_err(|e| anyhow!("impossible d'initialiser le dessin de la fenêtre : {e}"))?;
        let surface = softbuffer::Surface::new(&context, Rc::clone(&window))
            .map_err(|e| anyhow!("impossible de créer la surface de dessin : {e}"))?;
        self.window = Some(window);
        self.surface = Some(surface);
        self.update_layout();
        Ok(())
    }

    /// Crée la fenêtre si elle ne l'est pas encore.
    fn open(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            if let Err(e) = self.create(event_loop) {
                self.fail(e);
            }
        }
    }

    /// Ferme la fenêtre ; la boucle tourne encore jusqu'à la fin du travail.
    fn close(&mut self) {
        // Avant de disparaître : un compte lancé maintenant doit attendre.
        if let Some(inbox) = &self.inbox {
            inbox.close();
        }
        // Windows ne la détruit qu'à la fin du programme : cachée tout de suite, elle ne
        // reste pas figée à l'écran pendant l'arrêt de l'émulateur.
        if let Some(w) = &self.window {
            w.set_visible(false);
        }
        // Doigt encore posé : on le relâche pour qu'Android ne le garde pas.
        let release = self.input.release_if_touching();
        self.send(release);
        self.shared.close();
    }

    fn fail(&mut self, e: anyhow::Error) {
        self.error.get_or_insert(e);
        self.close();
    }

    fn accepts_input(&self) -> bool {
        accepts_input(&self.title, self.loading.active)
    }

    fn request_redraw(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// Fenêtre réduite : rien n'est dessiné.
    fn minimized(&self) -> bool {
        self.window.as_ref().is_none_or(|w| {
            let size = w.inner_size();
            size.width == 0 || size.height == 0 || w.is_minimized() == Some(true)
        })
    }

    fn send(&self, action: Option<Action>) {
        self.shared.send(action);
    }

    /// Colle le presse-papiers, ou affiche dans le titre pourquoi c'est impossible.
    fn paste(&mut self) {
        match read_clipboard().and_then(|t| paste_text(&t)) {
            Ok(text) => {
                self.clear_notice();
                self.send(Some(Action::Paste(text)));
            }
            Err(reason) => {
                self.title.notice = Some(reason);
                self.refresh_title();
            }
        }
    }

    /// Remet le titre habituel après un collage refusé.
    fn clear_notice(&mut self) {
        if self.title.notice.take().is_some() {
            self.refresh_title();
        }
    }

    fn refresh_title(&self) {
        if let Some(w) = &self.window {
            w.set_title(&self.title.text());
        }
    }

    fn switch_event(&mut self, event: &SwitchEvent) {
        self.title.apply(event);
        self.refresh_title();
        self.loading.switch(event, Instant::now());
        self.request_redraw();
        if matches!(event, SwitchEvent::Started(_)) {
            let release = self.input.release_if_touching();
            self.send(release);
        }
        if matches!(event, SwitchEvent::Started(_) | SwitchEvent::Focus) {
            if let Some(w) = &self.window {
                w.set_minimized(false);
                w.focus_window();
            }
        }
    }

    /// Recalcule le viewport (taille physique de la fenêtre) et la taille de l'appareil.
    fn update_layout(&mut self) {
        let (Some(window), Some(frame)) = (&self.window, &self.frame) else {
            return;
        };
        let size = window.inner_size();
        let vp = fit(size.width, size.height, frame.width, frame.height);
        self.input.set_layout(vp, frame.width, frame.height);
    }

    fn take_latest_frame(&mut self) {
        self.shared.wake_pending.store(false, Ordering::Release);
        let Some(frame) = lock(&self.shared.latest).take() else {
            return;
        };
        let resized = self
            .frame
            .as_ref()
            .is_none_or(|old| (old.width, old.height) != (frame.width, frame.height));
        self.frame = Some(frame);
        if resized {
            self.update_layout();
        }
        let hidden = self.loading.active;
        self.loading.image(Instant::now());
        // Sous l'écran de chargement, une image d'Android ne change rien.
        if !(hidden && self.loading.active) {
            self.request_redraw();
        }
    }

    fn redraw(&mut self) -> anyhow::Result<()> {
        let (Some(window), Some(surface)) = (&self.window, &mut self.surface) else {
            return Ok(());
        };
        let size = window.inner_size();
        // Fenêtre réduite (0×0) : rien à dessiner.
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Ok(());
        };
        surface
            .resize(w, h)
            .map_err(|e| anyhow!("redimensionnement de la surface impossible : {e}"))?;
        let mut buffer = surface
            .buffer_mut()
            .map_err(|e| anyhow!("accès à la surface de dessin impossible : {e}"))?;
        let now = Instant::now();
        let frame = self.frame.as_ref().filter(|f| drawable(f));
        let alpha = self.loading.fade_alpha(now);
        let view = shown(self.loading.active, alpha.is_some(), frame.is_some());
        match frame {
            Some(frame) if view != View::Loader => {
                let vp = fit(size.width, size.height, frame.width, frame.height);
                // Seules les bandes noires sont remplies : `scale_nearest` couvre tout `vp`.
                fill_outside(&mut buffer, size.width, size.height, vp, 0);
                scale_nearest(frame, vp, &mut buffer, size.width, size.height);
            }
            _ if view == View::Black => buffer.fill(0),
            _ => {}
        }
        if matches!(view, View::Loader | View::Fade) {
            let loading = &mut self.loading;
            let animated = loading.animated;
            let scale = window.scale_factor() as f32;
            let mut draw = |dst: &mut [u32]| {
                loading
                    .screen
                    .draw(dst, size.width, size.height, scale, now, animated);
            };
            match alpha {
                Some(alpha) if view == View::Fade => {
                    let mut under = std::mem::take(&mut loading.under);
                    under.resize(buffer.len(), 0);
                    draw(&mut under);
                    fade(&under, &mut buffer, alpha);
                    loading.under = under;
                }
                _ => draw(&mut buffer),
            }
            loading.pace.record(now.elapsed());
        }
        buffer
            .present()
            .map_err(|e| anyhow!("affichage de l'image impossible : {e}"))?;
        Ok(())
    }
}

impl ApplicationHandler<UserEvent> for WindowApp {
    // La fenêtre est créée à la première étape, pas au démarrage de la boucle.
    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {}

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        if event == UserEvent::Done {
            event_loop.exit();
            return;
        }
        // Fermée : rien ne doit la faire réapparaître.
        if self.shared.closed() {
            return;
        }
        match event {
            UserEvent::Show(step) => {
                self.loading.screen.set_step(step, Instant::now());
                self.open(event_loop);
                self.request_redraw();
            }
            UserEvent::Open(account) => {
                self.title.account = account;
                self.open(event_loop);
                self.refresh_title();
            }
            UserEvent::Close => self.close(),
            UserEvent::Done => {}
            UserEvent::FrameReady => self.take_latest_frame(),
            UserEvent::Connected => {
                self.title.lost = false;
                self.refresh_title();
            }
            UserEvent::Lost => {
                self.title.lost = true;
                self.refresh_title();
            }
            UserEvent::Switch(event) => self.switch_event(&event),
        }
    }

    /// Programme l'image suivante tant que quelque chose bouge.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let mut wake = None;
        if !self.shared.closed() && !self.minimized() {
            let redraw;
            (redraw, wake) = self.loading.tick(Instant::now());
            if redraw {
                self.request_redraw();
            }
        }
        event_loop.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn window_event(&mut self, _event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if self.shared.closed() {
            return;
        }
        match event {
            WindowEvent::CloseRequested => self.close(),
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.redraw() {
                    self.fail(e);
                }
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.update_layout();
                self.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                // La position reste suivie pendant un changement de compte.
                let a = self.input.on_cursor(position.x, position.y);
                if self.accepts_input() {
                    self.send(a);
                }
            }
            WindowEvent::CursorLeft { .. } => {
                let a = self.input.on_cursor_left();
                if self.accepts_input() {
                    self.send(a);
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } if self.accepts_input() => {
                self.clear_notice();
                let a = self.input.on_mouse_button(state == ElementState::Pressed);
                self.send(a);
            }
            WindowEvent::MouseWheel { delta, .. } if self.accepts_input() => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / PIXELS_PER_LINE,
                };
                for a in self.input.on_wheel(lines) {
                    self.send(Some(a));
                }
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed && self.accepts_input() => {
                if is_paste(&event.logical_key, self.mods) {
                    // Touche gardée enfoncée : un seul collage.
                    if !event.repeat {
                        self.paste();
                    }
                    return;
                }
                let named = match &event.logical_key {
                    Key::Named(n) => self.input.on_named_key(*n),
                    _ => None,
                };
                // Une touche nommée sans action (Espace...) se rabat sur son texte.
                let a = named.or_else(|| event.text.as_deref().and_then(|t| self.input.on_text(t)));
                self.send(a);
            }
            _ => {}
        }
    }
}

/// Ferme la fenêtre dès qu'un `riotdroid fermer` valide arrive : comme la croix, donc Android s'arrête proprement.
fn follow_close(inbox: Inbox, proxy: EventLoopProxy<UserEvent>, stop: Arc<AtomicBool>) {
    let _ = std::thread::Builder::new()
        .name("riotdroid-fermer".to_string())
        .spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                if inbox.close_asked() {
                    let _ = proxy.send_event(UserEvent::Close);
                    return;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        });
}

/// Relit `config.toml` toutes les 500 ms pendant la session : l'image retournée et la zone filmée
/// changent aussitôt. S'arrête quand `stop` est levé.
fn follow_config(cfg: &Config, flip: Arc<AtomicBool>, stop: Arc<AtomicBool>) {
    let mut watcher = crate::live::Watcher::new(default_config_path(), cfg.clone());
    let _ = std::thread::Builder::new()
        .name("riotdroid-live".to_string())
        .spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(500));
                if let Some(next) = watcher.poll() {
                    flip.store(next.flip_frames, Ordering::Relaxed);
                    crate::camera::set_zone(next.camera_zone);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_is_ignored_while_switching() {
        let mut title = Title::default();
        assert!(accepts_input(&title, false));
        title.switching = Some("Test2".to_string());
        assert!(!accepts_input(&title, false));
        title.switching = None;
        title.error = Some("Échec.".to_string());
        assert!(accepts_input(&title, false));
    }

    #[test]
    fn input_is_ignored_while_loading() {
        assert!(!accepts_input(&Title::default(), true));
    }

    #[test]
    fn loading_hides_android_then_fades_to_it() {
        for fading in [false, true] {
            for frame in [false, true] {
                assert_eq!(shown(true, fading, frame), View::Loader);
            }
        }
        assert_eq!(shown(false, true, true), View::Fade);
        assert_eq!(shown(false, false, true), View::Android);
        assert_eq!(shown(false, true, false), View::Black);
        assert_eq!(shown(false, false, false), View::Black);
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// Un chargement commencé à `start`, avec ce contenu de `reglages.toml`.
    fn loading(dir: &tempfile::TempDir, animations: bool, start: Instant) -> Loading {
        let path = dir.path().join("reglages.toml");
        write_settings(&path, animations);
        Loading::new(Some(path), start)
    }

    fn write_settings(path: &std::path::Path, animations: bool) {
        std::fs::write(path, format!("animations = {animations}")).unwrap();
    }

    #[test]
    fn first_image_ends_loading_with_a_fade() {
        let dir = tempfile::tempdir().unwrap();
        let start = Instant::now();
        let mut l = loading(&dir, true, start);
        l.tick(start);
        assert!(l.active);
        assert_eq!(l.fade_alpha(start), None);
        l.image(start);
        assert!(!l.active);
        assert_eq!(l.fade_alpha(start), Some(0));
        assert_eq!(l.fade_alpha(start + ms(125)), Some(127));
        assert_eq!(l.fade_alpha(start + ms(250)), None);
        // Une dernière image sans fondu, puis plus rien n'est programmé.
        assert_eq!(l.tick(start + ms(250)), (true, None));
        assert_eq!(l.tick(start + ms(251)), (false, None));
        // Les images suivantes ne relancent pas le fondu.
        l.image(start + ms(300));
        assert_eq!(l.fade_alpha(start + ms(300)), None);
    }

    #[test]
    fn switching_account_shows_loading_until_it_ends() {
        let ends = [
            SwitchEvent::Opened("B".to_string()),
            SwitchEvent::Failed("raté".to_string()),
        ];
        for end in ends {
            let dir = tempfile::tempdir().unwrap();
            let start = Instant::now();
            let mut l = loading(&dir, true, start);
            l.image(start);
            l.switch(&SwitchEvent::Focus, start);
            assert!(!l.active);
            l.switch(&SwitchEvent::Started("B".to_string()), start);
            assert!(l.active);
            // Les images d'Android continuent d'arriver pendant le changement.
            l.image(start);
            assert!(l.active);
            l.switch(&end, start);
            assert!(!l.active, "{end:?}");
            assert!(l.fade_alpha(start).is_some());
        }
    }

    #[test]
    fn animated_loading_is_redrawn_at_its_pace() {
        let dir = tempfile::tempdir().unwrap();
        let start = Instant::now();
        let mut l = loading(&dir, true, start);
        assert_eq!(l.tick(start), (true, Some(start + ms(16))));
        assert_eq!(l.tick(start + ms(5)), (false, Some(start + ms(16))));
        // Un réveil un peu tardif ne décale pas les images suivantes.
        assert_eq!(l.tick(start + ms(18)), (true, Some(start + ms(32))));
        // Après une longue pause, pas de rafale pour rattraper.
        assert_eq!(l.tick(start + ms(400)), (true, Some(start + ms(416))));
    }

    #[test]
    fn animations_can_be_changed_while_loading() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reglages.toml");
        let start = Instant::now();
        let mut l = loading(&dir, false, start);
        // Immobile : seulement les réglages à relire.
        assert_eq!(l.tick(start), (false, Some(start + ms(500))));
        write_settings(&path, true);
        assert_eq!(l.tick(start + ms(499)), (false, Some(start + ms(500))));
        assert!(l.tick(start + ms(500)).0);
        assert_eq!(l.tick(start + ms(516)), (true, Some(start + ms(532))));
        write_settings(&path, false);
        assert_eq!(l.tick(start + ms(1000)), (true, Some(start + ms(1500))));
        l.image(start + ms(1001));
        assert_eq!(l.fade_alpha(start + ms(1001)), None, "pas de fondu");
        assert_eq!(l.tick(start + ms(1001)), (false, None));
    }

    #[test]
    fn only_a_finger_release_reaches_android_while_switching() {
        let touch = |pressed| Action::Touch {
            x: 1,
            y: 2,
            pressed,
        };
        let text = Action::Text("a".to_string());
        let paste = Action::Paste("secret".to_string());
        for a in [&touch(true), &touch(false), &text, &paste] {
            assert!(forwards(a, false, false), "{a:?}");
        }
        for a in [&touch(true), &text, &paste] {
            assert!(!forwards(a, true, true), "{a:?}");
        }
        assert!(forwards(&touch(false), true, true));
        assert!(!forwards(&touch(false), true, false));
    }

    /// Windows place les fenêtres en cascade, sans regarder si elles dépassent.
    #[test]
    fn window_stays_whole_on_its_monitor() {
        let monitor = ((0, 0), (2560, 1440));
        // Cas vu sur un vrai PC : le bas du téléphone était coupé.
        assert_eq!(placed((267, 260), (553, 1256), monitor), (267, 92));
        // Déjà entière : elle ne bouge pas.
        assert_eq!(placed((100, 20), (553, 1256), monitor), (100, 20));
        assert_eq!(placed((2400, 20), (553, 1256), monitor), (2007, 20));
        // Un écran placé à gauche et plus haut que le principal.
        let left = ((-1920, -200), (1920, 1080));
        assert_eq!(placed((-1700, 0), (420, 940), left), (-1700, -130));
        // Plus grande que l'écran : la barre de titre reste visible.
        assert_eq!(placed((50, 50), (900, 2000), left), (-900, -200));
    }

    #[test]
    fn initial_size_is_85_percent_of_monitor_height_in_9_by_20() {
        let (w, h) = initial_size(Some(1080.0));
        assert!((h - 918.0).abs() < 1e-9, "{h}");
        assert!((w - 918.0 * 9.0 / 20.0).abs() < 1e-9, "{w}");
        let (w, h) = initial_size(Some(1440.0));
        assert!(
            (h - 1224.0).abs() < 1e-9 && (w - 550.8).abs() < 1e-9,
            "{w}x{h}"
        );
    }

    #[test]
    fn initial_size_without_monitor_falls_back() {
        assert_eq!(initial_size(None), (540.0, 1200.0));
    }

    const R: u32 = 0x00FF_0000;
    const G: u32 = 0x0000_FF00;
    const B: u32 = 0x0000_00FF;
    const W: u32 = 0x00FF_FFFF;
    const MARK: u32 = 0xDEAD_BEEF;

    fn frame_2x2() -> Frame {
        Frame {
            width: 2,
            height: 2,
            rgba: vec![
                255, 0, 0, 255, 0, 255, 0, 255, // rouge, vert
                0, 0, 255, 255, 255, 255, 255, 255, // bleu, blanc
            ],
        }
    }

    #[test]
    fn two_by_two_frame_fills_four_by_four_viewport_with_blocks() {
        let mut dst = vec![MARK; 16];
        let vp = Viewport {
            x: 0,
            y: 0,
            w: 4,
            h: 4,
        };
        scale_nearest(&frame_2x2(), vp, &mut dst, 4, 4);
        #[rustfmt::skip]
        let expected = vec![
            R, R, G, G,
            R, R, G, G,
            B, B, W, W,
            B, B, W, W,
        ];
        assert_eq!(dst, expected);
    }

    #[test]
    fn pixels_outside_viewport_stay_untouched() {
        let mut dst = vec![MARK; 36];
        let vp = Viewport {
            x: 1,
            y: 1,
            w: 4,
            h: 4,
        };
        scale_nearest(&frame_2x2(), vp, &mut dst, 6, 6);
        for y in 0..6 {
            for x in 0..6 {
                let px = dst[y * 6 + x];
                if (1..5).contains(&x) && (1..5).contains(&y) {
                    assert_ne!(px, MARK, "({x},{y}) devrait être dessiné");
                } else {
                    assert_eq!(px, MARK, "({x},{y}) devrait rester intact");
                }
            }
        }
        assert_eq!(dst[6 + 1], R);
        assert_eq!(dst[4 * 6 + 4], W);
    }

    #[test]
    fn viewport_larger_than_destination_is_clipped() {
        let mut dst = vec![MARK; 9];
        let vp = Viewport {
            x: 1,
            y: 1,
            w: 4,
            h: 4,
        };
        scale_nearest(&frame_2x2(), vp, &mut dst, 3, 3);
        assert_eq!(dst, vec![MARK, MARK, MARK, MARK, R, R, MARK, R, R]);
    }

    #[test]
    fn fill_outside_paints_only_black_bars() {
        let mut dst = vec![MARK; 20];
        let vp = Viewport {
            x: 1,
            y: 1,
            w: 3,
            h: 2,
        };
        fill_outside(&mut dst, 5, 4, vp, 0);
        #[rustfmt::skip]
        let expected = vec![
            0, 0,    0,    0,    0,
            0, MARK, MARK, MARK, 0,
            0, MARK, MARK, MARK, 0,
            0, 0,    0,    0,    0,
        ];
        assert_eq!(dst, expected);
    }

    #[test]
    fn fill_outside_with_zero_viewport_fills_everything() {
        let mut dst = vec![MARK; 6];
        fill_outside(&mut dst, 3, 2, Viewport::default(), 0);
        assert_eq!(dst, vec![0; 6]);
        // Destination vide ou trop courte : pas de panique, rien d'écrit.
        fill_outside(&mut [], 0, 0, Viewport::default(), 0);
        let mut short = vec![MARK; 4];
        let vp = Viewport {
            x: 0,
            y: 0,
            w: 3,
            h: 2,
        };
        fill_outside(&mut short, 3, 2, vp, 0);
        assert_eq!(short, vec![MARK; 4]);
    }

    #[test]
    fn zero_viewport_or_zero_frame_does_not_panic() {
        let mut dst = vec![MARK; 16];
        scale_nearest(&frame_2x2(), Viewport::default(), &mut dst, 4, 4);
        let empty = Frame {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        };
        let vp = Viewport {
            x: 0,
            y: 0,
            w: 4,
            h: 4,
        };
        scale_nearest(&empty, vp, &mut dst, 4, 4);
        // Image tronquée (rgba trop court) : ignorée, pas de panique.
        let short = Frame {
            width: 2,
            height: 2,
            rgba: vec![0; 4],
        };
        scale_nearest(&short, vp, &mut dst, 4, 4);
        // Destination vide.
        scale_nearest(&frame_2x2(), vp, &mut [], 0, 0);
        assert!(dst.iter().all(|&p| p == MARK));
    }
}
