//! Géométrie de la fenêtre (bandes noires) et traduction des entrées souris et clavier.
//!
//! Toutes les coordonnées de fenêtre sont **physiques** (pixels réels, comme winit).

use winit::keyboard::{Key, ModifiersState, NamedKey};

/// Rectangle de la fenêtre occupé par l'image de l'appareil.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Viewport {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Action à envoyer à l'émulateur.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Touch {
        x: i32,
        y: i32,
        pressed: bool,
    },
    Text(String),
    /// Texte collé, envoyé caractère par caractère.
    Paste(String),
    Key(&'static str),
}

/// Longueur maximale d'un texte collé, en caractères.
pub const MAX_PASTE: usize = 2000;

/// Vrai pour Ctrl+V, Maj+Inser et la touche « Coller ». AltGr (Ctrl + Alt sous Windows) n'en est pas un.
pub fn is_paste(key: &Key, mods: ModifiersState) -> bool {
    match key {
        Key::Character(c) => mods == ModifiersState::CONTROL && c.eq_ignore_ascii_case("v"),
        Key::Named(NamedKey::Insert) => mods == ModifiersState::SHIFT,
        Key::Named(NamedKey::Paste) => true,
        _ => false,
    }
}

/// Texte du presse-papiers prêt à être tapé dans Android, ou la raison du refus.
///
/// Le presse-papiers de l'émulateur n'atteint que l'utilisateur Android 0, jamais un compte : le
/// texte est donc tapé au clavier. L'émulateur perd en silence ce qui n'est pas de l'ASCII
/// imprimable : mieux vaut refuser que coller un mot de passe amputé.
pub fn paste_text(clipboard: &str) -> Result<String, String> {
    let text = clipboard
        .trim_end_matches(['\r', '\n'])
        .replace("\r\n", " ")
        .replace(['\r', '\n', '\t'], " ");
    if text.is_empty() {
        return Err("Presse-papiers vide.".to_string());
    }
    if text.chars().count() > MAX_PASTE {
        return Err(format!(
            "Collage impossible : texte trop long ({MAX_PASTE} caractères au plus)."
        ));
    }
    match text.chars().find(|c| !(' '..='~').contains(c)) {
        Some(c) => Err(format!(
            "Collage impossible : « {} » ne peut pas être envoyé à Android.",
            c.escape_debug()
        )),
        None => Ok(text),
    }
}

/// Plus grand rectangle centré aux proportions de l'image (bandes noires autour).
pub fn fit(window_w: u32, window_h: u32, frame_w: u32, frame_h: u32) -> Viewport {
    if window_w == 0 || window_h == 0 || frame_w == 0 || frame_h == 0 {
        return Viewport::default();
    }
    let (ww, wh, fw, fh) = (
        u64::from(window_w),
        u64::from(window_h),
        u64::from(frame_w),
        u64::from(frame_h),
    );
    let (w, h) = if ww * fh <= wh * fw {
        (ww, ww * fh / fw)
    } else {
        (wh * fw / fh, wh)
    };
    Viewport {
        x: ((ww - w) / 2) as u32,
        y: ((wh - h) / 2) as u32,
        w: w as u32,
        h: h as u32,
    }
}

/// Coordonnées physiques de la fenêtre vers pixels de l'appareil ; `None` hors du viewport.
pub fn to_device(
    vp: &Viewport,
    px: f64,
    py: f64,
    device_w: u32,
    device_h: u32,
) -> Option<(i32, i32)> {
    if vp.w == 0 || vp.h == 0 || device_w == 0 || device_h == 0 {
        return None;
    }
    let (rx, ry) = (px - f64::from(vp.x), py - f64::from(vp.y));
    if !(rx >= 0.0 && ry >= 0.0 && rx < f64::from(vp.w) && ry < f64::from(vp.h)) {
        return None;
    }
    let dx = (rx / f64::from(vp.w) * f64::from(device_w)).round();
    let dy = (ry / f64::from(vp.h) * f64::from(device_h)).round();
    Some((
        dx.clamp(0.0, f64::from(device_w - 1)) as i32,
        dy.clamp(0.0, f64::from(device_h - 1)) as i32,
    ))
}

/// Pixels Android parcourus par une ligne de molette.
const WHEEL_LINE_PX: f32 = 120.0;

#[derive(Debug, Default)]
pub struct InputState {
    vp: Viewport,
    device_w: u32,
    device_h: u32,
    cursor: Option<(f64, f64)>,
    touching: bool,
    last_point: (i32, i32),
}

impl InputState {
    pub fn set_layout(&mut self, vp: Viewport, device_w: u32, device_h: u32) {
        self.vp = vp;
        self.device_w = device_w;
        self.device_h = device_h;
    }

    fn device_point(&self, px: f64, py: f64) -> Option<(i32, i32)> {
        to_device(&self.vp, px, py, self.device_w, self.device_h)
    }

    pub fn on_mouse_button(&mut self, pressed: bool) -> Option<Action> {
        if pressed {
            let (px, py) = self.cursor?;
            let (x, y) = self.device_point(px, py)?;
            self.touching = true;
            self.last_point = (x, y);
            Some(Action::Touch {
                x,
                y,
                pressed: true,
            })
        } else if self.touching {
            self.touching = false;
            let (x, y) = self.last_point;
            Some(Action::Touch {
                x,
                y,
                pressed: false,
            })
        } else {
            None
        }
    }

    pub fn on_cursor(&mut self, px: f64, py: f64) -> Option<Action> {
        self.cursor = Some((px, py));
        if !self.touching {
            return None;
        }
        let (x, y) = self.device_point(px, py)?;
        self.last_point = (x, y);
        Some(Action::Touch {
            x,
            y,
            pressed: true,
        })
    }

    /// Le curseur a quitté la fenêtre : oublie sa position et relâche un toucher en cours.
    pub fn on_cursor_left(&mut self) -> Option<Action> {
        self.cursor = None;
        self.on_mouse_button(false)
    }

    /// Relâche le doigt s'il est posé (fermeture de la fenêtre), au dernier point envoyé.
    pub fn release_if_touching(&mut self) -> Option<Action> {
        self.on_mouse_button(false)
    }

    /// `lines > 0` (molette vers le haut) : le doigt descend. Glissement en 4 étapes.
    pub fn on_wheel(&mut self, lines: f32) -> Vec<Action> {
        if self.touching || lines == 0.0 {
            return Vec::new();
        }
        let Some((px, py)) = self.cursor else {
            return Vec::new();
        };
        let Some((x, y)) = self.device_point(px, py) else {
            return Vec::new();
        };
        let delta = (WHEEL_LINE_PX * lines).round() as i64;
        let max_y = i64::from(self.device_h) - 1;
        let start = i64::from(y);
        let end = start.saturating_add(delta).clamp(0, max_y);
        if end == start {
            // un glissement nul serait lu comme un simple toucher
            return Vec::new();
        }
        let step = |k: i64| (start as f64 + ((end - start) * k) as f64 / 3.0).round() as i32;
        vec![
            Action::Touch {
                x,
                y,
                pressed: true,
            },
            Action::Touch {
                x,
                y: step(1),
                pressed: true,
            },
            Action::Touch {
                x,
                y: step(2),
                pressed: true,
            },
            Action::Touch {
                x,
                y: end as i32,
                pressed: false,
            },
        ]
    }

    pub fn on_text(&mut self, s: &str) -> Option<Action> {
        if s.is_empty() || s.chars().any(char::is_control) {
            return None;
        }
        Some(Action::Text(s.to_string()))
    }

    pub fn on_named_key(&mut self, key: NamedKey) -> Option<Action> {
        match key {
            NamedKey::Backspace => Some(Action::Key("Backspace")),
            NamedKey::Enter => Some(Action::Key("Enter")),
            NamedKey::Escape => Some(Action::Key("GoBack")),
            _ => None,
        }
    }
}
