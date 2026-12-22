//! Les binaires de la caméra, compilés à part, correspondent aux sources du dépôt.

use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn native() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("native/camera")
}

fn bin(name: &str) -> PathBuf {
    native().join("bin").join(name)
}

/// Contenu de SOURCES.sha256 : fichier → empreinte.
fn expected_hashes() -> BTreeMap<String, String> {
    std::fs::read_to_string(bin("SOURCES.sha256"))
        .expect("SOURCES.sha256 lisible")
        .lines()
        .map(|line| {
            let (hash, file) = line.split_once("  ").expect("« <sha256>  <fichier> »");
            (file.to_string(), hash.to_string())
        })
        .collect()
}

fn actual_hashes() -> BTreeMap<String, String> {
    std::fs::read_dir(native())
        .expect("native/camera lisible")
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let ext = path.extension().and_then(|e| e.to_str());
            matches!(ext, Some("h" | "cpp" | "def"))
        })
        .map(|path| {
            let mut bytes = std::fs::read(&path).unwrap();
            bytes.retain(|&b| b != b'\r');
            let name = path.file_name().unwrap().to_str().unwrap().to_string();
            (name, format!("{:x}", Sha256::digest(&bytes)))
        })
        .collect()
}

#[test]
fn binaries_match_sources() {
    // SOURCES.sha256 : « <sha256>  <fichier> » pour chaque .h/.cpp/.def de native/camera,
    // calculé sans les \r (Git peut les ajouter sous Windows).
    assert_eq!(
        expected_hashes(),
        actual_hashes(),
        "relance native/camera/build.sh"
    );
}

#[test]
fn binaries_are_windows_x64() {
    for f in ["RiotDroidCam.dll", "riotdroid-camera.exe"] {
        let b = std::fs::read(bin(f)).unwrap();
        let pe = u32::from_le_bytes(b[0x3c..0x40].try_into().unwrap()) as usize;
        assert_eq!((&b[..2], &b[pe..pe + 4]), (&b"MZ"[..], &b"PE\0\0"[..]));
        assert_eq!(&b[pe + 4..pe + 6], &[0x64, 0x86]);
    }
}
