//! Dessin de la fenêtre des comptes, sans écran : clics, saisie et textes.

use egui::accesskit::{Role, Toggled};
use egui::{Key, Modifiers};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::{Harness, HarnessBuilder};
use riotdroid::accounts::{validate_name, Account, Registry};
use riotdroid::app::NOT_INSTALLED;
use riotdroid::camera_install::InstallState;
use riotdroid::config::Config;
use riotdroid::launcher::model::{Available, Event, Facts, Model, Request, Screen};
use riotdroid::launcher::view;
use riotdroid::settings::Settings;
use riotdroid::state::{Phase, State};
use riotdroid::update::Version;

const ADD: &str = "Ajouter un compte";
const INSTALL: &str = "Installer Riot Mobile…";

struct App {
    model: Model,
    events: Vec<Event>,
}

fn facts(names: &[&str]) -> Facts {
    Facts {
        config: Ok(Config::default()),
        accounts: Ok(Registry {
            accounts: names
                .iter()
                .zip(10..)
                .map(|(name, user)| Account::new(name.to_string(), user))
                .collect(),
        }),
        needs_setup: false,
        state: None,
        camera: None,
        app: None,
    }
}

fn open_on(names: &[&str], account: &str) -> Facts {
    Facts {
        config: Ok(Config::default()),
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

/// Ouvre « Réglages » sans compter ce clic parmi les événements.
fn open_settings(h: &mut Harness<'_, App>) {
    click(h, SETTINGS);
    h.state_mut().events.clear();
}

/// Assez haute pour que tout « Réglages » soit visible, sans défiler.
const TALL: [f32; 2] = [420.0, 1500.0];

fn type_in_field(h: &mut Harness<'_, App>, text: &str) {
    h.get_by_role(Role::TextInput).type_text(text);
    h.run();
}

/// Le texte est entièrement dans la plus petite fenêtre.
fn inside_window(h: &Harness<'_, App>, label: &str) -> bool {
    inside(h, label, view::MIN_SIZE)
}

fn inside(h: &Harness<'_, App>, label: &str, [width, height]: [f32; 2]) -> bool {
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
    assert!(shows(&h, "Retape son nom pour confirmer"));
    assert!(!shows(&h, "Ouvrir Test"));
    click(&mut h, "Annuler");
    assert_eq!(h.state().events, [Event::Cancel]);
}

#[test]
fn setup_screen_replaces_the_list() {
    let mut h = harness(Model::new(Facts {
        config: Ok(Config::default()),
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
        config: Ok(Config::default()),
        accounts: Err(error.to_string()),
        ..facts(&[])
    }));
    assert!(shows(&h, error));
    assert!(!shows(&h, "Aucun compte pour l'instant"));
    // Sans liste, pas d'ajout ; le bas de la fenêtre reste, inactif.
    assert!(!shows(&h, ADD));
    assert!(disabled(&h, INSTALL));
}

#[test]
fn no_account_opens_the_add_field() {
    let mut h = harness(Model::new(facts(&[])));
    assert!(shows(&h, "Aucun compte pour l'instant"));
    assert!(h.get_by_role(Role::TextInput).is_focused());
    click(&mut h, "Annuler");
    assert!(shows(&h, ADD));
}

#[test]
fn update_banner_and_quiet_line() {
    let banner = "RiotDroid 1.1.0 est disponible";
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
            "La caméra (scan du QR code) n'est pas installée",
            "Installer",
        ),
        (
            InstallState::Outdated,
            "La caméra a changé",
            "Mettre à jour",
        ),
    ] {
        let mut h = harness(Model::new(Facts {
            config: Ok(Config::default()),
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
        .get_by_label("La caméra (scan du QR code) n'est pas installée")
        .rect()
        .min
        .y
        // La marge du haut du bas fixe : ce qui y passe est coupé.
        - 4.0;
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

const HELP: &str = "Où le trouver ?";
const MISSING: &str = "Il manque Riot Mobile";
const EXPLAIN: &str = "Télécharge son fichier (.apk, .xapk ou .apkm), puis installe-le ici.";
/// La taille d'ouverture et la plus petite.
const SIZES: [[f32; 2]; 2] = [view::SIZE, view::MIN_SIZE];

fn app_model(names: &[&str], app: Option<bool>) -> Model {
    Model::new(Facts {
        config: Ok(Config::default()),
        app,
        ..facts(names)
    })
}

fn sized(size: [f32; 2], model: Model) -> Harness<'static, App> {
    build(builder().with_size(size), model)
}

fn one(h: &Harness<'_, App>, label: &str) -> bool {
    h.query_all_by_label(label).count() == 1
}

#[test]
fn missing_app_is_put_forward() {
    for size in SIZES {
        let mut h = sized(size, app_model(&["Test"], Some(false)));
        let title = h.get_by_label("Comptes").rect();
        for label in [MISSING, EXPLAIN, INSTALL, HELP] {
            assert!(one(&h, label), "{label}");
            let rect = h.get_by_label(label).rect();
            assert!(rect.max.y <= title.min.y, "{label} : {rect} sous {title}");
            assert!(rect.min.y >= 0.0 && rect.max.x <= size[0], "{label}");
        }
        click(&mut h, INSTALL);
        click(&mut h, HELP);
        assert_eq!(h.state().events, [Event::InstallApp, Event::ShowHelp]);
    }
}

#[test]
fn missing_app_without_account_shows_box_and_field() {
    for size in SIZES {
        let h = sized(size, app_model(&[], None));
        assert!(one(&h, MISSING));
        assert!(one(&h, INSTALL));
        assert!(h.get_by_role(Role::TextInput).is_focused());
    }
}

#[test]
fn notice_has_no_second_install_button() {
    for size in SIZES {
        let mut model = app_model(&["Test"], Some(false));
        model.finished(&Request::Camera, 1, &format!("✘ {NOT_INSTALLED}"));
        let h = sized(size, model);
        assert!(shows(&h, "Riot Mobile n'est pas encore installé."));
        assert!(one(&h, INSTALL));
        assert!(one(&h, "OK"));
    }
}

#[test]
fn installed_app_keeps_the_button_at_the_bottom() {
    for size in SIZES {
        let mut h = sized(size, app_model(&["Test"], Some(true)));
        assert!(!shows(&h, MISSING));
        let add = h.get_by_label(ADD).rect();
        for label in [INSTALL, HELP] {
            assert!(one(&h, label), "{label}");
            assert!(h.get_by_label(label).rect().min.y > add.max.y, "{label}");
        }
        click(&mut h, HELP);
        assert_eq!(h.state().events, [Event::ShowHelp]);
    }
}

#[test]
fn help_is_whole_and_reachable() {
    let texts = [
        "Riot Mobile n'est pas fourni avec RiotDroid. On le trouve par exemple sur APKMirror.",
        "1. Ouvre la page et choisis la version la plus récente.",
        "2. Télécharge le fichier « APK » ou « BUNDLE ».",
        "3. Reviens ici et clique sur « Installer Riot Mobile… ».",
        "Riot Mobile appartient à Riot Games et APKMirror est un site indépendant. RiotDroid \
         n'est lié ni à l'un ni à l'autre, ne vérifie pas ce fichier et n'est pas responsable \
         de ce qu'il contient ni de ses conséquences.",
    ];
    let buttons = [
        ("Ouvrir APKMirror", Event::OpenSite),
        (INSTALL, Event::InstallApp),
        ("Retour", Event::Cancel),
    ];
    let cases = SIZES
        .into_iter()
        .flat_map(|size| [(size, Some(false)), (size, Some(true))]);
    for (size, app) in cases {
        for (button, event) in &buttons {
            let mut model = app_model(&["Test"], app);
            model.handle(Event::ShowHelp);
            let mut h = sized(size, model);
            assert!(!shows(&h, "Comptes"));
            assert!(!shows(&h, MISSING));
            for text in texts {
                h.get_by_label(text).scroll_to_me();
                h.run();
                assert!(inside(&h, text, size), "{size:?} {text}");
            }
            h.get_by_label(button).scroll_to_me();
            h.run();
            assert!(inside(&h, button, size), "{size:?} {button}");
            click(&mut h, button);
            assert_eq!(h.state().events, std::slice::from_ref(event));
        }
    }
    let mut model = app_model(&["Test"], Some(true));
    model.handle(Event::ShowHelp);
    let mut h = harness(model);
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().events, [Event::Cancel]);
    assert_eq!(h.state().model.screen, Screen::List);
}

#[test]
fn bottom_buttons_do_not_overlap() {
    let line = format!("{} → 1.1.0", env!("CARGO_PKG_VERSION"));
    let mut model = app_model(&["Test"], Some(true));
    model.update = Some(Available {
        version: Version(1, 1, 0),
        quiet: true,
    });
    let h = harness(model);
    let labels = [INSTALL, HELP, "Réglages", line.as_str()];
    for (i, label) in labels.iter().enumerate() {
        assert!(inside_window(&h, label), "{label}");
        for other in &labels[i + 1..] {
            let (a, b) = (h.get_by_label(label).rect(), h.get_by_label(other).rect());
            assert!(!a.intersect(b).is_positive(), "{label} {a} / {other} {b}");
        }
    }
}

/// L'encadré en plus du pire cas : il prend de la place, mais tout reste
/// atteignable.
#[test]
fn worst_case_with_the_missing_app_stays_usable() {
    let (mut model, _) = worst_case();
    model.facts.app = Some(false);
    let mut h = harness(model);
    assert!(one(&h, MISSING));
    assert!(one(&h, INSTALL));
    h.get_by_label(ADD).scroll_to_me();
    h.run();
    assert_above_footer(&h, ADD);
    click(&mut h, ADD);
    for label in ["Nom du compte", "Créer et ouvrir", "Annuler"] {
        assert_above_footer(&h, label);
    }
}

const SETTINGS: &str = "Réglages";
const ANIMATIONS: &str = "Animations";
const PRELOAD: &str = "Préparer Android à l'avance";

fn checked(h: &Harness<'_, App>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().toggled() == Some(Toggled::True)
}

#[test]
fn settings_show_both_boxes_in_their_state() {
    for size in SIZES {
        for (animations, preload) in [(true, true), (false, true), (true, false)] {
            let mut model = app_model(&["Test"], Some(true));
            model.settings = Settings {
                animations,
                preload,
            };
            let mut h = sized(size, model);
            assert!(!shows(&h, ANIMATIONS));
            click(&mut h, SETTINGS);
            assert_eq!(checked(&h, ANIMATIONS), animations);
            assert_eq!(checked(&h, PRELOAD), preload);
            for label in [ANIMATIONS, PRELOAD, "Retour"] {
                assert!(inside(&h, label, size), "{size:?} {label}");
            }
        }
    }
}

#[test]
fn settings_stay_open_while_boxes_are_clicked() {
    let mut h = harness(model());
    open_settings(&mut h);
    click(&mut h, ANIMATIONS);
    assert!(!checked(&h, ANIMATIONS));
    click(&mut h, PRELOAD);
    assert!(!checked(&h, PRELOAD));
    assert_eq!(
        h.state().events,
        [Event::Animations(false), Event::Preload(false)]
    );
    h.key_press(Key::Escape);
    h.run();
    // Échap quitte « Réglages » : c'est un retour, pas une case.
    assert_eq!(h.state().events.last(), Some(&Event::Cancel));
    assert!(!shows(&h, ANIMATIONS));
}

#[test]
fn settings_stay_active_during_work_and_with_an_open_account() {
    let mut working = model();
    working.started(Request::InstallApp);
    for model in [working, Model::new(open_on(&["Test"], "Test"))] {
        let mut h = harness(model);
        assert!(!disabled(&h, SETTINGS));
        click(&mut h, SETTINGS);
        assert!(!disabled(&h, ANIMATIONS));
        assert!(!disabled(&h, PRELOAD));
    }
}

const UNINSTALL: &str = "Désinstaller RiotDroid…";
const UPDATES: &str = "Chercher une mise à jour";

fn installed(facts: Facts) -> Model {
    let mut model = Model::new(facts);
    model.installed = true;
    model
}

#[test]
fn updates_and_uninstall_need_an_installed_copy() {
    for size in SIZES {
        let mut h = sized(size, model());
        click(&mut h, SETTINGS);
        assert!(shows(&h, PRELOAD) && !shows(&h, UNINSTALL) && !shows(&h, UPDATES));

        let mut h = sized(size, installed(facts(&["Test"])));
        click(&mut h, SETTINGS);
        assert!(shows(&h, UNINSTALL) && shows(&h, UPDATES));
    }
}

#[test]
fn uninstall_click_asks_the_window() {
    let mut h = sized(TALL, installed(facts(&["Test"])));
    open_settings(&mut h);
    click(&mut h, UNINSTALL);
    assert_eq!(h.state().events, [Event::Uninstall]);
}

#[test]
fn uninstall_is_greyed_while_an_account_is_open() {
    let mut h = harness(installed(open_on(&["Test"], "Test")));
    click(&mut h, SETTINGS);
    assert!(disabled(&h, UNINSTALL));
}

#[test]
fn uninstall_stays_reachable_without_android_or_accounts() {
    let without_android = Facts {
        config: Ok(Config::default()),
        needs_setup: true,
        ..facts(&["Test"])
    };
    let unreadable = Facts {
        config: Ok(Config::default()),
        accounts: Err("illisible".into()),
        ..facts(&[])
    };
    for facts in [without_android, unreadable] {
        let mut h = harness(installed(facts));
        click(&mut h, SETTINGS);
        assert!(!disabled(&h, UNINSTALL));
    }
}

#[test]
fn each_control_sends_its_event() {
    let mut h = sized(TALL, model());
    open_settings(&mut h);
    let camera = Config::default().camera;
    click(&mut h, "Utiliser la caméra");
    click(&mut h, "Remettre l'image à l'endroit");
    click(&mut h, "Vérifier l'ordinateur");
    click(&mut h, "Éteindre Android");
    assert_eq!(
        h.state().events,
        [
            Event::Change(riotdroid::config_edit::Change::Camera(!camera)),
            Event::Change(riotdroid::config_edit::Change::FlipFrames(
                !Config::default().flip_frames
            )),
            Event::Doctor,
            Event::Stop,
        ]
    );
}

#[test]
fn custom_gpu_is_kept_in_the_list() {
    let cfg = Config {
        gpu: "angle".into(),
        ..Config::default()
    };
    let facts = Facts {
        config: Ok(cfg),
        ..facts(&["Test"])
    };
    let mut h = harness(Model::new(facts));
    click(&mut h, SETTINGS);
    assert!(shows(&h, "Valeur du fichier : angle"));
}

#[test]
fn advanced_error_is_under_its_field_and_blocks_saving() {
    let mut model = model();
    model.advanced = riotdroid::config_edit::Advanced::from_config(&Config::default());
    model.advanced.console_port = "5555".into();
    let mut h = sized(TALL, model);
    click(&mut h, SETTINGS);
    click(&mut h, "Avancé");
    assert!(shows(&h, "Un nombre pair de 5554 à 5682."));
    assert!(disabled(&h, "Enregistrer"));
}

#[test]
fn advanced_error_is_right_under_its_field() {
    let mut model = model();
    model.advanced = riotdroid::config_edit::Advanced::from_config(&Config::default());
    model.advanced.boot_timeout = "5".into();
    let mut h = sized(TALL, model);
    click(&mut h, SETTINGS);
    click(&mut h, "Avancé");
    let field = h
        .get_by_label("Attente maximale du démarrage (secondes)")
        .rect();
    let error = h.get_by_label("De 30 à 1800 secondes.").rect();
    let next = h.get_by_label("Port de l'émulateur").rect();
    assert!(field.max.y <= error.min.y, "l'erreur est sous le champ");
    assert!(
        error.max.y <= next.min.y,
        "l'erreur est au-dessus du champ suivant"
    );
}

#[test]
fn restart_button_only_with_a_pending_restart_change() {
    let mut model = Model::new(open_on(&["Test"], "Test"));
    model.handle(Event::ShowSettings);
    let mut h = sized(TALL, model);
    assert!(!shows(&h, "Redémarrer Android maintenant"));
    click(&mut h, "Avancé");
    h.state_mut()
        .model
        .handle(Event::Change(riotdroid::config_edit::Change::Gpu(
            "swiftshader_indirect".into(),
        )));
    h.run();
    assert!(shows(&h, "Redémarrer Android maintenant"));
    assert!(shows(
        &h,
        "Ces changements s'appliqueront au prochain démarrage de Riot Mobile."
    ));
}

#[test]
fn account_menu_offers_rename_and_shortcut() {
    let mut h = harness(model());
    click(&mut h, "Menu de Test");
    for label in ["Renommer", "Créer un raccourci", "Supprimer"] {
        assert!(shows(&h, label), "{label}");
    }
    click(&mut h, "Renommer");
    assert_eq!(h.state().events, [Event::StartRenaming("Test".into())]);
}

#[test]
fn rename_refuses_a_name_already_taken() {
    let mut model = model();
    model.handle(Event::StartRenaming("Test".into()));
    let mut h = harness(model);
    type_in_field(&mut h, "2");
    assert!(shows(&h, "Le compte « Test2 » existe déjà."));
    assert!(disabled(&h, "Renommer"));
}

#[test]
fn broken_config_shows_the_repair_button() {
    let facts = Facts {
        config: Err("config.toml illisible".into()),
        ..facts(&["Test"])
    };
    let mut h = harness(Model::new(facts));
    click(&mut h, SETTINGS);
    assert!(shows(&h, "Remettre les réglages d'origine"));
    assert!(!shows(&h, "Utiliser la caméra"));
}

#[test]
fn report_scrolls_and_returns() {
    let mut model = model();
    model.started(Request::Doctor);
    model.finished(&Request::Doctor, 0, "Java : OK\nAndroid : OK");
    let mut h = harness(model);
    assert!(shows(&h, "Retour") && !shows(&h, "Éteindre Android"));
    click(&mut h, "Retour");
    assert!(shows(&h, "Éteindre Android"));
}

#[test]
fn android_text_fits_above_the_bottom_buttons() {
    for (phase, text) in [
        (Phase::Warming, "Android se prépare…"),
        (Phase::Ready, "Android est prêt"),
    ] {
        let mut h = harness(Model::new(Facts {
            config: Ok(Config::default()),
            state: Some(State {
                phase,
                account: None,
                message: None,
            }),
            camera: Some(InstallState::Missing),
            ..facts(&["Test", "Test2", "Test3"])
        }));
        h.run();
        let camera = h
            .get_by_label("La caméra (scan du QR code) n'est pas installée")
            .rect();
        let line = h.get_by_label(text).rect();
        let button = h.get_by_label(INSTALL).rect();
        assert!(camera.max.y <= line.min.y, "{camera} {line}");
        assert!(line.max.y <= button.min.y, "{line} {button}");
        for label in [text, INSTALL, "Réglages", ADD, "Ouvrir Test", "Installer"] {
            assert!(inside_window(&h, label), "{label}");
        }
        // Android à l'avance ne grise rien.
        for label in [INSTALL, "Installer", "Ouvrir Test"] {
            assert!(!disabled(&h, label), "{label}");
        }
        let add = h.get_by_label(ADD).rect();
        assert!(add.max.y <= camera.min.y, "{add} {camera}");
    }
    let h = harness(model());
    assert!(!shows(&h, "Android se prépare…") && !shows(&h, "Android est prêt"));
}

#[test]
fn android_text_leaves_the_worst_case_usable() {
    let (mut model, _) = worst_case();
    model.facts.state = Some(State {
        phase: Phase::Warming,
        account: None,
        message: None,
    });
    let mut h = harness(model);
    for label in ["Android se prépare…", INSTALL, "Installer", "OK"] {
        assert!(inside_window(&h, label), "{label}");
    }
    h.get_by_label(ADD).scroll_to_me();
    h.run();
    assert_above_footer(&h, ADD);
    click(&mut h, ADD);
    for label in ["Nom du compte", "Créer et ouvrir", "Annuler"] {
        assert_above_footer(&h, label);
    }
}

#[test]
fn settings_show_the_hibernation_box() {
    let mut model = Model::new(open_on(&["Test"], "Test"));
    model.handle(Event::ShowSettings);
    let h = sized(TALL, model);
    assert!(shows(&h, "Mise en veille d'Android (expérimental)"));
}

#[test]
fn settings_show_a_misspelled_setting() {
    let mut f = facts(&["Test"]);
    f.config = Ok(Config {
        unknown_keys: vec!["camara_zone".into()],
        ..Config::default()
    });
    let mut model = Model::new(f);
    model.handle(Event::ShowSettings);
    let h = sized(TALL, model);
    assert!(shows(
        &h,
        &riotdroid::config::unknown_key_text("camara_zone")
    ));
}

#[test]
fn a_field_stands_out_from_what_is_behind_it() {
    let h = harness(model());
    let visuals = h.ctx.global_style().visuals.clone();
    let field = visuals.text_edit_bg_color();
    assert_ne!(field, visuals.panel_fill);
    assert_ne!(field, visuals.window_fill);
}

#[test]
fn the_open_account_is_a_larger_card_in_its_own_place() {
    for size in SIZES {
        let h = sized(
            size,
            Model::new(open_on(&["Avant", "Test", "W".repeat(32).as_str()], "Test")),
        );
        let top = |label: &str| h.get_by_label(label).rect().center().y;
        let before = top("Afficher Test") - top("Ouvrir Avant");
        let after = top(&format!("Ouvrir {}", "W".repeat(32))) - top("Afficher Test");
        // Deux lignes simples sont à 56 l'une de l'autre.
        assert!(before > 70.0 && after > 70.0, "{before} {after}");
        // Le nom et son état sont l'un sous l'autre.
        assert!(h.get_by_label("Test").rect().max.y <= h.get_by_label("Ouvert").rect().min.y + 1.0);
        assert!(inside(&h, "Afficher Test", size));
    }
}

/// « Réglages » sur un PC de 16 processeurs et 32 Go.
fn resources(coeurs: u32, memoire: u32) -> Harness<'static, App> {
    let mut f = facts(&["Test"]);
    f.config = Ok(Config {
        coeurs,
        memoire,
        ..Config::default()
    });
    let mut model = Model::new(f);
    model.pc = riotdroid::pc::Pc {
        cores: 16,
        ram_gb: Some(32),
    };
    model.handle(Event::ShowSettings);
    sized(TALL, model)
}

#[test]
fn cores_and_memory_are_chosen_in_the_settings() {
    use riotdroid::config_edit::Change;
    let mut h = resources(0, 0);
    let cores = h.get_by_label("Cœurs");
    assert_eq!(
        cores.accesskit_node().value().as_deref(),
        Some("Automatique (6)")
    );
    let memory = h.get_by_label("Mémoire");
    assert_eq!(
        memory.accesskit_node().value().as_deref(),
        Some("Automatique (4 Go)")
    );

    h.get_by_label("Cœurs").click();
    h.run();
    h.get_by_label("8").click();
    h.run();
    h.get_by_label("Mémoire").click();
    h.run();
    h.get_by_label("6 Go").click();
    h.run();
    assert_eq!(
        h.state().events,
        [
            Event::Change(Change::Cores(8)),
            Event::Change(Change::Memory(6))
        ]
    );
}

#[test]
fn a_value_written_by_hand_is_shown() {
    use riotdroid::config_edit::Change;
    let mut h = resources(10, 5);
    assert_eq!(
        h.get_by_label("Cœurs").accesskit_node().value().as_deref(),
        Some("10")
    );
    assert_eq!(
        h.get_by_label("Mémoire")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("5 Go")
    );
    // Et on peut revenir à l'automatique.
    h.get_by_label("Cœurs").click();
    h.run();
    h.get_by_label("Automatique (6)").click();
    h.run();
    assert_eq!(h.state().events, [Event::Change(Change::Cores(0))]);
}
