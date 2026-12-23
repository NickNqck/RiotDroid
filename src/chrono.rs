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
pub fn mark(step: Step) {
    let now = Instant::now();
    let mut slot = lock();
    let run = slot.get_or_insert_with(|| Run {
        last: now,
        steps: Vec::new(),
    });
    run.steps.push((step, now - run.last));
    run.last = now;
}

/// Ajoute la ligne de l'ouverture à `path` (`horodatage,étape=ms,...`) et ne garde que
/// les dernières lignes. Termine l'ouverture ; sans étape, n'écrit rien.
pub fn write(path: &Path) -> std::io::Result<()> {
    let Some(run) = lock().take() else {
        return Ok(());
    };
    if run.steps.is_empty() {
        return Ok(());
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut line = stamp.to_string();
    for (step, took) in &run.steps {
        line.push_str(&format!(",{}={}", step.name(), took.as_millis()));
    }
    let mut lines: Vec<String> = std::fs::read_to_string(path)
        .map(|text| text.lines().map(str::to_string).collect())
        .unwrap_or_default();
    lines.push(line);
    let kept = lines.len().saturating_sub(LOG_LINES);
    std::fs::write(path, lines[kept..].join("\n") + "\n")
}
