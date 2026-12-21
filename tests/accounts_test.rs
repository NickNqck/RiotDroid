use riotdroid::accounts::{validate_name, Account, Registry};

fn acc(name: &str, user: u32) -> Account {
    Account {
        name: name.to_string(),
        user,
    }
}

#[test]
fn names_follow_the_rules() {
    for ok in ["Main", "Mon Smurf", "Élise_2", "a-b", &"x".repeat(32)] {
        assert!(validate_name(ok).is_ok(), "devrait être accepté : {ok:?}");
    }
    for bad in ["", " Main", "Main ", "a/b", "a\"b", &"x".repeat(33)] {
        assert!(validate_name(bad).is_err(), "devrait être refusé : {bad:?}");
    }
    let msg = validate_name("a/b").unwrap_err().to_string();
    assert!(msg.contains("-") && msg.contains("_"), "{msg}");
}

#[test]
fn registry_round_trip_in_accented_folder() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir
        .path()
        .join("Données é")
        .join("RiotDroid")
        .join("comptes.toml");
    let mut reg = Registry::default();
    reg.add(acc("Mon Smurf", 10)).unwrap();
    reg.add(acc("Élise", 11)).unwrap();
    reg.save(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("[[compte]]"), "{text}");
    assert!(text.contains("nom = \"Mon Smurf\""), "{text}");
    assert!(text.contains("utilisateur = 10"), "{text}");
    let back = Registry::load(&path).unwrap();
    assert_eq!(back.accounts, reg.accounts);
    // Aucun fichier temporaire laissé à côté.
    let n = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
    assert_eq!(n, 1);
}

#[test]
fn missing_file_is_empty_registry() {
    let dir = tempfile::tempdir().unwrap();
    let reg = Registry::load(&dir.path().join("comptes.toml")).unwrap();
    assert!(reg.accounts.is_empty());
}

#[test]
fn duplicate_is_case_insensitive() {
    let mut reg = Registry::default();
    reg.add(acc("Main", 10)).unwrap();
    let err = reg.add(acc("main", 11)).unwrap_err().to_string();
    assert!(err.contains("existe déjà"), "{err}");
    assert_eq!(reg.accounts.len(), 1);
}

#[test]
fn find_and_remove_ignore_case() {
    let mut reg = Registry::default();
    reg.add(acc("Main", 10)).unwrap();
    reg.add(acc("Smurf", 11)).unwrap();
    assert_eq!(reg.find("MAIN").map(|a| a.user), Some(10));
    assert_eq!(reg.remove("smurf"), Some(acc("Smurf", 11)));
    assert_eq!(reg.remove("smurf"), None);
    assert_eq!(reg.accounts, vec![acc("Main", 10)]);
}

#[test]
fn broken_file_is_reported_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("comptes.toml");
    std::fs::write(&path, "pas du toml [[").unwrap();
    let err = Registry::load(&path).unwrap_err().to_string();
    assert!(err.contains("comptes.toml"), "{err}");
    assert!(err.contains("Corrige ou supprime"), "{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "pas du toml [[");
}

#[test]
fn accounts_path_ends_with_riotdroid_comptes() {
    if let Some(p) = riotdroid::accounts::accounts_path() {
        assert!(p.ends_with("RiotDroid/comptes.toml") || p.ends_with("RiotDroid\\comptes.toml"));
    }
}

#[test]
fn save_replaces_previous_file_even_when_empty() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("comptes.toml");
    let mut reg = Registry::default();
    reg.add(acc("Main", 10)).unwrap();
    reg.save(&path).unwrap();
    reg.remove("Main");
    reg.save(&path).unwrap();
    assert!(Registry::load(&path).unwrap().accounts.is_empty());
}
