use riotdroid::switch::SwitchEvent;
use riotdroid::title::Title;

fn some(s: &str) -> Option<String> {
    Some(s.to_string())
}

#[test]
fn title_texts() {
    assert_eq!(Title::default().text(), "RiotDroid — Riot Mobile");
    let t = Title {
        account: some("Élise"),
        ..Title::default()
    };
    assert_eq!(t.text(), "RiotDroid — Élise");
    let t = Title {
        switching: some("Test2"),
        ..Title::default()
    };
    assert_eq!(t.text(), "RiotDroid — ouverture de « Test2 »…");
    let t = Title {
        lost: true,
        ..Title::default()
    };
    assert_eq!(
        t.text(),
        "RiotDroid — connexion perdue : si ça dure, ferme la fenêtre puis relance"
    );
    let t = Title {
        error: some("Échec."),
        ..Title::default()
    };
    assert_eq!(t.text(), "RiotDroid — Échec.");
    let t = Title {
        notice: some("Caméra indisponible"),
        ..Title::default()
    };
    assert_eq!(t.text(), "Caméra indisponible");
}

#[test]
fn title_priorities() {
    let mut t = Title {
        account: some("Test"),
        switching: some("Test2"),
        error: some("Échec."),
        notice: some("Avis"),
        lost: true,
    };
    assert_eq!(t.text(), "RiotDroid — ouverture de « Test2 »…");
    t.switching = None;
    assert_eq!(t.text(), "Avis");
    t.notice = None;
    // L'échec d'un changement n'est pas caché par la coupure.
    assert_eq!(t.text(), "RiotDroid — Échec.");
    t.error = None;
    assert_eq!(
        t.text(),
        "RiotDroid — connexion perdue : si ça dure, ferme la fenêtre puis relance"
    );
    t.lost = false;
    assert_eq!(t.text(), "RiotDroid — Test");

    // Coupure pendant un changement : au retour, le nouveau compte reste.
    t.apply(&SwitchEvent::Started("Test2".to_string()));
    t.lost = true;
    t.apply(&SwitchEvent::Opened("Test2".to_string()));
    assert_eq!(
        t.text(),
        "RiotDroid — connexion perdue : si ça dure, ferme la fenêtre puis relance"
    );
    t.lost = false;
    assert_eq!(t.text(), "RiotDroid — Test2");
}

#[test]
fn apply_events() {
    let mut t = Title {
        account: some("Test"),
        error: some("Échec."),
        notice: some("Avis"),
        ..Title::default()
    };
    t.apply(&SwitchEvent::Started("Test2".to_string()));
    assert_eq!(t.switching, some("Test2"));
    assert_eq!(t.error, None);
    assert_eq!(t.notice, None);

    t.apply(&SwitchEvent::Opened("Test2".to_string()));
    assert_eq!(t.account, some("Test2"));
    assert_eq!(t.switching, None);

    t.apply(&SwitchEvent::Started("Test".to_string()));
    t.apply(&SwitchEvent::Failed("Raté.".to_string()));
    assert_eq!(t.account, None);
    assert_eq!(t.switching, None);
    assert_eq!(t.error, some("Raté."));

    let before = t.text();
    t.apply(&SwitchEvent::Focus);
    assert_eq!(t.text(), before);
    assert_eq!(t.error, some("Raté."));
    assert_eq!(t.account, None);
}

#[test]
fn error_stays_on_one_line() {
    let t = Title {
        error: some("adb a échoué :\r\nerror: closed\n\nDeux  espaces\n"),
        ..Title::default()
    };
    assert_eq!(
        t.text(),
        "RiotDroid — adb a échoué : error: closed Deux  espaces"
    );
}
