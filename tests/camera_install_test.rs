use riotdroid::camera_install::*;
use riotdroid::runner::{FakeRunner, Output};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

const DLL: &[u8] = include_bytes!("../native/camera/bin/RiotDroidCam.dll");
const HELPER: &[u8] = include_bytes!("../native/camera/bin/riotdroid-camera.exe");

fn out(status: i32, stdout: &str) -> Output {
    Output {
        status,
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

fn strs(args: &[OsString]) -> Vec<String> {
    args.iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
}

fn read(path: PathBuf) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

fn put(dir: &Path, name: &str, bytes: &[u8]) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join(name), bytes).unwrap();
}

fn put_installed(dir: &Path) {
    put(dir, DLL_NAME, DLL);
    put(dir, HELPER_NAME, HELPER);
}

/// Dossier d'échange tel que l'assistant le prépare, avec une image.
fn exchange(program_data: &Path) -> PathBuf {
    let camera = program_data.join("RiotDroid").join("camera");
    put(&camera, "ne-pas-supprimer", b"");
    put(&camera, "image.bin", b"x");
    camera
}

fn succeeding() -> FakeRunner {
    let r = FakeRunner::new();
    r.expect("riotdroid-camera.exe", &[], out(0, ""));
    r.expect("regsvr32", &[], out(0, ""));
    r
}

#[test]
fn state_missing_outdated_ready() {
    let tmp = TempDir::new().unwrap();
    assert_eq!(state(tmp.path()), InstallState::Missing);
    put_installed(tmp.path());
    assert_eq!(state(tmp.path()), InstallState::Ready);
    put(tmp.path(), HELPER_NAME, b"ancien");
    assert_eq!(state(tmp.path()), InstallState::Outdated);
    put_installed(tmp.path());
    put(tmp.path(), DLL_NAME, b"ancienne");
    assert_eq!(state(tmp.path()), InstallState::Outdated);
    std::fs::remove_file(tmp.path().join(HELPER_NAME)).unwrap();
    put(tmp.path(), DLL_NAME, DLL);
    assert_eq!(state(tmp.path()), InstallState::Outdated);
}

#[test]
fn install_writes_then_prepares_then_registers() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("RiotDroid");
    let r = succeeding();
    install_files(&r, &dir).unwrap();
    let calls = r.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0].0, dir.join(HELPER_NAME));
    assert_eq!(strs(&calls[0].1), ["--preparer-dossier"]);
    assert!(calls[1].0.ends_with("regsvr32"), "{calls:?}");
    assert_eq!(
        strs(&calls[1].1),
        ["/s".to_string(), dir.join(DLL_NAME).display().to_string()]
    );
    assert_eq!(state(&dir), InstallState::Ready);
}

#[test]
fn install_replaces_existing_files() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();
    put(dir, DLL_NAME, b"ancienne dll");
    put(dir, HELPER_NAME, b"ancien exe");
    // Un « .old » supprimable, et un autre qui ne l'est pas (dossier non vide).
    put(dir, "RiotDroidCam.dll.old", b"encore plus ancienne");
    put(&dir.join("riotdroid-camera.exe.old"), "bloque", b"");
    install_files(&succeeding(), dir).unwrap();
    assert_eq!(read(dir.join("RiotDroidCam.dll.old")), b"ancienne dll");
    assert_eq!(read(dir.join("riotdroid-camera.exe.2.old")), b"ancien exe");
    assert_eq!(state(dir), InstallState::Ready);
}

#[test]
fn failed_registration_removes_the_dll() {
    let tmp = TempDir::new().unwrap();
    let r = FakeRunner::new();
    r.expect("riotdroid-camera.exe", &[], out(0, ""));
    r.expect("regsvr32", &[], out(5, ""));
    assert!(install_files(&r, tmp.path()).is_err());
    assert!(!tmp.path().join(DLL_NAME).exists());
    assert_eq!(state(tmp.path()), InstallState::Missing);
}

#[test]
fn failed_preparation_reports_the_helper_message_and_removes_the_dll() {
    let tmp = TempDir::new().unwrap();
    let r = FakeRunner::new();
    r.expect(
        "riotdroid-camera.exe",
        &[],
        out(1, "ERREUR Dossier d'échange impossible.\n"),
    );
    let err = install_files(&r, tmp.path()).unwrap_err();
    assert!(
        format!("{err:#}").contains("Dossier d'échange impossible."),
        "{err:#}"
    );
    assert_eq!(r.calls().len(), 1);
    assert_eq!(state(tmp.path()), InstallState::Missing);
}

#[test]
fn uninstall_unregisters_then_deletes() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("prog");
    let data = tmp.path().join("data");
    put_installed(&dir);
    put(&dir, "RiotDroidCam.dll.old", b"");
    put(&dir, "riotdroid-camera.exe.2.old", b"");
    exchange(&data);
    let r = succeeding();
    uninstall_files_with(&r, &dir, Some(&data)).unwrap();
    let calls = r.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert!(calls[0].0.ends_with("regsvr32"));
    assert_eq!(
        strs(&calls[0].1),
        [
            "/s".to_string(),
            "/u".to_string(),
            dir.join(DLL_NAME).display().to_string()
        ]
    );
    assert!(!dir.exists());
    assert!(!data.join("RiotDroid").exists());
}

#[test]
fn failed_unregistration_keeps_the_files() {
    let tmp = TempDir::new().unwrap();
    put_installed(tmp.path());
    let r = FakeRunner::new();
    r.expect("regsvr32", &[], out(5, ""));
    assert!(uninstall_files_with(&r, tmp.path(), None).is_err());
    assert_eq!(state(tmp.path()), InstallState::Ready);
}

#[test]
fn uninstall_when_missing_is_ok() {
    let tmp = TempDir::new().unwrap();
    let r = FakeRunner::new();
    uninstall_files(&r, &tmp.path().join("absent")).unwrap();
    uninstall_files_with(&r, &tmp.path().join("absent"), Some(tmp.path())).unwrap();
    assert!(r.calls().is_empty());
}

#[test]
fn uninstall_keeps_unknown_files() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("prog");
    let data = tmp.path().join("data");
    put_installed(&dir);
    put(&dir, "autre.txt", b"");
    let camera = exchange(&data);
    put(&camera, "autre.txt", b"");
    uninstall_files_with(&succeeding(), &dir, Some(&data)).unwrap();
    assert!(dir.join("autre.txt").exists());
    assert!(camera.join("autre.txt").exists());
    assert!(!camera.join("image.bin").exists());
    assert!(!camera.join("ne-pas-supprimer").exists());
}

#[test]
fn uninstall_stops_before_anything_when_the_image_is_held() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("prog");
    let data = tmp.path().join("data");
    put_installed(&dir);
    let camera = data.join("RiotDroid").join("camera");
    put(&camera, "ne-pas-supprimer", b"");
    // Un dossier à la place de l'image : sa suppression échoue.
    put(&camera.join("image.bin"), "x", b"");
    let r = succeeding();
    let err = uninstall_files_with(&r, &dir, Some(&data)).unwrap_err();
    assert!(format!("{err:#}").contains("ferme RiotDroid"), "{err:#}");
    assert!(r.calls().is_empty());
    assert_eq!(state(&dir), InstallState::Ready);
    assert!(camera.join("ne-pas-supprimer").exists());
}

#[cfg(unix)]
#[test]
fn uninstall_never_follows_links() {
    use std::os::unix::fs::symlink;
    // Lien à la place de « camera », puis à la place de « RiotDroid ».
    for linked in ["RiotDroid/camera", "RiotDroid"] {
        let tmp = TempDir::new().unwrap();
        let data = tmp.path().join("data");
        let target = tmp.path().join("cible");
        let inside = if linked == "RiotDroid" {
            target.join("camera")
        } else {
            target.clone()
        };
        put(&inside, "image.bin", b"x");
        put(&inside, "ne-pas-supprimer", b"x");
        let link = data.join(linked);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        symlink(&target, &link).unwrap();
        uninstall_files_with(&FakeRunner::new(), &tmp.path().join("prog"), Some(&data)).unwrap();
        assert!(inside.join("image.bin").exists(), "{linked}");
        assert!(inside.join("ne-pas-supprimer").exists(), "{linked}");
    }
}

#[test]
fn elevate_passes_path_by_env() {
    let exe = Path::new(r"C:\Users\Zoé Test\riotdroid.exe");
    let r = FakeRunner::new();
    r.expect("powershell", &[], out(0, ""));
    elevate(&r, exe, "installer").unwrap();
    elevate(&r, exe, "desinstaller").unwrap();
    for ((program, args), action) in r.calls().iter().zip(["installer", "desinstaller"]) {
        assert!(program.ends_with("powershell"));
        assert_eq!(
            strs(args),
            [
                "-NoProfile".to_string(),
                "-Command".to_string(),
                format!("$p = Start-Process -FilePath $env:RIOTDROID_EXE -ArgumentList 'camera','{action}','--eleve' -Verb RunAs -Wait -PassThru; exit $p.ExitCode")
            ]
        );
    }
    assert_eq!(
        r.run_envs()[0],
        [("RIOTDROID_EXE".to_string(), exe.as_os_str().to_os_string())]
    );

    let refused = FakeRunner::new();
    refused.expect("powershell", &[], out(1, ""));
    let err = elevate(&refused, exe, "installer").unwrap_err();
    assert_eq!(format!("{err:#}"), "Installation refusée ou impossible.");
    assert!(elevate(&refused, exe, "autre'; calc").is_err());
    assert_eq!(refused.calls().len(), 1);
}

#[test]
fn request_checks_the_result_even_when_powershell_says_ok() {
    // PowerShell peut rendre 0 quand la demande de droits est refusée.
    let tmp = TempDir::new().unwrap();
    let r = FakeRunner::new();
    r.expect("powershell", &[], out(0, ""));
    let exe = Path::new("riotdroid.exe");
    assert!(request_install(&r, exe, tmp.path()).is_err());
    request_uninstall(&r, exe, tmp.path()).unwrap();
    put_installed(tmp.path());
    request_install(&r, exe, tmp.path()).unwrap();
    assert!(request_uninstall(&r, exe, tmp.path()).is_err());
}

#[test]
fn pending_removal_sees_old_files() {
    let tmp = TempDir::new().unwrap();
    assert!(!pending_removal(&tmp.path().join("absent")));
    put(tmp.path(), "autre.old", b"");
    assert!(!pending_removal(tmp.path()));
    put(tmp.path(), "RiotDroidCam.dll.2.old", b"");
    assert!(pending_removal(tmp.path()));
}
