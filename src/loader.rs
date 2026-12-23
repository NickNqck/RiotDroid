//! Écran de chargement : dessin et rythme, sans fenêtre.
//!
//! Un téléphone dans les quatre coins du cadre de scan, qui se resserrent avec
//! la progression. Le texte est calculé une fois par étape ; chaque image ne
//! dessine chaque forme que dans son seul rectangle. Tout dépend de l'heure,
//! jamais du nombre d'images.

use std::time::{Duration, Instant};

use ab_glyph::{point, Font, FontRef, Glyph, PxScale, ScaleFont};

use crate::theme::{BACKGROUND, GREEN, MEDIUM, RAISED, REGULAR, SECONDARY, TEXT};

/// Taille minimale, en unités de mise en page, à laquelle tout tient.
const LAYOUT_WIDTH: f32 = 320.0;
const LAYOUT_HEIGHT: f32 = 420.0;
/// Demi-taille du téléphone.
const PHONE: (f32, f32) = (42.0, 84.0);
/// Écart entre le téléphone et le cadre, au début puis à la fin.
const FRAME_GAP: (f32, f32) = (56.0, 20.0);

/// Où en est l'ouverture d'un compte.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Le compte demandé, s'il est déjà connu.
    Android(Option<String>),
    Account(String),
    App,
}

impl Step {
    pub fn text(&self) -> &'static str {
        match self {
            Step::Android(_) => "Démarrage d'Android",
            Step::Account(_) => "Ouverture du compte",
            Step::App => "Lancement de Riot Mobile",
        }
    }

    /// Secondes au bout desquelles une étape a fait près des deux tiers de sa
    /// part : l'ordre de grandeur de sa vraie durée.
    fn pace(&self) -> f32 {
        match self {
            Step::Android(_) => 20.0,
            Step::Account(_) => 4.0,
            Step::App => 3.0,
        }
    }

    /// Où en est l'ouverture à la fin de cette étape.
    pub fn progress(&self) -> f32 {
        match self {
            Step::Android(_) => 1.0 / 3.0,
            Step::Account(_) => 2.0 / 3.0,
            Step::App => 1.0,
        }
    }
}

/// L'écran de chargement : l'étape en cours et ce qui est calculé d'avance.
pub struct Loader {
    step: Step,
    /// Nom du compte, gardé à l'affichage pendant le lancement de Riot Mobile.
    account: Option<String>,
    progress_from: f32,
    changed_at: Instant,
    scene: Option<Scene>,
    text: Option<Text>,
}

impl Loader {
    pub fn new(start: Instant) -> Loader {
        Loader {
            step: Step::Android(None),
            account: None,
            progress_from: 0.0,
            changed_at: start,
            scene: None,
            text: None,
        }
    }

    pub fn set_step(&mut self, step: Step, now: Instant) {
        if step == self.step {
            return;
        }
        self.progress_from = self.progress(now);
        self.changed_at = now;
        match &step {
            Step::Android(name) => self.account = name.clone(),
            Step::Account(name) => self.account = Some(name.clone()),
            Step::App => {}
        }
        self.step = step;
        self.text = None;
    }

    /// Nom du compte tel que la dernière image l'affiche, raccourci s'il le faut.
    pub fn shown_name(&self) -> Option<&str> {
        self.text.as_ref()?.name.as_deref()
    }

    /// `dst` : `w` × `h` pixels 0x00RRGGBB ; `scale` : échelle de l'écran.
    pub fn draw(
        &mut self,
        dst: &mut [u32],
        w: u32,
        h: u32,
        scale: f32,
        now: Instant,
        animated: bool,
    ) {
        let (w, h) = (w as usize, h as usize);
        let Some(dst) = dst.get_mut(..w.saturating_mul(h)) else {
            return;
        };
        if dst.is_empty() {
            return;
        }
        if !self
            .scene
            .as_ref()
            .is_some_and(|s| s.key == (w, h, scale.to_bits()))
        {
            self.scene = Some(Scene::new(w, h, scale));
            self.text = None;
        }
        let progress = if animated {
            self.progress(now)
        } else {
            self.step.progress()
        };
        let Some(scene) = &self.scene else {
            return;
        };
        let text = self
            .text
            .get_or_insert_with(|| Text::new(scene, &self.step, self.account.as_deref()));

        let mut canvas = Canvas { dst, w, h };
        canvas.dst.fill(BACKGROUND);
        scene.phone(&mut canvas);
        scene.frame(&mut canvas, progress);
        scene.bar(&mut canvas, progress);
        for line in &text.lines {
            line.blit(&mut canvas);
        }
    }

    /// Avancée à `now`, entre 0 et 1 : elle approche la part de l'étape sans la
    /// dépasser, donc un long démarrage ne paraît jamais figé.
    fn progress(&self, now: Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.changed_at).as_secs_f32();
        let target = self.step.progress();
        target + (self.progress_from - target) * (-elapsed / self.step.pace()).exp()
    }
}

/// Ce qui ne dépend que de la taille de la fenêtre.
struct Scene {
    key: (usize, usize, u32),
    w: f32,
    /// Pixels par unité de mise en page.
    unit: f32,
    /// Centre du téléphone et du cadre.
    cx: f32,
    cy: f32,
}

impl Scene {
    fn new(w: usize, h: usize, scale: f32) -> Scene {
        let (width, height) = (w as f32, h as f32);
        let unit = scale
            .min(width / LAYOUT_WIDTH)
            .min(height / LAYOUT_HEIGHT)
            .max(0.0);
        Scene {
            key: (w, h, scale.to_bits()),
            w: width,
            unit,
            cx: width / 2.0,
            cy: height / 2.0 - 57.0 * unit,
        }
    }

    /// Un téléphone au trait, avec son écouteur.
    fn phone(&self, canvas: &mut Canvas) {
        let u = self.unit;
        let (cx, cy) = (self.cx, self.cy);
        let (half_w, half_h, corner, stroke) = (PHONE.0 * u, PHONE.1 * u, 14.0 * u, 1.25 * u);
        canvas.shape(
            (
                cx - half_w - stroke - 1.0,
                cy - half_h - stroke - 1.0,
                cx + half_w + stroke + 1.0,
                cy + half_h + stroke + 1.0,
            ),
            SECONDARY,
            |x, y| {
                let distance = rounded_box(x - cx, y - cy, half_w, half_h, corner);
                coverage(distance.abs() - stroke)
            },
        );
        canvas.capsule(
            cx,
            cy - half_h + 10.0 * u,
            9.0 * u,
            1.25 * u,
            SECONDARY,
            1.0,
        );
    }

    /// Les quatre coins du cadre de scan, qui se resserrent sur le téléphone.
    fn frame(&self, canvas: &mut Canvas, progress: f32) {
        let u = self.unit;
        let (cx, cy) = (self.cx, self.cy);
        let gap = FRAME_GAP.0 + (FRAME_GAP.1 - FRAME_GAP.0) * progress.clamp(0.0, 1.0);
        let (half_w, half_h) = ((PHONE.0 + gap) * u, (PHONE.1 + gap) * u);
        let (corner, stroke, arm) = (10.0 * u, 1.5 * u, 32.0 * u);
        for (side_x, side_y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            // Du bord extérieur du coin au bout de ses deux bras.
            let (out_x, out_y) = (half_w + stroke + 1.0, half_h + stroke + 1.0);
            let (in_x, in_y) = (half_w - arm, half_h - arm);
            let x = (cx + side_x * out_x, cx + side_x * in_x);
            let y = (cy + side_y * out_y, cy + side_y * in_y);
            canvas.shape(
                (x.0.min(x.1), y.0.min(y.1), x.0.max(x.1), y.0.max(y.1)),
                GREEN,
                |px, py| {
                    let (dx, dy) = ((px - cx).abs(), (py - cy).abs());
                    let line = rounded_box(dx, dy, half_w, half_h, corner).abs() - stroke;
                    // Le bout de chaque bras est net, au pixel près.
                    coverage(line) * coverage(in_x - dx) * coverage(in_y - dy)
                },
            );
        }
    }

    /// Le trait de progression.
    fn bar(&self, canvas: &mut Canvas, progress: f32) {
        let u = self.unit;
        let half = 100.0 * u;
        let thick = 1.5 * u;
        let y = self.cy + 240.0 * u;
        canvas.capsule(self.cx, y, half, thick, RAISED, 1.0);
        let filled = half * progress.clamp(0.0, 1.0);
        canvas.capsule(self.cx - half + filled, y, filled, thick, GREEN, 1.0);
    }
}

/// Les lignes de texte d'une étape, déjà dessinées.
struct Text {
    name: Option<String>,
    lines: Vec<Line>,
}

impl Text {
    fn new(scene: &Scene, step: &Step, account: Option<&str>) -> Text {
        let mut text = Text {
            name: None,
            lines: Vec::new(),
        };
        let (Ok(regular), Ok(medium)) = (
            FontRef::try_from_slice(REGULAR),
            FontRef::try_from_slice(MEDIUM),
        ) else {
            return text;
        };
        let room = scene.w - 2.0 * (0.07 * scene.w).max(6.0);
        let middle = |offset: f32| scene.cy + offset * scene.unit;

        let big = PxScale::from(36.0 * scene.unit);
        if let Some(account) = account {
            let name = shorten(&medium, big, account, room);
            text.lines.extend(Line::new(
                &medium,
                big,
                &name,
                TEXT,
                scene.cx,
                middle(172.0),
            ));
            text.name = Some(name);
        }

        let small = PxScale::from(22.0 * scene.unit);
        let line = shorten(&regular, small, step.text(), room);
        text.lines.extend(Line::new(
            &regular,
            small,
            &line,
            SECONDARY,
            scene.cx,
            middle(204.0),
        ));
        text
    }
}

/// Les glyphes de `text` posés à partir de `x = 0`, et la largeur totale.
fn glyphs(font: &FontRef, scale: PxScale, text: &str) -> (Vec<Glyph>, f32) {
    let scaled = font.as_scaled(scale);
    let mut x = 0.0;
    let mut previous = None;
    let glyphs = text
        .chars()
        .map(|c| {
            let id = scaled.glyph_id(c);
            if let Some(previous) = previous {
                x += scaled.kern(previous, id);
            }
            let glyph = id.with_scale_and_position(scale, point(x, scaled.ascent()));
            x += scaled.h_advance(id);
            previous = Some(id);
            glyph
        })
        .collect();
    (glyphs, x)
}

fn width(font: &FontRef, scale: PxScale, text: &str) -> f32 {
    glyphs(font, scale, text).1
}

/// `text` s'il tient dans `room`, sinon son début suivi de « … ».
fn shorten(font: &FontRef, scale: PxScale, text: &str, room: f32) -> String {
    if width(font, scale, text) <= room {
        return text.to_owned();
    }
    let mut start = text.to_owned();
    while start.pop().is_some() {
        let short = format!("{}…", start.trim_end());
        if width(font, scale, &short) <= room {
            return short;
        }
    }
    String::new()
}

/// Une ligne de texte : l'opacité de chaque pixel de son rectangle.
struct Line {
    left: isize,
    top: isize,
    width: usize,
    alpha: Vec<u8>,
    color: u32,
}

impl Line {
    /// Centrée sur (`cx`, `cy`) ; `None` s'il n'y a rien à dessiner.
    fn new(
        font: &FontRef,
        scale: PxScale,
        text: &str,
        color: u32,
        cx: f32,
        cy: f32,
    ) -> Option<Line> {
        let (glyphs, advance) = glyphs(font, scale, text);
        // Un peu de marge : des glyphes dépassent de leur avance.
        let pad = 2;
        let width = advance.ceil() as usize + 2 * pad;
        let height = font.as_scaled(scale).height().ceil() as usize + 2 * pad;
        if advance <= 0.0 {
            return None;
        }
        let mut alpha = vec![0u8; width * height];
        for glyph in glyphs {
            let Some(outline) = font.outline_glyph(glyph) else {
                continue;
            };
            let bounds = outline.px_bounds();
            outline.draw(|x, y, amount| {
                let x = bounds.min.x as isize + x as isize + pad as isize;
                let y = bounds.min.y as isize + y as isize + pad as isize;
                if (0..width as isize).contains(&x) && (0..height as isize).contains(&y) {
                    let pixel = &mut alpha[y as usize * width + x as usize];
                    *pixel = pixel.saturating_add((amount.clamp(0.0, 1.0) * 255.0) as u8);
                }
            });
        }
        Some(Line {
            left: (cx - width as f32 / 2.0).round() as isize,
            top: (cy - height as f32 / 2.0).round() as isize,
            width,
            alpha,
            color,
        })
    }

    fn blit(&self, canvas: &mut Canvas) {
        for (row, values) in self.alpha.chunks(self.width).enumerate() {
            let y = self.top + row as isize;
            if !(0..canvas.h as isize).contains(&y) {
                continue;
            }
            for (column, &alpha) in values.iter().enumerate() {
                let x = self.left + column as isize;
                if alpha != 0 && (0..canvas.w as isize).contains(&x) {
                    let pixel = &mut canvas.dst[y as usize * canvas.w + x as usize];
                    *pixel = mix(*pixel, self.color, alpha);
                }
            }
        }
    }
}

/// L'image en cours de dessin.
struct Canvas<'a> {
    dst: &'a mut [u32],
    w: usize,
    h: usize,
}

impl Canvas<'_> {
    /// Peint `color` dans le rectangle (gauche, haut, droite, bas), avec
    /// l'opacité que `opacity` donne au centre de chaque pixel.
    fn shape(
        &mut self,
        (left, top, right, bottom): (f32, f32, f32, f32),
        color: u32,
        opacity: impl Fn(f32, f32) -> f32,
    ) {
        let columns = (left.max(0.0) as usize)..(right.ceil().max(0.0) as usize).min(self.w);
        for y in (top.max(0.0) as usize)..(bottom.ceil().max(0.0) as usize).min(self.h) {
            for x in columns.clone() {
                let alpha = (opacity(x as f32 + 0.5, y as f32 + 0.5) * 255.0) as u8;
                if alpha != 0 {
                    let pixel = &mut self.dst[y * self.w + x];
                    *pixel = mix(*pixel, color, alpha);
                }
            }
        }
    }

    /// Un trait horizontal aux bouts ronds, de demi-longueur `half` et de
    /// demi-épaisseur `thick`.
    fn capsule(&mut self, cx: f32, cy: f32, half: f32, thick: f32, color: u32, opacity: f32) {
        if half <= 0.0 {
            return;
        }
        let thick = thick.min(half);
        self.shape(
            (
                cx - half - 1.0,
                cy - thick - 1.0,
                cx + half + 1.0,
                cy + thick + 1.0,
            ),
            color,
            |x, y| opacity * coverage(rounded_box(x - cx, y - cy, half, thick, thick)),
        );
    }
}

/// Distance signée au bord d'un rectangle aux coins arrondis centré en (0, 0).
fn rounded_box(x: f32, y: f32, half_w: f32, half_h: f32, corner: f32) -> f32 {
    let dx = x.abs() - (half_w - corner);
    let dy = y.abs() - (half_h - corner);
    let (out_x, out_y) = (dx.max(0.0), dy.max(0.0));
    (out_x * out_x + out_y * out_y).sqrt() + dx.max(dy).min(0.0) - corner
}

/// Part d'un pixel couverte, d'après sa distance au bord (négative dedans).
fn coverage(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

/// 0 : `under` ; 255 : `over`.
fn mix(under: u32, over: u32, alpha: u8) -> u32 {
    let alpha = u32::from(alpha);
    let channel = |shift: u32| {
        let under = (under >> shift) & 0xFF;
        let over = (over >> shift) & 0xFF;
        ((under * (255 - alpha) + over * alpha + 127) / 255) << shift
    };
    channel(16) | channel(8) | channel(0)
}

/// 0 : `from` ; 255 : `dst` inchangé.
pub fn fade(from: &[u32], dst: &mut [u32], alpha: u8) {
    for (pixel, &under) in dst.iter_mut().zip(from) {
        *pixel = mix(under, *pixel, alpha);
    }
}

/// Nombre de durées de dessin sur lesquelles porte la moyenne.
const SAMPLES: usize = 10;

/// Rythme des images : 60 par seconde, 30 tant que le dessin est trop lent.
#[derive(Default)]
pub struct Pace {
    samples: [Duration; SAMPLES],
    recorded: usize,
    slow: bool,
}

impl Pace {
    pub fn record(&mut self, drawing: Duration) {
        self.samples[self.recorded % SAMPLES] = drawing;
        self.recorded += 1;
        if self.recorded < SAMPLES {
            return;
        }
        let mean = self.samples.iter().sum::<Duration>() / SAMPLES as u32;
        // Deux seuils écartés : le rythme ne fait pas d'aller-retour.
        if mean > Duration::from_millis(8) {
            self.slow = true;
        } else if mean < Duration::from_millis(4) {
            self.slow = false;
        }
    }

    pub fn interval(&self) -> Duration {
        Duration::from_millis(if self.slow { 33 } else { 16 })
    }
}
