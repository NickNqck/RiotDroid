use riotdroid::config::Config;

#[test]
fn default_values_match_spec() {
    let c = Config::default();
    assert_eq!(c.avd_name, "riotdroid");
    assert_eq!(c.package, "com.riotgames.mobile.leagueconnect");
    assert_eq!(
        (c.console_port, c.grpc_port, c.boot_timeout_secs),
        (5554, 8554, 180)
    );
    assert!(c.sdk_dir.ends_with("sdk"));
}

#[test]
fn missing_file_gives_default() {
    let dir = tempfile::tempdir().unwrap();
    let c = Config::load_or_default(&dir.path().join("absent.toml")).unwrap();
    assert_eq!(c, Config::default());
}

#[test]
fn partial_file_keeps_other_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "grpc_port = 9000\n").unwrap();
    let c = Config::load_or_default(&path).unwrap();
    assert_eq!(c.grpc_port, 9000);
    assert_eq!(c.console_port, 5554);
    assert_eq!(c.avd_name, "riotdroid");
}

#[test]
fn invalid_file_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "grpc_port = \"pas un nombre\"\n").unwrap();
    assert!(Config::load_or_default(&path).is_err());
}

#[test]
fn default_config_path_ends_with_config_toml() {
    assert!(riotdroid::config::default_config_path().ends_with("config.toml"));
}

#[test]
fn sdk_dir_ends_with_riotdroid_sdk_components() {
    let c = Config::default();
    assert!(c
        .sdk_dir
        .ends_with(std::path::Path::new("RiotDroid").join("sdk")));
}

#[test]
fn config_path_is_under_riotdroid_dir() {
    let p = riotdroid::config::default_config_path();
    assert!(p.ends_with(std::path::Path::new("RiotDroid").join("config.toml")));
}

#[test]
fn flip_frames_defaults_to_false_and_loads_true() {
    assert!(!riotdroid::config::Config::default().flip_frames);
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("config.toml");
    std::fs::write(&p, "flip_frames = true\n").unwrap();
    assert!(
        riotdroid::config::Config::load_or_default(&p)
            .unwrap()
            .flip_frames
    );
}

#[test]
fn gpu_defaults_to_host_and_can_be_overridden() {
    assert_eq!(Config::default().gpu, "host");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "grpc_port = 9000\n").unwrap();
    assert_eq!(Config::load_or_default(&path).unwrap().gpu, "host");
    std::fs::write(&path, "gpu = \"swiftshader_indirect\"\n").unwrap();
    assert_eq!(
        Config::load_or_default(&path).unwrap().gpu,
        "swiftshader_indirect"
    );
}
