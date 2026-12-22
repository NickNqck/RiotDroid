use riotdroid::config::Config;
use riotdroid::java::*;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use zip::write::SimpleFileOptions;

fn make_zip(path: &Path, entries: &[(&str, &str)]) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, content) in entries {
        z.start_file(*name, SimpleFileOptions::default()).unwrap();
        z.write_all(content.as_bytes()).unwrap();
    }
    z.finish().unwrap();
}

#[test]
fn private_home_is_next_to_the_sdk() {
    let cfg = Config {
        sdk_dir: PathBuf::from("/a/RiotDroid/sdk"),
        ..Config::default()
    };
    assert_eq!(private_home(&cfg), PathBuf::from("/a/RiotDroid/java"));
}

#[test]
fn download_is_pinned() {
    assert!(JAVA_URL.ends_with("OpenJDK21U-jre_x64_windows_hotspot_21.0.13.1_2.zip"));
    assert_eq!(JAVA_SHA256.len(), 64);
}

#[test]
fn unpack_strips_the_top_folder() {
    let tmp = TempDir::new().unwrap();
    let zip = tmp.path().join("java.zip");
    let home = tmp.path().join("java");
    make_zip(
        &zip,
        &[("jdk-x-jre/bin/java.exe", "v1"), ("jdk-x-jre/vieux", "")],
    );
    unpack(&zip, &home).unwrap();
    assert_eq!(
        std::fs::read_to_string(home.join("bin/java.exe")).unwrap(),
        "v1"
    );
    make_zip(&zip, &[("jdk-y-jre/bin/java.exe", "v2")]);
    unpack(&zip, &home).unwrap();
    assert_eq!(
        std::fs::read_to_string(home.join("bin/java.exe")).unwrap(),
        "v2"
    );
    assert!(!home.join("vieux").exists());
}

#[test]
fn unpack_keeps_the_users_neighbour_folders() {
    let tmp = TempDir::new().unwrap();
    let zip = tmp.path().join("a.zip");
    let home = tmp.path().join("java");
    for name in ["java.ancien", "java.nouveau"] {
        std::fs::create_dir(tmp.path().join(name)).unwrap();
        std::fs::write(tmp.path().join(name).join("a-moi"), "x").unwrap();
    }
    make_zip(&zip, &[("j/bin/java.exe", "v1")]);
    // Deux fois : pose, puis remplacement.
    unpack(&zip, &home).unwrap();
    unpack(&zip, &home).unwrap();
    for name in ["java.ancien", "java.nouveau"] {
        assert!(tmp.path().join(name).join("a-moi").is_file(), "{name}");
    }
}

#[test]
fn unpack_never_replaces_a_folder_it_did_not_make() {
    let tmp = TempDir::new().unwrap();
    let zip = tmp.path().join("java.zip");
    let home = tmp.path().join("java");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("a-moi.txt"), "x").unwrap();
    make_zip(&zip, &[("j/bin/java.exe", "v1")]);
    assert!(unpack(&zip, &home).is_err());
    assert!(home.join("a-moi.txt").is_file());
    assert!(!home.join("bin").exists());
}

#[test]
fn unpack_rejects_paths_outside() {
    let tmp = TempDir::new().unwrap();
    let zip = tmp.path().join("java.zip");
    let home = tmp.path().join("java");
    make_zip(&zip, &[("j/bin/java.exe", "avant")]);
    unpack(&zip, &home).unwrap();
    for bad in ["../x", "j/../x", "j/../../x"] {
        make_zip(&zip, &[("j/bin/java.exe", "après"), (bad, "x")]);
        assert!(unpack(&zip, &home).is_err(), "{bad}");
        assert_eq!(
            std::fs::read_to_string(home.join("bin/java.exe")).unwrap(),
            "avant"
        );
        assert!(!tmp.path().join("x").exists(), "{bad}");
        assert!(!tmp.path().join("java.riotdroid-nouveau").exists(), "{bad}");
    }
}

#[test]
fn interrupted_unpack_leaves_no_half_java() {
    let tmp = TempDir::new().unwrap();
    let zip = tmp.path().join("java.zip");
    let home = tmp.path().join("java");
    make_zip(&zip, &[("j/bin/java.exe", "contenu")]);
    let bytes = std::fs::read(&zip).unwrap();
    std::fs::write(&zip, &bytes[..bytes.len() / 2]).unwrap();
    assert!(unpack(&zip, &home).is_err());
    assert!(!home.exists());
    // Archive entière mais sans Java : rien non plus.
    make_zip(&zip, &[("j/lisez-moi", "")]);
    assert!(unpack(&zip, &home).is_err());
    assert!(!home.exists());
}
