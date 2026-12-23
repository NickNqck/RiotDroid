//! Décisions de la fenêtre des comptes, sans disque ni écran.

use riotdroid::accounts::{validate_name, Account, Registry};
use riotdroid::app::NOT_INSTALLED;
use riotdroid::camera_install::InstallState;
use riotdroid::config::Config;
use riotdroid::config_edit::{Change, Field};
use riotdroid::launcher::model::{
    Available, Effect, Event, Facts, Model, Request, RowStatus, Screen, Search, SITE,
};
use riotdroid::settings::Settings;
use riotdroid::state::{Phase, State};
use riotdroid::update::Version;

const UNREADABLE: &str = "La liste des comptes est illisible.";
const BUSY: &str = "Attends la fin de l'opération en cours.";
const NO_ANDROID: &str = "Android n'est pas encore installé.";
const CLOSE_FIRST: &str = "Ferme d'abord Riot Mobile.";

fn registry(names: &[&str]) -> Registry {
    Registry {
        accounts: names
            .iter()
            .zip(10..)
            .map(|(name, user)| Account::new(name.to_string(), user))
            .collect(),
    }
}

fn facts(names: &[&str]) -> Facts {
    Facts {
        config: Ok(Config::default()),
        accounts: Ok(registry(names)),
        needs_setup: false,
        state: None,
        camera: None,
        app: None,
    }
}

fn state(phase: Phase, account: Option<&str>, message: Option<&str>) -> State {
    State {
        phase,
        account: account.map(str::to_string),
        message: message.map(str::to_string),
    }
}

fn with_state(phase: Phase, account: Option<&str>, message: Option<&str>) -> Facts {
    Facts {
        config: Ok(Config::default()),
        state: Some(state(phase, account, message)),
        ..facts(&["Test", "Test2"])
    }
}

fn model() -> Model {
    Model::new(facts(&["Test", "Test2"]))
}

fn open(name: &str) -> Request {
    Request::Open(name.to_string())
}

fn rename(account: &str, new: &str) -> Request {
    Request::Rename {
        account: account.to_string(),
        new: new.to_string(),
    }
}

fn exclusive() -> Vec<Request> {
    vec![
        Request::Remove("Test".into()),
        Request::InstallApp,
        Request::Camera,
        Request::Update,
        Request::Setup,
        Request::Uninstall,
        Request::CameraRemove,
        Request::Stop,
        rename("Test", "Principal"),
    ]
}

fn all() -> Vec<Request> {
    let mut all = exclusive();
    all.push(open("Test"));
    all.push(Request::Create("Test3".into()));
    all
}

fn notice(model: &Model) -> Option<&str> {
    model.notice.as_ref().map(|n| n.text.as_str())
}

#[test]
fn nothing_open_allows_everything() {
    let model = model();
    for request in all() {
        assert_eq!(model.blocked(&request), None, "{request:?}");
    }
}

#[test]
fn open_riot_mobile_allows_only_accounts() {
    for phase in [Phase::Starting, Phase::Opening, Phase::Open, Phase::Closing] {
        let model = Model::new(with_state(phase, Some("Test"), None));
        assert_eq!(model.blocked(&open("Test2")), None);
        assert_eq!(model.blocked(&Request::Create("Test3".into())), None);
        for request in exclusive() {
            assert_eq!(model.blocked(&request), Some(CLOSE_FIRST), "{phase:?}");
        }
    }
}

#[test]
fn launched_account_blocks_before_any_state() {
    let mut model = model();
    model.started(open("Test"));
    assert_eq!(model.blocked(&Request::InstallApp), Some(CLOSE_FIRST));
    model.finished(&open("Test"), 1, "✘ x");
    assert_eq!(model.blocked(&Request::InstallApp), None);
}

#[test]
fn exclusive_job_blocks_everything() {
    for job in exclusive() {
        let mut model = model();
        model.started(job.clone());
        for request in all() {
            assert_eq!(model.blocked(&request), Some(BUSY), "{job:?}");
        }
        assert_eq!(model.handle(Event::Open("Test".into())), None);
        model.finished(&job, 0, "");
        assert_eq!(model.blocked(&open("Test")), None);
    }
}

#[test]
fn missing_android_allows_only_setup_and_uninstall() {
    let mut model = Model::new(Facts {
        config: Ok(Config::default()),
        needs_setup: true,
        ..facts(&["Test"])
    });
    for request in all() {
        let allowed = matches!(request, Request::Setup | Request::Uninstall);
        let expected = (!allowed).then_some(NO_ANDROID);
        assert_eq!(model.blocked(&request), expected, "{request:?}");
    }
    assert_eq!(
        model.handle(Event::Setup),
        Some(Effect::Run(Request::Setup))
    );
}

#[test]
fn unreadable_accounts_allow_only_uninstall() {
    let mut model = Model::new(Facts {
        config: Ok(Config::default()),
        accounts: Err("comptes.toml illisible".into()),
        ..facts(&[])
    });
    assert_eq!(model.screen, Screen::List);
    for request in all() {
        let expected = (request != Request::Uninstall).then_some(UNREADABLE);
        assert_eq!(model.blocked(&request), expected, "{request:?}");
    }
    assert_eq!(model.handle(Event::Setup), None);
    assert_eq!(model.handle(Event::StartAdding), None);
    assert_eq!(model.screen, Screen::List);
}

#[test]
fn uninstall_needs_neither_android_nor_accounts() {
    let without_android = Facts {
        config: Ok(Config::default()),
        needs_setup: true,
        ..facts(&["Test"])
    };
    let unreadable = Facts {
        config: Ok(Config::default()),
        accounts: Err("comptes.toml illisible".into()),
        ..facts(&[])
    };
    for facts in [without_android, unreadable] {
        assert_eq!(
            Model::new(facts).handle(Event::Uninstall),
            Some(Effect::Run(Request::Uninstall))
        );
    }
}

#[test]
fn double_click_opens_once() {
    let mut model = model();
    let click = || Event::Open("Test".into());
    assert_eq!(model.handle(click()), Some(Effect::Run(open("Test"))));
    assert_eq!(model.handle(click()), None);
    model.started(open("Test"));
    assert_eq!(model.handle(click()), None);
    model.set_facts(facts(&["Test", "Test2"]));
    assert_eq!(model.handle(click()), None);
}

#[test]
fn open_after_failure_is_possible() {
    let mut model = model();
    model.handle(Event::Open("Test".into()));
    model.started(open("Test"));
    model.finished(&open("Test"), 1, "✘ x");
    assert_eq!(
        model.handle(Event::Open("Test".into())),
        Some(Effect::Run(open("Test")))
    );
}

#[test]
fn opening_another_account_while_open() {
    let mut model = Model::new(with_state(Phase::Open, Some("Test"), None));
    assert_eq!(
        model.handle(Event::Open("Test2".into())),
        Some(Effect::Run(open("Test2")))
    );
}

#[test]
fn opening_the_open_account_shows_it() {
    let mut model = Model::new(with_state(Phase::Open, Some("Test"), None));
    for _ in 0..2 {
        assert_eq!(
            model.handle(Event::Open("Test".into())),
            Some(Effect::Run(open("Test")))
        );
        model.started(open("Test"));
        assert_eq!(model.row("Test"), RowStatus::Open);
        model.finished(&open("Test"), 0, "");
    }
}

#[test]
fn row_follows_pending_then_state() {
    let mut model = model();
    model.started(open("Test"));
    assert_eq!(model.row("Test"), RowStatus::Starting);
    assert_eq!(model.row("Test2"), RowStatus::Idle);
    model.set_facts(with_state(Phase::Opening, Some("Test"), None));
    assert_eq!(model.row("Test"), RowStatus::Opening);
    model.set_facts(with_state(Phase::Open, Some("Test"), None));
    assert_eq!(model.row("Test"), RowStatus::Open);
    model.set_facts(with_state(Phase::Closing, None, None));
    assert_eq!(model.row("Test"), RowStatus::Closing);
    assert_eq!(model.row("Test2"), RowStatus::Idle);
    model.set_facts(facts(&["Test", "Test2"]));
    model.finished(&open("Test"), 0, "");
    assert_eq!(model.row("Test"), RowStatus::Idle);
}

#[test]
fn pending_switch_shows_on_the_target() {
    let mut model = Model::new(with_state(Phase::Open, Some("Test"), None));
    model.started(open("Test2"));
    assert_eq!(model.row("Test2"), RowStatus::Starting);
    assert_eq!(model.row("Test"), RowStatus::Open);
}

#[test]
fn first_program_still_running_does_not_mark_its_account() {
    let mut model = model();
    model.started(open("Test"));
    model.set_facts(with_state(Phase::Open, Some("Test"), None));
    model.started(open("Test2"));
    model.set_facts(with_state(Phase::Open, Some("Test2"), None));
    model.finished(&open("Test2"), 0, "");
    assert_eq!(model.row("Test"), RowStatus::Idle);
    assert_eq!(model.row("Test2"), RowStatus::Open);
}

#[test]
fn row_ignores_case() {
    let model = Model::new(with_state(Phase::Open, Some("TEST"), None));
    assert_eq!(model.row("Test"), RowStatus::Open);
}

#[test]
fn add_validates_live() {
    let mut model = model();
    assert_eq!(model.handle(Event::StartAdding), None);
    assert_eq!(model.screen, Screen::Adding(String::new()));
    assert_eq!(model.name_error(), None);
    assert!(!model.can_confirm());

    model.handle(Event::NameEdited("a/b".into()));
    let expected = validate_name("a/b").unwrap_err().to_string();
    assert_eq!(model.name_error(), Some(expected));
    assert!(!model.can_confirm());
    assert_eq!(model.handle(Event::ConfirmAdd), None);

    model.handle(Event::NameEdited("test".into()));
    assert_eq!(
        model.name_error().as_deref(),
        Some("Le compte « test » existe déjà.")
    );
    assert!(!model.can_confirm());

    model.handle(Event::NameEdited("Test3".into()));
    assert_eq!(model.name_error(), None);
    assert!(model.can_confirm());
}

#[test]
fn confirm_add_creates_and_returns_to_list() {
    let mut model = model();
    model.handle(Event::StartAdding);
    model.handle(Event::NameEdited("Test3".into()));
    assert_eq!(
        model.handle(Event::ConfirmAdd),
        Some(Effect::Run(Request::Create("Test3".into())))
    );
    assert_eq!(model.screen, Screen::List);
}

#[test]
fn empty_registry_starts_on_adding() {
    assert_eq!(Model::new(facts(&[])).screen, Screen::Adding(String::new()));
    let mut model = Model::new(Facts {
        config: Ok(Config::default()),
        needs_setup: true,
        ..facts(&[])
    });
    assert_eq!(model.screen, Screen::List);
    // Android vient d'être préparé : le champ d'ajout s'ouvre.
    model.set_facts(facts(&[]));
    assert_eq!(model.screen, Screen::Adding(String::new()));
    // Annulé, il ne se rouvre pas à chaque lecture.
    model.handle(Event::Cancel);
    model.set_facts(facts(&[]));
    assert_eq!(model.screen, Screen::List);
}

#[test]
fn remove_needs_the_exact_name() {
    let mut model = model();
    model.handle(Event::StartRemoving("Test".into()));
    model.handle(Event::TypedEdited("test".into()));
    assert!(!model.can_confirm());
    assert_eq!(model.handle(Event::ConfirmRemove), None);
    model.handle(Event::TypedEdited("Test".into()));
    assert!(model.can_confirm());
    assert_eq!(
        model.handle(Event::ConfirmRemove),
        Some(Effect::Run(Request::Remove("Test".into())))
    );
    assert_eq!(model.screen, Screen::List);
}

#[test]
fn removal_waits_for_riot_mobile_to_close() {
    let mut model = model();
    model.handle(Event::StartRemoving("Test".into()));
    model.handle(Event::TypedEdited("Test".into()));
    model.set_facts(with_state(Phase::Open, Some("Test"), None));
    assert_eq!(model.handle(Event::ConfirmRemove), None);
}

#[test]
fn removed_account_leaves_the_form() {
    let mut model = model();
    model.handle(Event::StartRemoving("Test".into()));
    model.set_facts(facts(&["Test2"]));
    assert_eq!(model.screen, Screen::List);
}

#[test]
fn later_skips_the_version() {
    let mut model = model();
    let version = Version(1, 1, 0);
    model.update = Some(Available {
        version,
        quiet: false,
    });
    assert_eq!(
        model.handle(Event::Later),
        Some(Effect::SkipVersion(version))
    );
    assert!(model.update.as_ref().unwrap().quiet);
    assert_eq!(
        model.handle(Event::Update),
        Some(Effect::Run(Request::Update))
    );
}

#[test]
fn dismiss_clears_the_failure() {
    let mut model = model();
    model.set_facts(with_state(Phase::Failed, Some("Test"), Some("x")));
    assert_eq!(
        model.handle(Event::DismissNotice),
        Some(Effect::ClearFailure)
    );
    assert_eq!(model.notice, None);

    model.started(Request::Camera);
    model.finished(&Request::Camera, 1, "✘ y");
    assert_eq!(model.handle(Event::DismissNotice), None);
    assert_eq!(model.notice, None);
}

#[test]
fn old_failure_is_ignored() {
    let old = with_state(Phase::Failed, Some("Test"), Some("x"));
    let mut model = Model::new(old.clone());
    assert_eq!(model.notice, None);
    model.set_facts(old);
    assert_eq!(model.notice, None);
    // Un nouvel essai qui échoue avec le même texte est bien signalé.
    model.started(open("Test"));
    model.finished(&open("Test"), 1, "✘ x");
    assert_eq!(notice(&model), Some("x"));
}

#[test]
fn failure_state_becomes_a_notice() {
    let mut model = model();
    let failed = with_state(Phase::Failed, Some("Test"), Some("x"));
    model.set_facts(failed.clone());
    assert_eq!(notice(&model), Some("x"));
    model.handle(Event::DismissNotice);
    model.set_facts(failed.clone());
    assert_eq!(model.notice, None);
    model.set_facts(with_state(Phase::Starting, Some("Test"), None));
    model.set_facts(failed);
    assert_eq!(notice(&model), Some("x"));
}

#[test]
fn switch_failure_becomes_a_notice() {
    let mut model = model();
    model.set_facts(with_state(Phase::Open, None, Some("x")));
    assert_eq!(notice(&model), Some("x"));
    assert_eq!(model.handle(Event::DismissNotice), None);
}

#[test]
fn missing_app_offers_the_install() {
    let mut model = model();
    let message = format!("Ouverture impossible : {NOT_INSTALLED}");
    model.set_facts(with_state(Phase::Open, None, Some(&message)));
    let shown = model.notice.clone().unwrap();
    assert_eq!(shown.text, "Riot Mobile n'est pas encore installé.");
    assert_eq!(shown.action, Some(Request::InstallApp));
    model.started(Request::InstallApp);
    assert_eq!(model.notice, None);
}

#[test]
fn finished_uses_the_error_line() {
    let mut model = model();
    model.finished(
        &Request::InstallApp,
        1,
        "Téléchargement…\n✘ Pas de place.\n",
    );
    assert_eq!(notice(&model), Some("Pas de place."));
    model.finished(
        &Request::Camera,
        1,
        "✘ ancienne\r\n✘ adb a échoué :\r\nerror: closed\r\n",
    );
    assert_eq!(notice(&model), Some("adb a échoué :\nerror: closed"));
}

#[test]
fn finished_joins_warnings_on_success() {
    let mut model = model();
    model.finished(
        &Request::Remove("Test".into()),
        0,
        "Fait.\n⚠ Raccourci non supprimé : x\n",
    );
    assert_eq!(notice(&model), Some("Raccourci non supprimé : x"));
    model.finished(&Request::InstallApp, 0, "⚠ a\nentre\n⚠ b\n");
    assert_eq!(notice(&model), Some("a\nb"));
}

#[test]
fn finished_without_text() {
    let mut model = model();
    model.finished(&Request::Update, 1, "");
    assert_eq!(notice(&model), Some("RiotDroid s'est arrêté (code 1)."));
}

#[test]
fn finished_does_not_repeat_the_state() {
    let failed = with_state(Phase::Failed, Some("Test"), Some("x"));
    // L'état lu avant la fin du programme.
    let mut first = model();
    first.started(open("Test"));
    first.set_facts(failed.clone());
    first.handle(Event::DismissNotice);
    first.finished(&open("Test"), 1, "✘ x");
    assert_eq!(first.notice, None);
    // La fin du programme vue avant l'état.
    let mut second = model();
    second.started(open("Test"));
    second.finished(&open("Test"), 1, "✘ x");
    second.handle(Event::DismissNotice);
    second.set_facts(failed);
    assert_eq!(second.notice, None);
}

#[test]
fn busy_text() {
    let cases = [
        (
            Request::Remove("Test".into()),
            "Suppression de « Test »… (une à deux minutes)",
        ),
        (
            Request::InstallApp,
            "Installation de Riot Mobile… (quelques minutes)",
        ),
        (
            Request::Camera,
            "Réponds à la demande de Windows pour la caméra.",
        ),
        (Request::Update, "Mise à jour de RiotDroid…"),
        (
            Request::Setup,
            "Préparation d'Android dans la fenêtre noire…",
        ),
        (
            Request::Uninstall,
            "Fermeture d'Android avant la désinstallation…",
        ),
    ];
    for (request, text) in cases {
        let mut model = model();
        assert_eq!(model.busy_text(), None);
        model.started(open("Test"));
        assert_eq!(model.busy_text(), None);
        model.started(request);
        assert_eq!(model.busy_text().as_deref(), Some(text));
    }
}

#[test]
fn old_state_does_not_hide_a_newer_error() {
    let failed = with_state(Phase::Failed, Some("Test"), Some("ancien"));
    let mut model = model();
    model.set_facts(failed.clone());
    // Ce nouvel essai échoue avant de publier quoi que ce soit.
    model.started(open("Test"));
    model.finished(&open("Test"), 1, "✘ nouveau");
    model.set_facts(failed);
    assert_eq!(notice(&model), Some("nouveau"));
}

#[test]
fn the_wait_line_is_not_part_of_the_error() {
    // La sortie réelle de `riotdroid --compte=…` en échec, et la même avec les
    // deux lignes mélangées dans l'autre sens.
    let outputs = [
        "✘ x\nAppuie sur Entrée pour fermer.\n",
        "Appuie sur Entrée pour fermer.\r\n✘ x\r\n",
    ];
    let failed = with_state(Phase::Failed, Some("Test"), Some("x"));
    for output in outputs {
        // L'état lu avant la fin du programme.
        let mut first = model();
        first.started(open("Test"));
        first.set_facts(failed.clone());
        first.finished(&open("Test"), 1, output);
        assert_eq!(notice(&first), Some("x"), "{output:?}");
        assert_eq!(
            first.handle(Event::DismissNotice),
            Some(Effect::ClearFailure),
            "{output:?}"
        );
        // La fin du programme vue avant l'état.
        let mut second = model();
        second.started(open("Test"));
        second.finished(&open("Test"), 1, output);
        assert_eq!(notice(&second), Some("x"), "{output:?}");
        second.set_facts(failed.clone());
        assert_eq!(
            second.handle(Event::DismissNotice),
            Some(Effect::ClearFailure),
            "{output:?}"
        );
        second.set_facts(failed.clone());
        assert_eq!(second.notice, None, "{output:?}");
    }
}

fn with_app(names: &[&str], app: Option<bool>) -> Model {
    Model::new(Facts {
        config: Ok(Config::default()),
        app,
        ..facts(names)
    })
}

#[test]
fn app_is_missing_when_known_absent_or_never_used() {
    assert!(with_app(&["Test"], Some(false)).app_missing());
    assert!(with_app(&[], None).app_missing());
    assert!(!with_app(&["Test"], None).app_missing());
    assert!(!with_app(&[], Some(true)).app_missing());
    assert!(!with_app(&["Test"], Some(true)).app_missing());
    let setup = Model::new(Facts {
        config: Ok(Config::default()),
        needs_setup: true,
        app: Some(false),
        ..facts(&[])
    });
    assert!(!setup.app_missing());
}

#[test]
fn help_opens_and_cancel_returns_to_the_list() {
    let mut model = model();
    assert_eq!(model.handle(Event::ShowHelp), None);
    assert_eq!(model.screen, Screen::Help);
    model.set_facts(facts(&["Test", "Test2"]));
    assert_eq!(model.screen, Screen::Help);
    assert_eq!(model.handle(Event::Cancel), None);
    assert_eq!(model.screen, Screen::List);
}

#[test]
fn help_opens_even_when_installing_is_blocked() {
    let mut model = Model::new(with_state(Phase::Open, Some("Test"), None));
    assert!(model.blocked(&Request::InstallApp).is_some());
    model.handle(Event::ShowHelp);
    assert_eq!(model.screen, Screen::Help);
    // Refusée, l'installation laisse l'aide ouverte.
    assert_eq!(model.handle(Event::InstallApp), None);
    assert_eq!(model.screen, Screen::Help);
}

#[test]
fn install_from_the_help_returns_to_the_list() {
    let mut model = model();
    model.handle(Event::ShowHelp);
    assert_eq!(
        model.handle(Event::InstallApp),
        Some(Effect::Run(Request::InstallApp))
    );
    assert_eq!(model.screen, Screen::List);
}

#[test]
fn open_site_asks_the_window() {
    let mut model = model();
    model.handle(Event::ShowHelp);
    assert_eq!(model.handle(Event::OpenSite), Some(Effect::OpenSite));
    assert_eq!(model.screen, Screen::Help);
    assert_eq!(
        SITE,
        "https://www.apkmirror.com/apk/riot-games-inc/league-friends/"
    );
}

#[test]
fn settings_are_changed_and_saved() {
    let mut model = model();
    assert_eq!(model.settings, Settings::default());
    let without_animations = Settings {
        animations: false,
        preload: true,
    };
    assert_eq!(
        model.handle(Event::Animations(false)),
        Some(Effect::SaveSettings(without_animations))
    );
    assert_eq!(model.settings, without_animations);
    let nothing = Settings {
        animations: false,
        preload: false,
    };
    assert_eq!(
        model.handle(Event::Preload(false)),
        Some(Effect::SaveSettings(nothing))
    );
    assert_eq!(model.settings, nothing);
    // Ni un travail, ni un compte ouvert, ni une liste illisible ne les bloquent.
    model.started(Request::InstallApp);
    assert!(model.handle(Event::Animations(true)).is_some());
    let mut model = Model::new(Facts {
        config: Ok(Config::default()),
        accounts: Err("illisible".into()),
        ..facts(&[])
    });
    assert!(model.handle(Event::Preload(false)).is_some());
}

#[test]
fn android_ahead_blocks_nothing() {
    for phase in [Phase::Warming, Phase::Ready] {
        let model = Model::new(with_state(phase, None, None));
        for request in all() {
            assert_eq!(model.blocked(&request), None, "{phase:?} {request:?}");
        }
    }
}

#[test]
fn android_text_follows_the_state() {
    let text = |facts| Model::new(facts).android_text();
    assert_eq!(text(facts(&["Test"])), None);
    let of = |phase| text(with_state(phase, None, None));
    assert_eq!(of(Phase::Warming), Some("Android se prépare…"));
    assert_eq!(of(Phase::Ready), Some("Android est prêt."));
    for phase in [
        Phase::Starting,
        Phase::Opening,
        Phase::Open,
        Phase::Closing,
        Phase::Failed,
    ] {
        assert_eq!(of(phase), None, "{phase:?}");
    }
}

#[test]
fn preload_needs_everything_at_rest() {
    assert!(model().may_preload());

    let mut off = model();
    off.handle(Event::Preload(false));
    assert!(!off.may_preload());

    let refused = [
        Facts {
            config: Ok(Config::default()),
            accounts: Err("illisible".into()),
            ..facts(&[])
        },
        Facts {
            config: Ok(Config::default()),
            needs_setup: true,
            ..facts(&["Test"])
        },
        with_state(Phase::Warming, None, None),
        with_state(Phase::Ready, None, None),
        with_state(Phase::Open, Some("Test"), None),
        with_state(Phase::Closing, None, None),
    ];
    for facts in refused {
        assert!(!Model::new(facts.clone()).may_preload(), "{facts:?}");
    }
    for request in all() {
        let mut busy = model();
        busy.started(request.clone());
        assert!(!busy.may_preload(), "{request:?}");
    }
    let mut outside = model();
    outside.outside_work = true;
    assert!(!outside.may_preload());
}

/// Un échec déjà montré reste dans `etat.toml` : il n'occupe pas Android.
#[test]
fn an_old_failure_does_not_prevent_the_preload() {
    let model = Model::new(with_state(Phase::Failed, Some("Test"), Some("x")));
    assert!(model.may_preload());
}

#[test]
fn account_clicked_while_android_warms_stays_starting() {
    let mut model = Model::new(with_state(Phase::Warming, None, None));
    let click = || Event::Open("Test".into());
    assert_eq!(model.handle(click()), Some(Effect::Run(open("Test"))));
    model.started(open("Test"));
    // Transmis : le programme finit tout de suite, Android démarre encore.
    model.finished(&open("Test"), 0, "");
    for phase in [Phase::Warming, Phase::Ready] {
        model.set_facts(with_state(phase, None, None));
        assert_eq!(model.row("Test"), RowStatus::Starting);
        assert_eq!(model.handle(click()), None);
        // Un compte va s'ouvrir : aucun travail ne doit prendre sa place.
        assert_eq!(model.blocked(&Request::InstallApp), Some(CLOSE_FIRST));
    }
    model.set_facts(with_state(Phase::Opening, Some("Test"), None));
    assert_eq!(model.row("Test"), RowStatus::Opening);
}

#[test]
fn account_never_opened_is_forgotten_with_its_android() {
    let mut model = Model::new(with_state(Phase::Warming, None, None));
    model.started(open("Test"));
    model.finished(&open("Test"), 0, "");
    model.set_facts(facts(&["Test", "Test2"]));
    assert_eq!(model.row("Test"), RowStatus::Idle);
    assert!(model.may_preload());
}

#[test]
fn end_of_a_used_android_is_told_once() {
    let mut model = model();
    model.warm_ended(0, "un\n⚠ Caméra absente\n");
    assert_eq!(notice(&model), Some("Caméra absente"));
    // Déjà montré par l'état publié : pas de second avis.
    model.set_facts(with_state(Phase::Failed, Some("Test"), Some("Port pris")));
    model.notice = None;
    model.warm_ended(1, "✘ Port pris\n");
    assert_eq!(notice(&model), None);
    model.warm_ended(-1, "");
    assert_eq!(notice(&model), Some("RiotDroid s'est arrêté (code -1)."));
}

#[test]
fn withdrawn_request_no_longer_blocks() {
    let mut model = model();
    model.started(Request::Update);
    model.withdrawn(&Request::Update);
    assert_eq!(model.busy_text(), None);
    assert_eq!(model.blocked(&Request::Update), None);
}

#[test]
fn alongside_requests_run_with_an_open_account() {
    let model = Model::new(with_state(Phase::Open, Some("Test"), None));
    assert_eq!(model.blocked(&Request::Doctor), None);
    assert_eq!(model.blocked(&Request::Shortcut(None)), None);
    assert_eq!(model.blocked(&Request::Shortcut(Some("Test".into()))), None);
    assert_eq!(
        model.blocked(&rename("Test", "Principal")),
        Some(CLOSE_FIRST)
    );
    assert_eq!(model.blocked(&Request::CameraRemove), Some(CLOSE_FIRST));
    assert_eq!(model.blocked(&Request::Stop), Some(CLOSE_FIRST));
}

#[test]
fn alongside_work_blocks_only_its_own_repeat() {
    let mut model = model();
    let doctor = Request::Doctor;
    model.started(doctor.clone());
    assert_eq!(model.blocked(&doctor), Some(BUSY));
    assert_eq!(model.blocked(&open("Test")), None);
    assert_eq!(model.blocked(&Request::Shortcut(None)), None);
    model.finished(&doctor, 0, "");
    assert_eq!(model.blocked(&doctor), None);
}

#[test]
fn doctor_works_without_android_or_accounts() {
    let model = Model::new(Facts {
        config: Ok(Config::default()),
        needs_setup: true,
        accounts: Err("illisible".to_string()),
        ..facts(&[])
    });
    assert_eq!(model.blocked(&Request::Doctor), None);
    assert_eq!(model.blocked(&Request::Shortcut(None)), None);
    assert_eq!(
        model.blocked(&Request::Shortcut(Some("Test".into()))),
        Some(UNREADABLE)
    );
}

#[test]
fn stop_and_camera_removal_need_an_installed_android() {
    let model = Model::new(Facts {
        config: Ok(Config::default()),
        needs_setup: true,
        ..facts(&["Test"])
    });
    assert_eq!(model.blocked(&Request::Stop), Some(NO_ANDROID));
    assert_eq!(model.blocked(&Request::CameraRemove), Some(NO_ANDROID));
}

#[test]
fn new_work_is_announced() {
    let mut model = model();
    let renaming = rename("Test", "Principal");
    model.started(renaming.clone());
    assert_eq!(model.busy_text().as_deref(), Some("Renommage de « Test »…"));
    model.finished(&renaming, 0, "");
    model.started(Request::Stop);
    assert_eq!(model.busy_text().as_deref(), Some("Arrêt d'Android…"));
}

fn broken() -> Model {
    Model::new(Facts {
        accounts: Err("illisible".to_string()),
        config: Err("config.toml illisible".to_string()),
        ..facts(&[])
    })
}

#[test]
fn rename_starts_with_the_current_name() {
    let mut model = model();
    assert_eq!(model.handle(Event::StartRenaming("Test".into())), None);
    assert_eq!(
        model.screen,
        Screen::Renaming {
            account: "Test".into(),
            new: "Test".into()
        }
    );
}

#[test]
fn rename_confirms_only_a_valid_different_name() {
    let mut model = model();
    model.handle(Event::StartRenaming("Test".into()));
    assert!(!model.can_confirm(), "même nom");
    model.handle(Event::RenameEdited("TEST".into()));
    assert!(model.can_confirm(), "casse seule");
    model.handle(Event::RenameEdited("Test2".into()));
    assert!(!model.can_confirm());
    assert_eq!(
        model.name_error().as_deref(),
        Some("Le compte « Test2 » existe déjà.")
    );
    model.handle(Event::RenameEdited(" x".into()));
    assert!(!model.can_confirm());
    assert!(model.name_error().is_some());
}

#[test]
fn rename_runs_and_returns_to_the_list() {
    let mut model = model();
    model.handle(Event::StartRenaming("Test".into()));
    model.handle(Event::RenameEdited("Principal".into()));
    assert_eq!(
        model.handle(Event::ConfirmRename),
        Some(Effect::Run(Request::Rename {
            account: "Test".into(),
            new: "Principal".into()
        }))
    );
    assert_eq!(model.screen, Screen::List);
}

#[test]
fn rename_is_refused_while_riot_is_open() {
    let mut model = Model::new(with_state(Phase::Open, Some("Test"), None));
    assert_eq!(model.handle(Event::StartRenaming("Test".into())), None);
    assert_eq!(model.screen, Screen::List);
}

#[test]
fn renamed_account_leaves_the_form() {
    let mut model = model();
    model.handle(Event::StartRenaming("Test".into()));
    model.handle(Event::RenameEdited("Principal".into()));
    model.set_facts(facts(&["Principal", "Test2"]));
    assert_eq!(model.screen, Screen::List);
}

#[test]
fn simple_change_is_saved_at_once() {
    let mut model = model();
    model.handle(Event::ShowSettings);
    assert_eq!(
        model.handle(Event::Change(Change::Camera(false))),
        Some(Effect::SaveConfig(vec![Change::Camera(false)]))
    );
}

#[test]
fn leaving_settings_applies_once() {
    let mut model = model();
    model.handle(Event::ShowSettings);
    model.handle(Event::Change(Change::Camera(false)));
    model.handle(Event::Change(Change::CameraZone(600)));
    assert_eq!(model.handle(Event::Cancel), Some(Effect::ApplyConfig));
    assert_eq!(model.screen, Screen::List);

    model.handle(Event::ShowSettings);
    model.handle(Event::Change(Change::Updates(false)));
    assert_eq!(
        model.handle(Event::Cancel),
        None,
        "maj ne demande aucun redémarrage"
    );
    model.handle(Event::ShowSettings);
    assert_eq!(model.handle(Event::Cancel), None, "rien changé");
}

#[test]
fn only_restart_changes_restart_android() {
    let mut model = model();
    model.handle(Event::ShowSettings);
    model.handle(Event::Change(Change::FlipFrames(false)));
    assert_eq!(
        model.handle(Event::Cancel),
        None,
        "l'image change sans redémarrage"
    );

    model.handle(Event::ShowSettings);
    model.handle(Event::Change(Change::Gpu("swiftshader_indirect".into())));
    assert_eq!(model.handle(Event::Cancel), Some(Effect::ApplyConfig));
}

#[test]
fn restart_is_offered_only_with_a_pending_restart_change() {
    let mut model = Model::new(with_state(Phase::Open, Some("Test"), None));
    model.handle(Event::ShowSettings);
    assert_eq!(model.handle(Event::RestartNow), None, "rien à appliquer");
    model.handle(Event::Change(Change::Gpu("swiftshader_indirect".into())));
    assert_eq!(
        model.handle(Event::RestartNow),
        Some(Effect::Run(Request::Restart("Test".into())))
    );
}

#[test]
fn restart_closes_then_reopens_the_same_account() {
    let mut model = Model::new(with_state(Phase::Open, Some("Test"), None));
    model.handle(Event::ShowSettings);
    model.handle(Event::Change(Change::Gpu("swiftshader_indirect".into())));
    let request = Request::Restart("Test".into());
    model.handle(Event::RestartNow);
    model.started(request.clone());
    model.finished(&request, 0, "");
    assert_eq!(model.due_reopen(), None, "Riot Mobile est encore ouvert");
    model.set_facts(Facts {
        state: None,
        ..with_state(Phase::Open, None, None)
    });
    assert_eq!(
        model.due_reopen(),
        Some(Effect::Run(Request::Open("Test".into())))
    );
    assert_eq!(model.due_reopen(), None, "une seule réouverture");
}

#[test]
fn account_opened_elsewhere_cancels_the_reopening() {
    let mut model = Model::new(with_state(Phase::Open, Some("Test"), None));
    model.handle(Event::ShowSettings);
    model.handle(Event::Change(Change::Gpu("swiftshader_indirect".into())));
    let request = Request::Restart("Test".into());
    model.handle(Event::RestartNow);
    model.started(request.clone());
    model.finished(&request, 0, "");
    model.set_facts(with_state(Phase::Open, Some("Test2"), None));
    assert_eq!(model.due_reopen(), None);
    model.set_facts(Facts {
        state: None,
        ..with_state(Phase::Open, None, None)
    });
    assert_eq!(model.due_reopen(), None, "l'annulation tient");
}

#[test]
fn advanced_is_blocked_while_open() {
    let mut model = Model::new(with_state(Phase::Open, Some("Test"), None));
    model.handle(Event::ShowSettings);
    let mut a = model.advanced.clone();
    a.boot_timeout = "60".into();
    model.handle(Event::AdvancedEdited(a));
    assert_eq!(model.handle(Event::SaveAdvanced), None);
    assert_eq!(notice(&model), Some(CLOSE_FIRST));
    assert_eq!(model.advanced_blocked(), Some(CLOSE_FIRST));
}

#[test]
fn advanced_with_an_error_is_not_saved() {
    let mut model = model();
    model.handle(Event::ShowSettings);
    let mut bad = model.advanced.clone();
    bad.boot_timeout = "5".into();
    model.handle(Event::AdvancedEdited(bad));
    assert_eq!(model.handle(Event::SaveAdvanced), None);
    assert!(model.advanced.error(Field::BootTimeout).is_some());

    let mut good = model.advanced.clone();
    good.boot_timeout = "60".into();
    model.handle(Event::AdvancedEdited(good));
    assert_eq!(
        model.handle(Event::SaveAdvanced),
        Some(Effect::SaveConfig(vec![Change::BootTimeout(60)]))
    );
    assert_eq!(
        model.handle(Event::Cancel),
        None,
        "le délai ne redémarre pas Android"
    );
}

#[test]
fn reset_needs_a_second_click() {
    let mut model = broken();
    assert_eq!(model.handle(Event::ConfirmReset), None);
    model.handle(Event::StartReset);
    assert_eq!(model.handle(Event::ConfirmReset), Some(Effect::ResetConfig));
}

#[test]
fn broken_config_still_offers_the_repair() {
    let mut model = broken();
    model.handle(Event::ShowSettings);
    model.handle(Event::StartReset);
    assert_eq!(model.handle(Event::ConfirmReset), Some(Effect::ResetConfig));
}

#[test]
fn report_shows_every_check() {
    let mut model = model();
    model.handle(Event::ShowSettings);
    let report = "✔ Java 21 détecté.\n✘ Virtualisation désactivée.\n    → Active-la dans le BIOS.";
    model.finished(&Request::Doctor, 2, report);
    assert_eq!(model.screen, Screen::Report(report.to_string()));
    assert_eq!(notice(&model), None);

    model.handle(Event::StartRenaming("Test".into()));
    model.finished(&Request::Doctor, 0, "✔ ok");
    assert!(matches!(model.screen, Screen::Renaming { .. }));
    assert_eq!(notice(&model), Some("✔ ok"));
}

#[test]
fn shortcut_success_is_told() {
    let mut model = model();
    model.finished(&Request::Shortcut(None), 0, "Raccourci créé : C:\\x.lnk\n");
    assert_eq!(notice(&model), Some("Le raccourci est sur le bureau."));
}

#[test]
fn search_answers_once() {
    let mut model = model();
    assert_eq!(
        model.handle(Event::SearchUpdate),
        Some(Effect::SearchUpdate)
    );
    assert_eq!(model.search, Search::Running);
    assert_eq!(model.handle(Event::SearchUpdate), None);
    model.search_ended(Search::UpToDate);
    assert_eq!(model.search, Search::UpToDate);
    model.search_ended(Search::Failed("Pas de réseau.".into()));
    assert_eq!(model.search, Search::Failed("Pas de réseau.".into()));
}

#[test]
fn camera_line_hides_when_the_camera_is_off() {
    let mut off = facts(&["Test"]);
    off.config = Ok(riotdroid::config::Config {
        camera: false,
        ..riotdroid::config::Config::default()
    });
    off.camera = Some(InstallState::Missing);
    assert_eq!(Model::new(off.clone()).camera_offer(), None);
    off.config = Ok(riotdroid::config::Config::default());
    assert_eq!(Model::new(off).camera_offer(), Some(InstallState::Missing));
}

#[test]
fn folder_choice_fills_the_field_without_saving() {
    let mut model = model();
    model.handle(Event::ShowSettings);
    model.folder_picked(std::path::Path::new("D:\\Android"));
    assert_eq!(model.advanced.sdk_dir, "D:\\Android");
    assert_eq!(
        model.handle(Event::Cancel),
        None,
        "quitter sans « Enregistrer » ne sauve rien"
    );
    assert!(model.facts.config.is_ok());
}
