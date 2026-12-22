use riotdroid::accounts::{validate_name, Account, Registry};
use riotdroid::menu::{choose, resolve, select_named, select_new, Selection};
use std::io::Cursor;

fn reg(names: &[&str]) -> Registry {
    let mut r = Registry::default();
    for (i, n) in names.iter().enumerate() {
        r.add(Account {
            name: n.to_string(),
            user: 10 + i as u32,
        })
        .unwrap();
    }
    r
}

fn run(r: &Registry, input: &str) -> (anyhow::Result<Selection>, String) {
    let mut inp = Cursor::new(input.as_bytes().to_vec());
    let mut out = Vec::new();
    let res = choose(r, &mut inp, &mut out);
    (res, String::from_utf8(out).unwrap())
}

#[test]
fn menu_picks_by_number_and_retries() {
    let r = reg(&["Main", "Mon Smurf"]);
    let (res, out) = run(&r, "9\n2\n");
    match res.unwrap() {
        Selection::Existing(a) => assert_eq!(a.name, "Mon Smurf"),
        Selection::New(n) => panic!("New({n})"),
    }
    assert!(out.contains("Comptes RiotDroid :"), "{out}");
    assert!(out.contains("  1. Main"), "{out}");
    assert!(out.contains("  2. Mon Smurf"), "{out}");
    assert!(out.contains("  a. Ajouter un compte"), "{out}");
    assert!(out.contains("Ton choix :"), "{out}");
    assert!(out.contains("Choix invalide."), "{out}");
}

#[test]
fn menu_adds_with_valid_new_name() {
    let r = reg(&["Main"]);
    let (res, out) = run(&r, "a\nMain\nbad/name\nSmurf\n");
    match res.unwrap() {
        Selection::New(n) => assert_eq!(n, "Smurf"),
        Selection::Existing(a) => panic!("Existing({})", a.name),
    }
    assert!(out.contains("Nom du compte :"), "{out}");
    assert!(out.contains("existe déjà"), "{out}");
}

#[test]
fn menu_accepts_uppercase_a() {
    let r = reg(&["Main"]);
    let (res, _) = run(&r, "A\nÉlise\n");
    assert!(matches!(res.unwrap(), Selection::New(n) if n == "Élise"));
}

#[test]
fn empty_registry_asks_first_name() {
    let (res, out) = run(&Registry::default(), "Main\n");
    assert!(matches!(res.unwrap(), Selection::New(n) if n == "Main"));
    assert!(
        out.contains("Aucun compte. Nom du premier compte :"),
        "{out}"
    );
}

#[test]
fn windows_line_endings_are_accepted() {
    let r = reg(&["Main"]);
    let (res, _) = run(&r, "1\r\n");
    assert!(matches!(res.unwrap(), Selection::Existing(a) if a.name == "Main"));
}

#[test]
fn closed_input_is_an_error() {
    for (r, input) in [
        (reg(&["Main"]), ""),
        (reg(&["Main"]), "9\n"),
        (reg(&["Main"]), "a\nbad/name\n"),
        (Registry::default(), ""),
    ] {
        let (res, _) = run(&r, input);
        assert_eq!(res.unwrap_err().to_string(), "Aucun compte choisi.");
    }
}

#[test]
fn named_account_is_found_ignoring_case() {
    let r = reg(&["Main", "Mon Smurf"]);
    assert_eq!(
        select_named(&r, "mon smurf").unwrap(),
        Selection::Existing(Account {
            name: "Mon Smurf".to_string(),
            user: 11,
        })
    );
}

#[test]
fn unknown_named_account_lists_accounts() {
    let r = reg(&["A", "B"]);
    let err = select_named(&r, "X").unwrap_err();
    assert_eq!(err.to_string(), "Compte « X » inconnu. Comptes : A, B.");
}

#[test]
fn unknown_named_account_without_accounts() {
    let err = select_named(&Registry::default(), "X").unwrap_err();
    assert_eq!(err.to_string(), "Compte « X » inconnu. Aucun compte.");
}

#[test]
fn resolve_cases() {
    let r = reg(&["Main", "Smurf"]);
    let smurf = Selection::Existing(Account {
        name: "Smurf".to_string(),
        user: 11,
    });
    // Déjà créé (casse ignorée) : le compte du registre, quelle que soit la demande.
    assert_eq!(
        resolve(&r, &Selection::New("smurf".to_string())).unwrap(),
        smurf
    );
    let asked = Selection::Existing(Account {
        name: "SMURF".to_string(),
        user: 0,
    });
    assert_eq!(resolve(&r, &asked).unwrap(), smurf);
    let new = Selection::New("Libre".to_string());
    assert_eq!(resolve(&r, &new).unwrap(), new);
    let unknown = Selection::Existing(Account {
        name: "X".to_string(),
        user: 0,
    });
    assert_eq!(
        resolve(&r, &unknown).unwrap_err().to_string(),
        "Compte « X » inconnu. Comptes : Main, Smurf."
    );
}

#[test]
fn select_new_accepts_a_free_name() {
    let sel = select_new(&reg(&["Test"]), "Test3").unwrap();
    assert_eq!(sel, Selection::New("Test3".into()));
}

#[test]
fn select_new_refuses_a_taken_name() {
    let error = select_new(&reg(&["Test"]), "test").unwrap_err();
    assert_eq!(error.to_string(), "Le compte « test » existe déjà.");
}

#[test]
fn select_new_refuses_a_bad_name() {
    let error = select_new(&reg(&[]), "a/b").unwrap_err();
    let expected = validate_name("a/b").unwrap_err();
    assert_eq!(error.to_string(), expected.to_string());
}
