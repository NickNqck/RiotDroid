//! Fenêtre RiotDroid : affiche l'écran Android et renvoie souris et clavier à l'émulateur.
//!
//! winit tourne sur le thread principal ; un thread à part détient le runtime tokio et la
//! connexion gRPC. Seule la dernière image compte : elle remplace la précédente dans un
//! `Arc<Mutex<Option<Frame>>>` et un événement sans données réveille la boucle de la fenêtre.
//! Un troisième thread suit les comptes demandés par les autres RiotDroid.

use crate::accounts::Account;
use crate::config::Config;
use crate::grpc::{flip_rows, Emu, Frame};
use crate::input::{fit, is_paste, paste_text, Action, InputState, Viewport};
use crate::instance::Inbox;
use crate::menu::Selection;
use crate::switch::{run_requests, SwitchEvent};
use crate::title::Title;
use anyhow::{anyhow, bail, Context as _};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use tokio_stream::StreamExt;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState};
use winit::monitor::MonitorHandle;
use winit::window::{Window, WindowId};

const RECONNECT_DELAY: Duration = Duration::from_secs(2);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
/// Délai laissé au thread gRPC pour envoyer les dernières actions avant l'arrêt forcé.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(1);
/// Attente, à la fermeture, de la fin d'un changement de compte.
const SWITCH_WAIT: Duration = Duration::from_secs(90);
/// Pause entre deux caractères collés, pour ne pas saturer le clavier d'Android.
const PASTE_DELAY: Duration = Duration::from_millis(5);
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

/// `initial_size` pour cet écran (hauteur physique convertie en pixels logiques).
fn size_for(monitor: Option<MonitorHandle>) -> (f64, f64) {
    initial_size(monitor.map(|m| f64::from(m.size().height) / m.scale_factor()))
}

/// Pixels d'un défilement fin (pavé tactile) comptés comme une ligne de molette.
const PIXELS_PER_LINE: f32 = 40.0;

/// Événements envoyés du thread gRPC à la boucle de la fenêtre.
#[derive(Debug, Clone, PartialEq)]
pub enum UserEvent {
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

/// Faux pendant un changement de compte : rien ne doit partir vers Android.
pub fn accepts_input(title: &Title) -> bool {
    title.switching.is_none()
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

/// Ouvre la fenêtre et bloque jusqu'à sa fermeture. Les demandes de `inbox`
/// sont suivies avec `open`.
pub fn run_window(cfg: &Config, inbox: Option<Inbox>, open: OpenAccount) -> anyhow::Result<()> {
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .context("impossible de créer la boucle d'événements de la fenêtre")?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .context("impossible de démarrer le runtime tokio")?;
    let shared = Arc::new(Shared::default());
    let (action_tx, action_rx) = mpsc::unbounded_channel::<Action>();
    let (stop_tx, stop_rx) = watch::channel(false);
    let title = Title {
        account: cfg.account_name.clone(),
        ..Title::default()
    };
    let link = Link {
        port: cfg.grpc_port,
        flip: cfg.flip_frames,
        shared: Arc::clone(&shared),
        proxy: event_loop.create_proxy(),
    };
    let grpc_thread = std::thread::Builder::new()
        .name("riotdroid-grpc".to_string())
        .spawn(move || {
            runtime.block_on(supervise(link, action_rx, stop_rx));
            runtime.shutdown_timeout(Duration::from_millis(500));
        })
        .context("impossible de démarrer le thread gRPC")?;
    let accounts_thread = match &inbox {
        Some(inbox) => {
            let inbox = inbox.clone();
            let current = cfg.account_name.clone();
            let shared = Arc::clone(&shared);
            let proxy = event_loop.create_proxy();
            let thread = std::thread::Builder::new()
                .name("riotdroid-comptes".to_string())
                .spawn(move || {
                    let notify = |event: SwitchEvent| {
                        match event {
                            SwitchEvent::Started(_) => {
                                shared.switching.store(true, Ordering::SeqCst)
                            }
                            SwitchEvent::Opened(_) | SwitchEvent::Failed(_) => {
                                shared.switching.store(false, Ordering::SeqCst)
                            }
                            SwitchEvent::Focus => {}
                        }
                        // Fenêtre déjà fermée : plus personne à prévenir.
                        let _ = proxy.send_event(UserEvent::Switch(event));
                    };
                    run_requests(&|| inbox.next(), current, &shared.lost, &*open, &notify);
                })
                .context("impossible de démarrer le thread des comptes")?;
            Some(thread)
        }
        None => None,
    };

    let mut app = WindowApp {
        window: None,
        surface: None,
        frame: None,
        input: InputState::default(),
        shared,
        actions: action_tx,
        error: None,
        title,
        mods: ModifiersState::empty(),
        inbox: inbox.clone(),
    };
    let run_result = event_loop.run_app(&mut app);
    // Sortie sur erreur comprise : plus aucune demande n'est acceptée.
    if let Some(inbox) = &inbox {
        inbox.close();
    }
    let window_error = app.error.take();
    // Doigt encore posé : on le relâche pour qu'Android ne le garde pas.
    let release = app.input.release_if_touching();
    app.send(release);
    // Ferme le canal des actions et la surface : le thread gRPC envoie les actions
    // restantes puis s'arrête de lui-même ; `stop` ne sert qu'en dernier recours.
    drop(app);
    let start = Instant::now();
    wait_until(&grpc_thread, start + SHUTDOWN_GRACE);
    let _ = stop_tx.send(true);
    wait_until(&grpc_thread, start + SHUTDOWN_TIMEOUT);
    if grpc_thread.is_finished() {
        let _ = grpc_thread.join();
    }
    // Sinon le thread est abandonné : il s'arrêtera avec le processus.

    // Un changement de compte en cours se termine avant l'arrêt d'Android.
    if let Some(thread) = accounts_thread {
        wait_until(&thread, Instant::now() + SWITCH_WAIT);
        if thread.is_finished() {
            let _ = thread.join();
        }
    }

    run_result.context("erreur de la boucle d'événements de la fenêtre")?;
    match window_error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Ce dont le thread gRPC a besoin pour parler à la fenêtre.
struct Link {
    port: u16,
    flip: bool,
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
            if link.flip {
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
    actions: mpsc::UnboundedSender<Action>,
    /// Erreur fatale de la fenêtre, rendue par `run_window`.
    error: Option<anyhow::Error>,
    /// Ce que dit le titre de la fenêtre.
    title: Title,
    /// Touches Ctrl, Maj, Alt enfoncées.
    mods: ModifiersState,
    /// Demandes des autres RiotDroid, fermées avec la fenêtre.
    inbox: Option<Inbox>,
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
                .create_window(attrs)
                .context("impossible de créer la fenêtre")?,
        );
        if let Some(current) = window.current_monitor() {
            let (cw, ch) = size_for(Some(current));
            if (cw, ch) != (w, h) {
                let _ = window.request_inner_size(LogicalSize::new(cw, ch));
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

    fn send(&self, action: Option<Action>) {
        if let Some(a) = action {
            // Le thread gRPC peut être en train de se reconnecter : l'action est alors perdue.
            let _ = self.actions.send(a);
        }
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
        if let Some(w) = &self.window {
            w.request_redraw();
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
        match self.frame.as_ref().filter(|f| drawable(f)) {
            Some(frame) => {
                let vp = fit(size.width, size.height, frame.width, frame.height);
                // Seules les bandes noires sont remplies : `scale_nearest` couvre tout `vp`.
                fill_outside(&mut buffer, size.width, size.height, vp, 0);
                scale_nearest(frame, vp, &mut buffer, size.width, size.height);
            }
            None => buffer.fill(0),
        }
        buffer
            .present()
            .map_err(|e| anyhow!("affichage de l'image impossible : {e}"))?;
        Ok(())
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, e: anyhow::Error) {
        self.error = Some(e);
        event_loop.exit();
    }
}

impl ApplicationHandler<UserEvent> for WindowApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            if let Err(e) = self.create(event_loop) {
                self.fail(event_loop, e);
            }
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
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

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                // Avant de disparaître : un compte lancé maintenant doit attendre.
                if let Some(inbox) = &self.inbox {
                    inbox.close();
                }
                // Windows ne la détruit qu'à la fin du programme : cachée tout de suite, elle ne
                // reste pas figée à l'écran pendant l'arrêt de l'émulateur.
                if let Some(w) = &self.window {
                    w.set_visible(false);
                }
                event_loop.exit();
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.redraw() {
                    self.fail(event_loop, e);
                }
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.update_layout();
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                // La position reste suivie pendant un changement de compte.
                let a = self.input.on_cursor(position.x, position.y);
                if accepts_input(&self.title) {
                    self.send(a);
                }
            }
            WindowEvent::CursorLeft { .. } => {
                let a = self.input.on_cursor_left();
                if accepts_input(&self.title) {
                    self.send(a);
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } if accepts_input(&self.title) => {
                self.clear_notice();
                let a = self.input.on_mouse_button(state == ElementState::Pressed);
                self.send(a);
            }
            WindowEvent::MouseWheel { delta, .. } if accepts_input(&self.title) => {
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
            } if event.state == ElementState::Pressed && accepts_input(&self.title) => {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_is_ignored_while_switching() {
        let mut title = Title::default();
        assert!(accepts_input(&title));
        title.switching = Some("Test2".to_string());
        assert!(!accepts_input(&title));
        title.switching = None;
        title.error = Some("Échec.".to_string());
        assert!(accepts_input(&title));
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
