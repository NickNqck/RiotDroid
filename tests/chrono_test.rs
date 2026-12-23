//! Durée de chaque étape d'une ouverture, notée dans `demarrage.csv` sans aucun nom de compte.

use riotdroid::chrono::{self, Step};

#[test]
fn log_keeps_200_lines_without_names() {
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
