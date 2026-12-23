//! Un réglage mal écrit dans `config.toml` est signalé, sans empêcher l'ouverture.

use riotdroid::config::{unknown_key_text, Config};

fn load(text: &str) -> Config {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, text).unwrap();
    Config::load_or_default(&path).unwrap()
}

#[test]
fn a_misspelled_setting_is_reported_and_the_rest_is_kept() {
    let cfg = load("camara_zone = 700\ngrpc_port = 9000\n");
    assert_eq!(cfg.unknown_keys, ["camara_zone"]);
    assert_eq!(cfg.camera_zone, 400);
    assert_eq!(cfg.grpc_port, 9000);
}

#[test]
fn known_settings_and_the_old_obs_line_say_nothing() {
    assert!(load("camera_zone = 700\nveille = true\nobs_path = \"x\"\n")
        .unknown_keys
        .is_empty());
    assert!(load("").unknown_keys.is_empty());
}

#[test]
fn the_closest_setting_is_suggested() {
    assert_eq!(
        unknown_key_text("camara_zone"),
        "Le réglage « camara_zone » n'existe pas dans config.toml : il est ignoré. \
         Tu voulais dire « camera_zone » ?"
    );
    assert_eq!(
        unknown_key_text("Camera_Zone"),
        "Le réglage « Camera_Zone » n'existe pas dans config.toml : il est ignoré. \
         Tu voulais dire « camera_zone » ?"
    );
    assert_eq!(
        unknown_key_text("couleur"),
        "Le réglage « couleur » n'existe pas dans config.toml : il est ignoré."
    );
}
