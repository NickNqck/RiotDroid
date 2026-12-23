use riotdroid::accounts::{validate_name, Account, Registry};

fn acc(name: &str, user: u32) -> Account {
    Account::new(name, user)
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

#[test]
fn save_refuses_to_overwrite_broken_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("comptes.toml");
    std::fs::write(&path, b"pas du toml [[").unwrap();
    let err = Registry::default().save(&path).unwrap_err().to_string();
    assert!(err.contains("comptes.toml illisible"), "{err}");
    assert!(err.contains("Corrige ou supprime ce fichier."), "{err}");
    assert_eq!(std::fs::read(&path).unwrap(), b"pas du toml [[");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

fn load_text(text: &str) -> anyhow::Result<Registry> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("comptes.toml");
    std::fs::write(&path, text).unwrap();
    let res = Registry::load(&path);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    res
}

#[test]
fn load_checks_each_entry() {
    let err = load_text("[[compte]]\nnom = \"Main\"\nutilisateur = 0\n")
        .unwrap_err()
        .to_string();
    assert!(err.contains("comptes.toml illisible"), "{err}");
    assert!(err.contains("utilisateur 0 n'est pas un compte"), "{err}");

    let err = load_text("[[compte]]\nnom = 'a\\b'\nutilisateur = 10\n")
        .unwrap_err()
        .to_string();
    assert!(err.contains("comptes.toml illisible"), "{err}");
    assert!(err.contains("Corrige ou supprime ce fichier."), "{err}");

    let dup = "[[compte]]\nnom = \"Main\"\nutilisateur = 10\n\n[[compte]]\nnom = \"main\"\nutilisateur = 11\n";
    let err = load_text(dup).unwrap_err().to_string();
    assert!(err.contains("comptes.toml illisible"), "{err}");
    assert!(err.contains("existe déjà"), "{err}");

    let ok = "[[compte]]\nnom = \"Mon Smurf\"\nutilisateur = 10\n\n[[compte]]\nnom = \"Élise\"\nutilisateur = 11\n";
    assert_eq!(load_text(ok).unwrap().accounts.len(), 2);
}

#[test]
fn unreadable_message_has_no_double_period() {
    let err = load_text("[[compte]]\nnom = 'a\\b'\nutilisateur = 10\n")
        .unwrap_err()
        .to_string();
    assert!(!err.contains(".."), "{err}");
}

#[test]
fn duplicate_android_user_is_refused() {
    let mut reg = Registry::default();
    reg.add(acc("Main", 10)).unwrap();
    let err = reg.add(acc("Smurf", 10)).unwrap_err().to_string();
    assert_eq!(
        err,
        "L'utilisateur Android 10 est déjà celui du compte « Main »."
    );
    assert_eq!(reg.accounts.len(), 1);
}

#[test]
fn file_with_shared_android_user_is_refused_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("comptes.toml");
    let text = "[[compte]]\nnom = \"Main\"\nutilisateur = 10\n\n[[compte]]\nnom = \"Smurf\"\nutilisateur = 10\n";
    std::fs::write(&path, text).unwrap();
    let err = Registry::load(&path).unwrap_err().to_string();
    assert!(err.contains("comptes.toml illisible"), "{err}");
    assert!(err.contains("utilisateur Android 10"), "{err}");
    assert!(Registry::default().save(&path).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
}

#[test]
fn rename_keeps_the_android_name() {
    let mut reg = Registry::default();
    reg.add(acc("Test", 10)).unwrap();
    let renamed = reg.rename("test", "Principal").unwrap();
    assert_eq!(
        (renamed.name.as_str(), renamed.user, renamed.android_name()),
        ("Principal", 10, "Test")
    );
    let again = reg.rename("Principal", "Autre").unwrap();
    assert_eq!(again.android_name(), "Test");
    let back = reg.rename("Autre", "Test").unwrap();
    assert_eq!(back.android, None);
}

#[test]
fn rename_checks_the_new_name_and_changes_nothing_on_error() {
    let mut reg = Registry::default();
    reg.add(acc("Test", 10)).unwrap();
    reg.add(acc("Test2", 11)).unwrap();
    let before = reg.clone();
    let taken = reg.rename("Test", "TEST2").unwrap_err().to_string();
    assert_eq!(taken, "Le compte « TEST2 » existe déjà.");
    assert!(reg.rename("Test", " x").is_err());
    assert_eq!(
        reg.rename("Zed", "Y").unwrap_err().to_string(),
        "Compte « Zed » inconnu."
    );
    assert_eq!(reg, before);
    // Changer seulement la casse est permis.
    assert_eq!(reg.rename("Test", "TEST").unwrap().name, "TEST");
}

#[test]
fn old_name_is_free_after_a_rename() {
    let mut reg = Registry::default();
    reg.add(acc("Test", 10)).unwrap();
    reg.rename("Test", "Principal").unwrap();
    reg.add(acc("Test", 11)).unwrap();
    assert_eq!(reg.find("Test").unwrap().user, 11);
    assert_eq!(reg.find("Principal").unwrap().user, 10);
}

#[test]
fn old_file_reads_and_saves_without_android_name() {
    let fixture = std::fs::read_to_string("tests/fixtures/comptes-1.0.0.toml").unwrap();
    let reg: Registry = toml::from_str(&fixture).unwrap();
    let text = toml::to_string(&reg).unwrap();
    assert!(!text.contains("nom_android"), "{text}");
}
