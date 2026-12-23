//! Relecture de `config.toml` pendant une session : un changement vu une fois, les erreurs gardent la config précédente.

use riotdroid::config::Config;
use riotdroid::live::Watcher;

fn zone(zone: u32) -> String {
    format!("camera_zone = {zone}\n")
}

#[test]
fn change_is_seen_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, zone(600)).unwrap();
    let mut watcher = Watcher::new(path.clone(), Config::default());
    let seen = watcher.poll().expect("le changement est vu");
    assert_eq!(seen.camera_zone, 600);
    assert_eq!(watcher.poll(), None, "vu une seule fois");
}

#[test]
fn rewriting_the_same_values_is_silent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, zone(600)).unwrap();
    let mut watcher = Watcher::new(path.clone(), Config::default());
    watcher.poll();
    std::fs::write(&path, zone(600)).unwrap();
    assert_eq!(watcher.poll(), None);
}

#[test]
fn broken_file_keeps_the_last_config() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, zone(600)).unwrap();
    let mut watcher = Watcher::new(path.clone(), Config::default());
    watcher.poll();
    std::fs::write(&path, "camera_zone = [").unwrap();
    assert_eq!(watcher.poll(), None, "un fichier cassé ne change rien");
    std::fs::write(&path, zone(700)).unwrap();
    assert_eq!(watcher.poll().map(|c| c.camera_zone), Some(700));
}

#[test]
fn deleted_file_means_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, zone(600)).unwrap();
    let mut watcher = Watcher::new(path.clone(), Config::default());
    watcher.poll();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(watcher.poll(), Some(Config::default()));
}
