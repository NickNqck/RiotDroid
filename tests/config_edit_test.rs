use riotdroid::config::Config;
use riotdroid::config_edit::{reset, save, Advanced, Applies, Change, Field, KEYS};
use std::path::{Path, PathBuf};

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

fn base() -> Advanced {
    Advanced::from_config(&Config::default())
}

#[test]
fn save_keeps_comments_order_and_unknown_keys() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    write(
        &path,
        "# mon PC\r\ngpu = \"host\" # rapide\r\nancien_reglage = 3\r\ncamera_zone = 400 # zone\r\n",
    );
    save(&path, &[Change::CameraZone(600), Change::Camera(false)]).unwrap();
    let text = read(&path);
    for kept in ["# mon PC", "# rapide", "# zone", "ancien_reglage = 3"] {
        assert!(text.contains(kept), "{kept} perdu :\n{text}");
    }
    let cfg = Config::load_or_default(&path).unwrap();
    assert_eq!(
        (cfg.camera_zone, cfg.camera, cfg.gpu.as_str()),
        (600, false, "host")
    );
    assert!(text.find("gpu").unwrap() < text.find("camera_zone").unwrap());
}

#[test]
fn missing_file_is_created_with_only_the_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    save(&path, &[Change::Updates(false)]).unwrap();
    assert!(!Config::load_or_default(&path).unwrap().maj);
    assert!(!read(&path).contains("gpu"), "{}", read(&path));
}

#[test]
fn windows_path_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    save(&path, &[Change::SdkDir("C:\\Users\\Élise\\sdk".into())]).unwrap();
    let cfg = Config::load_or_default(&path).unwrap();
    assert_eq!(cfg.sdk_dir, PathBuf::from("C:\\Users\\Élise\\sdk"));
}

#[test]
fn broken_file_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let broken = "camera_zone = \n[pas fermé";
    write(&path, broken);
    assert!(save(&path, &[Change::Camera(false)]).is_err());
    assert_eq!(read(&path), broken);
}

#[test]
fn reset_renames_and_replaces_an_older_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let old = dir.path().join("config.toml.ancien");
    write(&path, "a = 1\n");
    reset(&path).unwrap();
    assert!(!path.exists());
    assert_eq!(read(&old), "a = 1\n");
    write(&path, "b = 2\n");
    reset(&path).unwrap();
    assert_eq!(read(&old), "b = 2\n");
    // Rien à remettre : sans erreur.
    reset(&path).unwrap();
}

#[test]
fn every_config_key_can_be_changed() {
    let table: toml::Table = toml::from_str(&toml::to_string(&Config::default()).unwrap()).unwrap();
    let mut keys: Vec<&str> = table.keys().map(String::as_str).collect();
    let mut known = KEYS.to_vec();
    keys.sort_unstable();
    known.sort_unstable();
    assert_eq!(keys, known);
    let changes = [
        Change::Camera(true),
        Change::CameraZone(400),
        Change::Updates(true),
        Change::Hibernate(false),
        Change::Gpu("host".into()),
        Change::Cores(0),
        Change::Memory(0),
        Change::FlipFrames(false),
        Change::SdkDir(PathBuf::from("C:\\x")),
        Change::BootTimeout(180),
        Change::ConsolePort(5554),
        Change::GrpcPort(8554),
        Change::AvdName("riotdroid".into()),
        Change::Package("com.x".into()),
    ];
    for change in &changes {
        assert!(KEYS.contains(&change.key()), "{}", change.key());
    }
}

#[test]
fn advanced_bounds() {
    let mut a = base();
    a.boot_timeout = "29".into();
    assert!(a.error(Field::BootTimeout).is_some());
    a.boot_timeout = "30".into();
    assert!(a.error(Field::BootTimeout).is_none());
    a.boot_timeout = "1800".into();
    assert!(a.error(Field::BootTimeout).is_none());
    a.boot_timeout = "1801".into();
    assert!(a.error(Field::BootTimeout).is_some());

    a.console_port = "5555".into();
    assert!(a.error(Field::ConsolePort).is_some());
    for ok in ["5554", "5682"] {
        a.console_port = ok.into();
        assert!(a.error(Field::ConsolePort).is_none(), "{ok}");
    }
    a.console_port = "5684".into();
    assert!(a.error(Field::ConsolePort).is_some());
    a.console_port = "5554".into();

    a.grpc_port = "5554".into();
    assert!(a.error(Field::GrpcPort).is_some());
    a.grpc_port = "5555".into();
    assert!(a.error(Field::GrpcPort).is_some());
    a.grpc_port = "1023".into();
    assert!(a.error(Field::GrpcPort).is_some());
    for ok in ["1024", "65535", "8554"] {
        a.grpc_port = ok.into();
        assert!(a.error(Field::GrpcPort).is_none(), "{ok}");
    }

    for bad in ["", "mon appareil", "é"] {
        a.avd_name = bad.into();
        assert!(a.error(Field::AvdName).is_some(), "{bad:?}");
    }
    a.avd_name = "riotdroid.2-x_y".into();
    assert!(a.error(Field::AvdName).is_none());

    a.package = "a/b".into();
    assert!(a.error(Field::Package).is_some());
    a.package = "com-x".into();
    assert!(a.error(Field::Package).is_some());
    a.package = "com.riotgames.mobile.leagueconnect".into();
    assert!(a.error(Field::Package).is_none());

    for bad in ["", "relatif"] {
        a.sdk_dir = bad.into();
        assert!(a.error(Field::SdkDir).is_some(), "{bad:?}");
    }
    for ok in ["C:\\Android", "/x"] {
        a.sdk_dir = ok.into();
        assert!(a.error(Field::SdkDir).is_none(), "{ok}");
    }
}

#[test]
fn advanced_changes_only_what_differs() {
    let cfg = Config::default();
    let mut a = Advanced::from_config(&cfg);
    assert_eq!(a.changes(&cfg), Some(vec![]));
    a.boot_timeout = "60".into();
    a.package = "com.exemple.jeu".into();
    assert_eq!(
        a.changes(&cfg),
        Some(vec![
            Change::BootTimeout(60),
            Change::Package("com.exemple.jeu".into())
        ])
    );
    a.grpc_port = "x".into();
    assert_eq!(a.changes(&cfg), None);
}

#[test]
fn each_change_knows_when_it_applies() {
    for change in [
        Change::CameraZone(600),
        Change::FlipFrames(true),
        Change::Updates(false),
    ] {
        assert_eq!(change.applies(), Applies::Now, "{}", change.key());
    }
    for change in [Change::BootTimeout(60), Change::Package("fr.x".into())] {
        assert_eq!(change.applies(), Applies::NextOpening, "{}", change.key());
    }
    for change in [
        Change::Camera(false),
        Change::Hibernate(false),
        Change::Gpu("host".into()),
        Change::Cores(8),
        Change::Memory(6),
        Change::SdkDir(PathBuf::from(r"C:\Android")),
        Change::ConsolePort(5554),
        Change::GrpcPort(8554),
        Change::AvdName("riotdroid".into()),
    ] {
        assert_eq!(
            change.applies(),
            Applies::AndroidRestart,
            "{}",
            change.key()
        );
    }
}
