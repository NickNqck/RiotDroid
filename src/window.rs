//! Fenêtre RiotDroid : affiche l'écran Android et renvoie souris et clavier à l'émulateur.
//!
//! winit tourne sur le thread principal ; un thread à part détient le runtime tokio et la
//! connexion gRPC. Seule la dernière image compte : elle remplace la précédente dans un
//! `Arc<Mutex<Option<Frame>>>` et un événement sans données réveille la boucle de la fenêtre.

use crate::config::Config;
use crate::grpc::{flip_rows, Emu, Frame};
use crate::input::{fit, Action, InputState, Viewport};
use anyhow::{anyhow, bail, Context as _};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use tokio_stream::StreamExt;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::Key;
use winit::window::{Window, WindowId};

const TITLE: &str = "RiotDroid — Riot Mobile";
const TITLE_LOST: &str = "RiotDroid — connexion perdue, reconnexion…";
const RECONNECT_DELAY: Duration = Duration::from_secs(2);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
/// Pixels d'un défilement fin (pavé tactile) comptés comme une ligne de molette.
const PIXELS_PER_LINE: f32 = 40.0;

/// Événements envoyés du thread gRPC à la boucle de la fenêtre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserEvent {
    /// Une nouvelle image attend dans `Shared::latest`.
    FrameReady,
    /// Nouveau titre de la fenêtre.
    Status(String),
}

/// Données partagées entre le thread gRPC et la fenêtre.
#[derive(Default)]
struct Shared {
    latest: Mutex<Option<Frame>>,
    /// Vrai tant qu'un `FrameReady` est envoyé mais pas encore traité (évite d'empiler).
    wake_pending: AtomicBool,
}

fn lock(m: &Mutex<Option<Frame>>) -> MutexGuard<'_, Option<Frame>> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Copie `frame` mise à l'échelle au plus proche dans le rectangle `vp` de `dst`
/// (`dst_w` × `dst_h` pixels `0x00RRGGBB`). Les pixels hors de `vp` restent intacts.
pub fn scale_nearest(frame: &Frame, vp: Viewport, dst: &mut [u32], dst_w: u32, dst_h: u32) {
    let (fw, fh) = (frame.width as usize, frame.height as usize);
    if fw == 0 || fh == 0 || vp.w == 0 || vp.h == 0 || frame.rgba.len() < fw * fh * 4 {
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

/// Ouvre la fenêtre et bloque jusqu'à sa fermeture.
pub fn run_window(cfg: &Config) -> anyhow::Result<()> {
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

    let mut app = WindowApp {
        window: None,
        surface: None,
        frame: None,
        input: InputState::default(),
        shared,
        actions: action_tx,
        error: None,
    };
    let run_result = event_loop.run_app(&mut app);
    let window_error = app.error.take();
    // Ferme le canal des actions et la surface avant d'attendre le thread gRPC.
    drop(app);
    let _ = stop_tx.send(true);
    let deadline = Instant::now() + SHUTDOWN_TIMEOUT;
    while !grpc_thread.is_finished() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    if grpc_thread.is_finished() {
        let _ = grpc_thread.join();
    }
    // Sinon le thread est abandonné : il s'arrêtera avec le processus.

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
    loop {
        if *stop.borrow() {
            return;
        }
        // Les actions faites pendant la coupure n'ont plus de sens : on les jette.
        while actions.try_recv().is_ok() {}
        let result = tokio::select! {
            r = session(&link, &mut actions) => r,
            _ = stop.changed() => return,
        };
        if result.is_ok() {
            // Fenêtre fermée (canal des actions ou boucle d'événements terminés).
            return;
        }
        if link
            .proxy
            .send_event(UserEvent::Status(TITLE_LOST.to_string()))
            .is_err()
        {
            return;
        }
        tokio::select! {
            _ = tokio::time::sleep(RECONNECT_DELAY) => {}
            _ = stop.changed() => return,
        }
    }
}

/// Une connexion : lit les images et envoie les actions jusqu'à la première erreur.
/// `Ok(())` signifie que la fenêtre est fermée ; toute coupure donne `Err`.
async fn session(link: &Link, actions: &mut mpsc::UnboundedReceiver<Action>) -> anyhow::Result<()> {
    let mut emu = Emu::connect(link.port).await?;
    let mut stream = Box::pin(emu.frames(0).await?);
    if link
        .proxy
        .send_event(UserEvent::Status(TITLE.to_string()))
        .is_err()
    {
        return Ok(());
    }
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
                return Ok(());
            }
        }
        bail!("flux de l'écran terminé par l'émulateur")
    };
    let inputs = async {
        while let Some(action) = actions.recv().await {
            match action {
                Action::Touch { x, y, pressed } => input_emu.touch(x, y, pressed).await?,
                Action::Text(s) => input_emu.text(&s).await?,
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
}

impl WindowApp {
    fn create(&mut self, event_loop: &ActiveEventLoop) -> anyhow::Result<()> {
        let attrs = Window::default_attributes()
            .with_title(TITLE)
            .with_inner_size(LogicalSize::new(540.0, 1200.0))
            .with_resizable(true);
        let window = Rc::new(
            event_loop
                .create_window(attrs)
                .context("impossible de créer la fenêtre")?,
        );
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
        buffer.fill(0);
        if let Some(frame) = &self.frame {
            let vp = fit(size.width, size.height, frame.width, frame.height);
            scale_nearest(frame, vp, &mut buffer, size.width, size.height);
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
            UserEvent::Status(title) => {
                if let Some(w) = &self.window {
                    w.set_title(&title);
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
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
                let a = self.input.on_cursor(position.x, position.y);
                self.send(a);
            }
            WindowEvent::CursorLeft { .. } => {
                let a = self.input.on_cursor_left();
                self.send(a);
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let a = self.input.on_mouse_button(state == ElementState::Pressed);
                self.send(a);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / PIXELS_PER_LINE,
                };
                for a in self.input.on_wheel(lines) {
                    self.send(Some(a));
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed => {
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
