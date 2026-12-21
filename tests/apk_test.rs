use riotdroid::apk::*;
use riotdroid::config::Config;
use riotdroid::runner::{FakeRunner, Output};
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;

const PKG: &str = "com.riotgames.mobile.leagueconnect";

fn out(status: i32, stdout: &str, stderr: &str) -> Output {
    Output {
        status,
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
    }
}

fn cfg() -> Config {
    Config {
        sdk_dir: Path::new("/sdk dir/é").to_path_buf(),
        ..Config::default()
    }
}

/// Écrit un zip `path` contenant les entrées (nom, contenu) données.
fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let file = std::fs::File::create(path).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in entries {
        zip.start_file(*name, opts).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn single_apk_is_kept_as_is() {
    let tmp = tempfile::tempdir().unwrap();
    let apk = tmp.path().join("Riot Mobile.apk");
    write_zip(
        &apk,
        &[("AndroidManifest.xml", b"m"), ("classes.dex", b"d")],
    );
    let dest = tmp.path().join("dest");
    std::fs::create_dir(&dest).unwrap();
    let parts = apk_parts(&apk, &dest).unwrap();
    assert_eq!(parts, vec![apk]);
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 0);
}

#[test]
fn bundle_parts_are_extracted() {
    let tmp = tempfile::tempdir().unwrap();
    let bundle = tmp.path().join("riot.xapk");
    write_zip(
        &bundle,
        &[
            ("manifest.json", b"{}"),
            ("base.apk", b"base"),
            ("splits/config.arm64_v8a.APK", b"split"),
            ("Android/obb/x.obb", b"obb"),
        ],
    );
    let dest = tmp.path().join("dest");
    std::fs::create_dir(&dest).unwrap();
    let parts = apk_parts(&bundle, &dest).unwrap();
    let names: Vec<String> = parts
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["base.apk", "config.arm64_v8a.APK"]);
    for p in &parts {
        assert_eq!(p.parent().unwrap(), dest);
        assert!(p.is_file());
    }
    assert_eq!(std::fs::read(&parts[0]).unwrap(), b"base");
    assert_eq!(std::fs::read(&parts[1]).unwrap(), b"split");
    // Seuls les .apk sont extraits.
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 2);
}

#[test]
fn non_zip_or_empty_bundle_is_french_error() {
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("dest");
    std::fs::create_dir(&dest).unwrap();

    let text = tmp.path().join("pas un zip.apk");
    std::fs::write(&text, "bonjour").unwrap();
    let err = apk_parts(&text, &dest).unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.contains("aucun .apk lisible"), "{msg}");
    assert!(msg.contains(".xapk"), "{msg}");

    let empty = tmp.path().join("vide.xapk");
    write_zip(&empty, &[("manifest.json", b"{}"), ("icon.png", b"p")]);
    let err = apk_parts(&empty, &dest).unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.contains("aucun .apk lisible"), "{msg}");
    assert!(msg.contains(".xapk"), "{msg}");
}

#[test]
fn install_args_are_separate() {
    let parts = vec![
        PathBuf::from("C:\\Users\\Élise\\Mes apk\\base.apk"),
        PathBuf::from("C:\\Users\\Élise\\Mes apk\\config.fr.apk"),
    ];
    let args = install_args("emulator-5554", &parts);
    let expected: Vec<OsString> = [
        "-s",
        "emulator-5554",
        "install-multiple",
        "-r",
        "--user",
        "all",
        "C:\\Users\\Élise\\Mes apk\\base.apk",
        "C:\\Users\\Élise\\Mes apk\\config.fr.apk",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    assert_eq!(args, expected);
}

fn single_apk(tmp: &Path) -> PathBuf {
    let apk = tmp.join("riot.apk");
    write_zip(&apk, &[("AndroidManifest.xml", b"m")]);
    apk
}

#[test]
fn wrong_app_is_reported() {
    let tmp = tempfile::tempdir().unwrap();
    let apk = single_apk(tmp.path());
    let r = FakeRunner::new();
    r.expect("adb.exe", &["install-multiple"], out(0, "Success\n", ""));
    r.expect(
        "adb.exe",
        &["pm", "list", "packages", PKG],
        out(0, "package:com.autre.appli\n", ""),
    );
    let err = install(&r, &cfg(), &apk).unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.contains("n'est pas Riot Mobile"), "{msg}");
    assert!(msg.contains(PKG), "{msg}");
}

#[test]
fn install_passes_the_file_as_one_argument() {
    let tmp = tempfile::tempdir().unwrap();
    let apk = single_apk(tmp.path());
    let r = FakeRunner::new();
    r.expect("adb.exe", &["install-multiple"], out(0, "Success\n", ""));
    r.expect(
        "adb.exe",
        &["pm", "list", "packages", PKG],
        out(0, &format!("package:{PKG}\n"), ""),
    );
    install(&r, &cfg(), &apk).unwrap();
    let calls = r.calls();
    assert_eq!(calls[0].1, install_args("emulator-5554", &[apk]));
}

#[test]
fn install_failure_shows_adb_stderr() {
    let tmp = tempfile::tempdir().unwrap();
    let apk = single_apk(tmp.path());
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["install-multiple"],
        out(1, "", "Failure [INSTALL_FAILED_NO_MATCHING_ABIS]\n"),
    );
    let err = install(&r, &cfg(), &apk).unwrap_err();
    assert_eq!(
        format!("{err:#}"),
        "L'installation a échoué : Failure [INSTALL_FAILED_NO_MATCHING_ABIS]"
    );
}
