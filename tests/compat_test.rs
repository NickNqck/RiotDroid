//! Compatibilité : les fichiers écrits par une ancienne version restent lisibles.

use riotdroid::accounts::Registry;
use std::path::Path;
use tempfile::TempDir;

#[test]
fn accounts_file_of_1_0_0_stays_readable() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/comptes-1.0.0.toml");
    let reg = Registry::load(&fixture).unwrap();
    let accounts: Vec<(&str, u32)> = reg
        .accounts
        .iter()
        .map(|a| (a.name.as_str(), a.user))
        .collect();
    assert_eq!(
        accounts,
        [("Test", 10), ("Élise Main", 11), ("smurf_2-b", 12)]
    );

    let tmp = TempDir::new().unwrap();
    let copy = tmp.path().join("comptes.toml");
    reg.save(&copy).unwrap();
    assert_eq!(Registry::load(&copy).unwrap(), reg);
}
