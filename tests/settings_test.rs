//! `reglages.toml` : lecture tolérante et écriture.

use riotdroid::settings::{settings_path, Settings};
use std::path::Path;

fn read(text: &[u8]) -> Settings {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("reglages.toml");
    std::fs::write(&path, text).unwrap();
    Settings::load(&path)
}

const ALL: Settings = Settings {
    animations: true,
    preload: true,
};

#[test]
fn settings_file_is_next_to_the_accounts() {
    let accounts = riotdroid::accounts::accounts_path().unwrap();
    assert_eq!(
        settings_path().unwrap(),
        accounts.with_file_name("reglages.toml")
    );
}

#[test]
fn absent_or_unreadable_file_gives_the_defaults() {
    assert_eq!(Settings::default(), ALL);
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(Settings::load(&tmp.path().join("reglages.toml")), ALL);
    // Un dossier à la place du fichier, du texte invalide, pas de l'UTF-8.
    assert_eq!(Settings::load(tmp.path()), ALL);
    assert_eq!(read(b"animations = "), ALL);
    assert_eq!(read(b"\xff\xfe"), ALL);
}

#[test]
fn missing_key_keeps_its_default() {
    assert_eq!(read(b""), ALL);
    assert_eq!(
        read(b"animations = false\n"),
        Settings {
            animations: false,
            preload: true
        }
    );
    assert_eq!(
        read(b"prechargement = false\n"),
        Settings {
            animations: true,
            preload: false
        }
    );
}

#[test]
fn unknown_key_is_ignored() {
    assert_eq!(
        read(b"animations = false\nautre = 3\n"),
        Settings {
            animations: false,
            preload: true
        }
    );
}

#[test]
fn save_then_load_gives_the_same_value() {
    let tmp = tempfile::tempdir().unwrap();
    // Le dossier n'existe pas encore.
    let path = tmp.path().join("RiotDroid").join("reglages.toml");
    for animations in [false, true] {
        for preload in [false, true] {
            let settings = Settings {
                animations,
                preload,
            };
            settings.save(&path).unwrap();
            assert_eq!(Settings::load(&path), settings);
        }
    }
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text, "animations = true\nprechargement = true\n");
}

#[test]
fn failed_save_is_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("fichier");
    std::fs::write(&file, "").unwrap();
    assert!(ALL.save(Path::new(&file.join("reglages.toml"))).is_err());
}
