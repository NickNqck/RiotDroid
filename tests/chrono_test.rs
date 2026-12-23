//! Durée de chaque étape d'une ouverture, notée dans `demarrage.csv` sans aucun nom de compte.

use riotdroid::chrono::{self, Step};

/// Une seule ouverture à la fois : le chronomètre est global.
static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn log_keeps_200_lines_without_names() {
    let _guard = LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("demarrage.csv");
    for _ in 0..250 {
        chrono::reset();
        chrono::mark(Step::Emulator);
        chrono::mark(Step::Launch);
        chrono::write(&path).unwrap();
    }
    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 200);
    for line in lines {
        assert!(
            line.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == ',' || c == '='),
            "{line}"
        );
        assert!(line.contains("emulator="), "{line}");
    }
}

/// Le temps que l'utilisateur met à choisir son compte ne compte pas.
#[test]
fn skipped_time_is_not_counted() {
    let _guard = LOCK.lock().unwrap();
    chrono::reset();
    std::thread::sleep(std::time::Duration::from_millis(60));
    chrono::skip();
    chrono::mark(Step::Root);
    let steps = chrono::finish();
    assert_eq!(steps.len(), 1);
    assert!(steps[0].1.as_millis() < 50, "{steps:?}");
}

/// Hors d'une ouverture (ajout d'un compte), rien n'est noté.
#[test]
fn marks_outside_an_opening_are_ignored() {
    let _guard = LOCK.lock().unwrap();
    let _ = chrono::finish();
    chrono::mark(Step::Root);
    assert!(chrono::finish().is_empty());
}
