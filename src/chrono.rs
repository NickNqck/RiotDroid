//! Durée de chaque étape d'une ouverture de Riot Mobile, notée dans `demarrage.csv`.
//! Seules les durées sont écrites : aucun nom de compte n'y figure.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Les étapes d'une ouverture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Camera,
    Emulator,
    Root,
    Lighten,
    Switch,
    Network,
    Launch,
}

impl Step {
    fn name(self) -> &'static str {
        match self {
            Step::Camera => "camera",
            Step::Emulator => "emulator",
            Step::Root => "root",
            Step::Lighten => "lighten",
            Step::Switch => "switch",
            Step::Network => "network",
            Step::Launch => "launch",
        }
    }
}

/// L'ouverture en cours : ses étapes, et l'instant de la dernière marque.
struct Run {
    last: Instant,
    steps: Vec<(Step, Duration)>,
}

static RUN: Mutex<Option<Run>> = Mutex::new(None);

/// Lignes gardées dans `demarrage.csv`.
pub const LOG_LINES: usize = 200;

fn lock() -> MutexGuard<'static, Option<Run>> {
    RUN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Commence une ouverture : le temps se compte à partir de maintenant.
pub fn reset() {
    *lock() = Some(Run {
        last: Instant::now(),
        steps: Vec::new(),
    });
}

/// Note la fin d'une étape : sa durée depuis la marque précédente (ou le départ).
/// Hors d'une ouverture, rien n'est noté.
pub fn mark(step: Step) {
    let now = Instant::now();
    if let Some(run) = lock().as_mut() {
        run.steps.push((step, now - run.last));
        run.last = now;
    }
}

/// Ne compte pas le temps écoulé depuis la dernière marque (l'utilisateur choisit).
pub fn skip() {
    if let Some(run) = lock().as_mut() {
        run.last = Instant::now();
    }
}

/// Termine l'ouverture et rend ses étapes.
pub fn finish() -> Vec<(Step, Duration)> {
    lock().take().map(|run| run.steps).unwrap_or_default()
}

/// Les étapes en texte : `camera=12,emulator=3400` (millisecondes).
pub fn text(steps: &[(Step, Duration)]) -> String {
    let parts: Vec<String> = steps
        .iter()
        .map(|(step, took)| format!("{}={}", step.name(), took.as_millis()))
        .collect();
    parts.join(",")
}

/// Termine l'ouverture, ajoute sa ligne à `path` (`horodatage,étape=ms,...`) et ne
/// garde que les dernières. Sans étape, n'écrit rien.
pub fn write(path: &Path) -> std::io::Result<()> {
    let steps = finish();
    if steps.is_empty() {
        return Ok(());
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut lines: Vec<String> = std::fs::read_to_string(path)
        .map(|text| text.lines().map(str::to_string).collect())
        .unwrap_or_default();
    lines.push(format!("{stamp},{}", text(&steps)));
    let first = lines.len().saturating_sub(LOG_LINES);
    std::fs::write(path, lines[first..].join("\n") + "\n")
}
