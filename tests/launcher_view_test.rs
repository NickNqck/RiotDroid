//! Dessin de la fenêtre des comptes, sans écran : clics, saisie et textes.

use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::{Harness, HarnessBuilder};
use riotdroid::accounts::{validate_name, Account, Registry};
use riotdroid::camera_install::InstallState;
use riotdroid::launcher::model::{Available, Event, Facts, Model, Request, Screen};
use riotdroid::launcher::view;
use riotdroid::state::{Phase, State};
use riotdroid::update::Version;

const ADD: &str = "+ Ajouter un compte";
const INSTALL: &str = "Installer Riot Mobile…";

struct App {
    model: Model,
    events: Vec<Event>,
}

fn facts(names: &[&str]) -> Facts {
    Facts {
        accounts: Ok(Registry {
            accounts: names
                .iter()
                .zip(10..)
                .map(|(name, user)| Account {
                    name: name.to_string(),
                    user,
                })
                .collect(),
        }),
        needs_setup: false,
        state: None,
        camera: None,
    }
}

fn open_on(names: &[&str], account: &str) -> Facts {
    Facts {
        state: Some(State {
            phase: Phase::Open,
            account: Some(account.to_string()),
            message: None,
        }),
        ..facts(names)
    }
}

fn model() -> Model {
    Model::new(facts(&["Test", "Test2"]))
}

fn builder() -> HarnessBuilder<App> {
    Harness::builder()
        .with_size(view::MIN_SIZE)
        // Assez court pour que deux clics de suite fassent un double-clic.
        .with_step_dt(0.05)
        .with_context_setup(view::style)
}

fn build(builder: HarnessBuilder<App>, model: Model) -> Harness<'static, App> {
    builder.build_ui_state(
        |ui, app: &mut App| {
            for event in view::show(ui, &app.model) {
                app.events.push(event.clone());
                app.model.handle(event);
            }
        },
        App {
            model,
            events: Vec::new(),
        },
    )
}

fn harness(model: Model) -> Harness<'static, App> {
    build(builder(), model)
}

fn click(h: &mut Harness<'_, App>, label: &str) {
    h.get_by_label(label).click();
    h.run();
}

fn shows(h: &Harness<'_, App>, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

fn disabled(h: &Harness<'_, App>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

fn type_in_field(h: &mut Harness<'_, App>, text: &str) {
    h.get_by_role(Role::TextInput).type_text(text);
    h.run();
}

/// Le texte est entièrement dans la plus petite fenêtre.
fn inside_window(h: &Harness<'_, App>, label: &str) -> bool {
    let [width, height] = view::MIN_SIZE;
    let rect = h.get_by_label(label).rect();
    rect.min.x >= 0.0 && rect.min.y >= 0.0 && rect.max.x <= width && rect.max.y <= height
}

#[test]
fn click_on_open_returns_its_account() {
    let mut h = harness(model());
    click(&mut h, "Ouvrir Test2");
    assert_eq!(h.state().events, [Event::Open("Test2".into())]);
}

#[test]
fn double_click_on_the_row_opens() {
    let mut h = harness(model());
    h.get_by_label("Test").click();
    h.get_by_label("Test").click();
    h.run();
    assert_eq!(h.state().events, [Event::Open("Test".into())]);
}

#[test]
fn open_account_shows_afficher() {
    let mut h = harness(Model::new(open_on(&["Test", "Test2"], "Test")));
    assert!(shows(&h, "Ouvert"));
    assert!(shows(&h, "Afficher Test"));
    assert!(!shows(&h, "Ouvrir Test"));
    assert!(shows(&h, "Ouvrir Test2"));
    click(&mut h, "Afficher Test");
    assert_eq!(h.state().events, [Event::Open("Test".into())]);
}

#[test]
fn menu_offers_removal() {
    let mut h = harness(model());
    assert!(!shows(&h, "Supprimer"));
    click(&mut h, "Menu de Test");
    click(&mut h, "Supprimer");
    assert_eq!(h.state().events, [Event::StartRemoving("Test".into())]);
}

#[test]
fn adding_types_and_confirms_with_enter() {
    let mut h = harness(model());
    click(&mut h, ADD);
    // Le champ a le focus dès son ouverture.
    assert!(h.get_by_role(Role::TextInput).is_focused());
    type_in_field(&mut h, "Test3");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(
        h.state().events,
        [
            Event::StartAdding,
            Event::NameEdited("Test3".into()),
            Event::ConfirmAdd
        ]
    );
    assert_eq!(h.state().model.screen, Screen::List);

    let mut h = harness(model());
    click(&mut h, ADD);
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().events, [Event::StartAdding, Event::Cancel]);
}

#[test]
fn bad_name_shows_its_error() {
    let mut model = model();
    model.handle(Event::StartAdding);
    model.handle(Event::NameEdited("a/b".into()));
    let mut h = harness(model);
    let error = validate_name("a/b").unwrap_err().to_string();
    assert!(shows(&h, &error));
    assert!(disabled(&h, "Créer et ouvrir"));
    // Entrée ne fait rien de ce nom, et la saisie peut continuer.
    h.key_press(Key::Enter);
    h.run();
    assert!(matches!(h.state().model.screen, Screen::Adding(_)));
    assert!(h.get_by_role(Role::TextInput).is_focused());
}

#[test]
fn removal_button_waits_for_the_name() {
    let mut model = model();
    model.handle(Event::StartRemoving("Test".into()));
    let mut h = harness(model);
    type_in_field(&mut h, "test");
    assert!(disabled(&h, "Supprimer"));
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run();
    type_in_field(&mut h, "Test");
    assert!(!disabled(&h, "Supprimer"));
    click(&mut h, "Supprimer");
    assert_eq!(h.state().events.last(), Some(&Event::ConfirmRemove));
}

#[test]
fn removal_states_what_is_lost() {
    let mut model = model();
    model.handle(Event::StartRemoving("Test".into()));
    let mut h = harness(model);
    assert!(shows(
        &h,
        "Supprimer « Test » et toutes ses données ? C'est définitif."
    ));
    assert!(shows(&h, "Retape son nom pour confirmer."));
    assert!(!shows(&h, "Ouvrir Test"));
    click(&mut h, "Annuler");
    assert_eq!(h.state().events, [Event::Cancel]);
}

#[test]
fn setup_screen_replaces_the_list() {
    let mut h = harness(Model::new(Facts {
        needs_setup: true,
        ..facts(&["Test"])
    }));
    assert!(h.query_by_label_contains("Ouvrir ").is_none());
    assert!(disabled(&h, INSTALL));
    click(&mut h, "Préparer Android");
    assert_eq!(h.state().events, [Event::Setup]);
}

#[test]
fn unreadable_accounts_are_an_error() {
    let error = "comptes.toml illisible (C:\\x) : erreur. Corrige ou supprime ce fichier.";
    let h = harness(Model::new(Facts {
        accounts: Err(error.to_string()),
        ..facts(&[])
    }));
    assert!(shows(&h, error));
    assert!(!shows(&h, "Aucun compte pour l'instant."));
    // Sans liste, pas d'ajout ; le bas de la fenêtre reste, inactif.
    assert!(!shows(&h, ADD));
    assert!(disabled(&h, INSTALL));
}

#[test]
fn no_account_opens_the_add_field() {
    let mut h = harness(Model::new(facts(&[])));
    assert!(shows(&h, "Aucun compte pour l'instant."));
    assert!(h.get_by_role(Role::TextInput).is_focused());
    click(&mut h, "Annuler");
    assert!(shows(&h, ADD));
}

#[test]
fn update_banner_and_quiet_line() {
    let banner = "RiotDroid 1.1.0 est disponible.";
    let current = env!("CARGO_PKG_VERSION");
    let line = format!("{current} → 1.1.0");
    let with_update = |quiet| {
        let mut model = model();
        model.update = Some(Available {
            version: Version(1, 1, 0),
            quiet,
        });
        model
    };

    let mut h = harness(with_update(false));
    assert!(shows(&h, banner));
    assert!(shows(&h, current));
    assert!(!shows(&h, &line));
    click(&mut h, "Mettre à jour");
    click(&mut h, "Plus tard");
    assert_eq!(h.state().events, [Event::Update, Event::Later]);
    assert!(!shows(&h, banner));

    let mut h = harness(with_update(true));
    assert!(!shows(&h, banner));
    assert!(!shows(&h, "Plus tard"));
    click(&mut h, &line);
    assert_eq!(h.state().events, [Event::Update]);
}

#[test]
fn blocked_action_says_why() {
    let reason = "Ferme d'abord Riot Mobile.";
    let mut h = harness(Model::new(open_on(&["Test"], "Test")));
    assert!(disabled(&h, INSTALL));
    assert!(!shows(&h, reason));
    h.get_by_label(INSTALL).hover();
    h.run_steps(30);
    assert!(shows(&h, reason));
}

#[test]
fn camera_line_and_error_box() {
    for (camera, text, button) in [
        (
            InstallState::Missing,
            "La caméra (scan du QR code) n'est pas installée.",
            "Installer",
        ),
        (
            InstallState::Outdated,
            "La caméra a changé.",
            "Mettre à jour",
        ),
    ] {
        let mut h = harness(Model::new(Facts {
            camera: Some(camera),
            ..facts(&["Test"])
        }));
        assert!(shows(&h, text));
        click(&mut h, button);
        assert_eq!(h.state().events, [Event::Camera]);
    }

    let mut model = model();
    model.finished(&Request::Camera, 1, "✘ Trop long.\nDétail.");
    let mut h = harness(model);
    assert!(shows(&h, "Trop long.\nDétail."));
    click(&mut h, "OK");
    assert_eq!(h.state().events, [Event::DismissNotice]);
}

#[test]
fn busy_work_is_announced() {
    let mut model = model();
    model.started(Request::InstallApp);
    let h = harness(model);
    assert!(shows(&h, "Installation de Riot Mobile… (quelques minutes)"));
    assert!(disabled(&h, "Ouvrir Test"));
    assert!(disabled(&h, ADD));
}

#[test]
fn fifteen_long_names_stay_reachable() {
    // 32 lettres, le maximum, toutes différentes d'un compte à l'autre.
    let names: Vec<String> = (1..=15)
        .map(|i| format!("{}{i:02}", "W".repeat(30)))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut model = Model::new(facts(&names));
    // Tout ce qui est fixe à la fois : le pire pour la place de la liste.
    model.update = Some(Available {
        version: Version(1, 1, 0),
        quiet: false,
    });
    model.facts.camera = Some(InstallState::Missing);
    let output = format!("✘ Une longue erreur.\n{}", "Détail.\n".repeat(20));
    model.finished(&Request::Camera, 1, &output);
    let mut h = harness(model);

    let [width, _] = view::MIN_SIZE;
    for name in &names {
        let rect = h.get_by_label(&format!("Ouvrir {name}")).rect();
        assert!(rect.min.x >= 0.0 && rect.max.x <= width, "{name} : {rect}");
    }
    for fixed in [ADD, INSTALL, "Plus tard", "OK", "Installer"] {
        assert!(inside_window(&h, fixed), "{fixed}");
    }
    assert_above_footer(&h, ADD);

    let last = format!("Ouvrir {}", names[14]);
    assert!(!inside_window(&h, &last));
    h.get_by_label(&last).scroll_to_me();
    h.run();
    assert!(inside_window(&h, &last));
    click(&mut h, &last);
    assert_eq!(h.state().events, [Event::Open(names[14].to_string())]);
    assert!(inside_window(&h, ADD));

    // Le champ d'ajout prend sa place sous la liste, sans sortir de la fenêtre.
    click(&mut h, "OK");
    click(&mut h, ADD);
    for fixed in ["Nom du compte", "Créer et ouvrir", "Annuler", INSTALL] {
        assert!(inside_window(&h, fixed), "{fixed}");
    }
}

/// Quinze comptes et tout ce qui est fixe à la fois, avec une erreur de cinq lignes.
fn worst_case() -> (Model, Vec<String>) {
    let names: Vec<String> = (1..=15)
        .map(|i| format!("{}{i:02}", "W".repeat(30)))
        .collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut model = Model::new(facts(&refs));
    model.update = Some(Available {
        version: Version(1, 1, 0),
        quiet: false,
    });
    model.facts.camera = Some(InstallState::Missing);
    let output = format!("✘ Une longue erreur.\n{}", "Détail.\n".repeat(4));
    model.finished(&Request::Camera, 1, &output);
    (model, names)
}

/// Le texte est entièrement visible entre l'encadré d'erreur et le bas fixe de
/// la fenêtre (caméra et pied) : ni recouvert, ni coupé.
fn assert_above_footer(h: &Harness<'_, App>, label: &str) {
    let rect = h.get_by_label(label).rect();
    let top = h.get_by_label("OK").rect().max.y;
    let bottom = h
        .get_by_label("La caméra (scan du QR code) n'est pas installée.")
        .rect()
        .min
        .y
        // La marge du haut du bas fixe : ce qui y passe est coupé.
        - 6.0;
    assert!(
        rect.min.y >= top && rect.max.y <= bottom,
        "{label} : {rect}, place libre de {top} à {bottom}"
    );
}

#[test]
fn add_form_stays_whole_in_the_worst_case() {
    let (model, names) = worst_case();
    let invalid = validate_name("a/b").unwrap_err().to_string();
    let taken = format!("Le compte « {} » existe déjà.", names[0]);
    for (name, error) in [("a/b", &invalid), (names[0].as_str(), &taken)] {
        let (model_again, _) = worst_case();
        let mut h = harness(model_again);
        click(&mut h, ADD);
        type_in_field(&mut h, name);
        for label in [error.as_str(), "Créer et ouvrir", "Annuler"] {
            assert_above_footer(&h, label);
        }
        // La saisie continue : l'erreur n'a pas fait perdre le focus.
        assert!(h.get_by_role(Role::TextInput).is_focused());
        click(&mut h, "Annuler");
        assert_eq!(h.state().model.screen, Screen::List);
    }
    // Écran déjà ouvert avant le premier dessin.
    let mut model = model;
    model.handle(Event::StartAdding);
    model.handle(Event::NameEdited("a/b".into()));
    let h = harness(model);
    for label in [invalid.as_str(), "Créer et ouvrir", "Annuler"] {
        assert_above_footer(&h, label);
    }
}

#[test]
fn removal_stays_whole_in_the_worst_case() {
    for index in [0, 7, 14] {
        let (mut model, names) = worst_case();
        model.handle(Event::StartRemoving(names[index].clone()));
        let mut h = harness(model);
        let question = format!(
            "Supprimer « {} » et toutes ses données ? C'est définitif.",
            names[index]
        );
        for label in [question.as_str(), "Supprimer", "Annuler"] {
            assert_above_footer(&h, label);
        }
        click(&mut h, "Annuler");
        assert_eq!(h.state().events, [Event::Cancel]);
    }
}

#[test]
fn foreign_letters_do_not_crash() {
    // Les polices d'egui n'ont pas ces signes : des carrés, pas de panique.
    let h = build(
        builder().allow_missing_glyphs(),
        Model::new(facts(&["漢字", "Élodie"])),
    );
    assert!(shows(&h, "Ouvrir 漢字"));
    assert!(shows(&h, "Ouvrir Élodie"));
}
