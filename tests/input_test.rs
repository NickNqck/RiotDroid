use riotdroid::input::*;
use winit::keyboard::NamedKey;

fn touch(x: i32, y: i32, pressed: bool) -> Action {
    Action::Touch { x, y, pressed }
}

/// Fenêtre physique 1500x2000 (150 %), image 1080x2400 : viewport 900x2000 en x=300.
fn laid_out() -> InputState {
    let mut st = InputState::default();
    let vp = fit(1500, 2000, 1080, 2400);
    st.set_layout(vp, 1080, 2400);
    st
}

#[test]
fn fit_letterboxes_wide_window() {
    assert_eq!(
        fit(1920, 1080, 1080, 2400),
        Viewport {
            x: 717,
            y: 0,
            w: 486,
            h: 1080
        }
    );
}

#[test]
fn fit_letterboxes_tall_window() {
    assert_eq!(
        fit(500, 2000, 1080, 2400),
        Viewport {
            x: 0,
            y: 444,
            w: 500,
            h: 1111
        }
    );
}

#[test]
fn fit_with_zero_sizes_is_empty() {
    assert_eq!(fit(0, 100, 10, 10), Viewport::default());
    assert_eq!(fit(100, 100, 0, 10), Viewport::default());
}

#[test]
fn hidpi_click_maps_to_device_center() {
    let vp = fit(1500, 2000, 1080, 2400);
    assert_eq!(
        vp,
        Viewport {
            x: 300,
            y: 0,
            w: 900,
            h: 2000
        }
    );
    assert_eq!(to_device(&vp, 750.0, 1000.0, 1080, 2400), Some((540, 1200)));
    let mut st = laid_out();
    assert_eq!(st.on_cursor(750.0, 1000.0), None);
    assert_eq!(st.on_mouse_button(true), Some(touch(540, 1200, true)));
}

#[test]
fn to_device_rejects_outside_and_clamps_edges() {
    let vp = Viewport {
        x: 300,
        y: 0,
        w: 900,
        h: 2000,
    };
    assert_eq!(to_device(&vp, 299.0, 10.0, 1080, 2400), None);
    assert_eq!(to_device(&vp, 1200.0, 10.0, 1080, 2400), None);
    assert_eq!(to_device(&vp, 500.0, 2000.0, 1080, 2400), None);
    assert_eq!(to_device(&vp, 500.0, -1.0, 1080, 2400), None);
    assert_eq!(to_device(&vp, 300.0, 0.0, 1080, 2400), Some((0, 0)));
    assert_eq!(
        to_device(&vp, 1199.9999, 1999.9999, 1080, 2400),
        Some((1079, 2399))
    );
}

#[test]
fn click_in_black_bar_is_ignored() {
    let mut st = laid_out();
    st.on_cursor(100.0, 1000.0);
    assert_eq!(st.on_mouse_button(true), None);
    // pas de toucher démarré : le relâchement ne produit rien
    assert_eq!(st.on_mouse_button(false), None);
    assert_eq!(st.on_cursor(750.0, 1000.0), None);
}

#[test]
fn drag_sends_moves_and_release() {
    let mut st = laid_out();
    st.on_cursor(750.0, 1000.0);
    assert_eq!(st.on_mouse_button(true), Some(touch(540, 1200, true)));
    assert_eq!(st.on_cursor(300.0, 0.0), Some(touch(0, 0, true)));
    assert_eq!(st.on_mouse_button(false), Some(touch(0, 0, false)));
    // plus de toucher : le curseur ne produit rien
    assert_eq!(st.on_cursor(750.0, 1000.0), None);
}

#[test]
fn release_outside_still_lifts_finger() {
    let mut st = laid_out();
    st.on_cursor(750.0, 1000.0);
    st.on_mouse_button(true);
    st.on_cursor(500.0, 600.0);
    assert_eq!(st.on_cursor(50.0, 600.0), None);
    assert_eq!(st.on_mouse_button(false), Some(touch(240, 720, false)));
    assert_eq!(st.on_mouse_button(false), None);
}

#[test]
fn resize_updates_mapping() {
    let mut st = laid_out();
    st.on_cursor(750.0, 1000.0);
    assert_eq!(st.on_mouse_button(true), Some(touch(540, 1200, true)));
    st.on_mouse_button(false);
    // nouvelle fenêtre 1920x1080 : viewport 486x1080 en x=717
    st.set_layout(fit(1920, 1080, 1080, 2400), 1080, 2400);
    st.on_cursor(750.0, 1000.0);
    let a = st.on_mouse_button(true);
    assert_eq!(a, Some(touch(73, 2222, true)));
}

#[test]
fn uninitialised_state_returns_nothing() {
    let mut st = InputState::default();
    assert_eq!(st.on_cursor(10.0, 10.0), None);
    assert_eq!(st.on_mouse_button(true), None);
    assert_eq!(st.on_mouse_button(false), None);
    assert!(st.on_wheel(1.0).is_empty());
    st.set_layout(Viewport::default(), 1080, 2400);
    assert_eq!(st.on_cursor(0.0, 0.0), None);
    assert_eq!(st.on_mouse_button(true), None);
    assert!(st.on_wheel(1.0).is_empty());
}

#[test]
fn wheel_one_line_is_120px_swipe() {
    let mut st = laid_out();
    st.on_cursor(750.0, 1000.0); // (540, 1200)
    let acts = st.on_wheel(1.0);
    assert_eq!(
        acts,
        vec![
            touch(540, 1200, true),
            touch(540, 1240, true),
            touch(540, 1280, true),
            touch(540, 1320, false),
        ]
    );
    let acts = st.on_wheel(-1.0);
    assert_eq!(acts.first(), Some(&touch(540, 1200, true)));
    assert_eq!(acts.last(), Some(&touch(540, 1080, false)));
    assert_eq!(acts.len(), 4);
}

#[test]
fn wheel_scales_with_lines_and_clamps_to_device() {
    let mut st = laid_out();
    st.on_cursor(750.0, 1000.0);
    let acts = st.on_wheel(0.5);
    assert_eq!(acts.last(), Some(&touch(540, 1260, false)));
    // près du bas : l'arrivée est bornée à la hauteur de l'appareil
    st.on_cursor(750.0, 1990.0); // y = 2388
    let acts = st.on_wheel(1.0);
    assert_eq!(acts.last(), Some(&touch(540, 2399, false)));
    // près du haut, vers le haut
    st.on_cursor(750.0, 10.0); // y = 12
    let acts = st.on_wheel(-1.0);
    assert_eq!(acts.last(), Some(&touch(540, 0, false)));
}

#[test]
fn wheel_ignored_when_outside_pressed_or_zero() {
    let mut st = laid_out();
    st.on_cursor(100.0, 1000.0);
    assert!(st.on_wheel(1.0).is_empty());
    st.on_cursor(750.0, 1000.0);
    assert!(st.on_wheel(0.0).is_empty());
    st.on_mouse_button(true);
    assert!(st.on_wheel(1.0).is_empty());
    st.on_mouse_button(false);
    assert_eq!(st.on_wheel(1.0).len(), 4);
}

#[test]
fn text_translation() {
    let mut st = InputState::default();
    assert_eq!(st.on_text("a"), Some(Action::Text("a".into())));
    assert_eq!(st.on_text("é€"), Some(Action::Text("é€".into())));
    assert_eq!(st.on_text(""), None);
    assert_eq!(st.on_text("\r"), None);
    assert_eq!(st.on_text("\u{8}"), None);
    assert_eq!(st.on_text("\u{1b}"), None);
}

#[test]
fn named_keys_translation() {
    let mut st = InputState::default();
    assert_eq!(
        st.on_named_key(NamedKey::Backspace),
        Some(Action::Key("Backspace"))
    );
    assert_eq!(st.on_named_key(NamedKey::Enter), Some(Action::Key("Enter")));
    assert_eq!(
        st.on_named_key(NamedKey::Escape),
        Some(Action::Key("GoBack"))
    );
    assert_eq!(st.on_named_key(NamedKey::F1), None);
}

#[test]
fn wheel_against_edge_is_empty() {
    let mut st = laid_out();
    st.on_cursor(750.0, 1999.0); // bas de l'appareil, y = 2399
    assert!(st.on_wheel(1.0).is_empty());
    st.on_cursor(750.0, 0.0); // haut, y = 0
    assert!(st.on_wheel(-1.0).is_empty());
    // dans l'autre sens, le glissement part bien
    assert_eq!(st.on_wheel(1.0).len(), 4);
}

#[test]
fn cursor_left_clears_cursor_and_lifts_finger() {
    let mut st = laid_out();
    st.on_cursor(750.0, 1000.0);
    assert_eq!(st.on_cursor_left(), None);
    assert!(st.on_wheel(1.0).is_empty());
    assert_eq!(st.on_mouse_button(true), None);

    st.on_cursor(750.0, 1000.0);
    st.on_mouse_button(true);
    st.on_cursor(500.0, 600.0);
    assert_eq!(st.on_cursor_left(), Some(touch(240, 720, false)));
    assert_eq!(st.on_mouse_button(false), None);
    assert!(st.on_wheel(1.0).is_empty());
}

#[test]
fn release_if_touching_lifts_finger_at_last_point_once() {
    let mut st = laid_out();
    assert_eq!(st.release_if_touching(), None);
    st.on_cursor(750.0, 1000.0);
    st.on_mouse_button(true);
    st.on_cursor(500.0, 600.0);
    assert_eq!(st.release_if_touching(), Some(touch(240, 720, false)));
    assert_eq!(st.release_if_touching(), None);
    assert_eq!(st.on_mouse_button(false), None);
}

#[test]
fn paste_shortcuts() {
    use winit::keyboard::{Key, ModifiersState as M};
    let v = Key::Character("v".into());
    assert!(is_paste(&v, M::CONTROL));
    assert!(is_paste(&Key::Character("V".into()), M::CONTROL));
    assert!(is_paste(&Key::Named(NamedKey::Insert), M::SHIFT));
    assert!(is_paste(&Key::Named(NamedKey::Paste), M::empty()));
    assert!(!is_paste(&v, M::empty()));
    // AltGr = Ctrl + Alt sous Windows.
    assert!(!is_paste(&v, M::CONTROL | M::ALT));
    assert!(!is_paste(&Key::Character("c".into()), M::CONTROL));
    assert!(!is_paste(&Key::Named(NamedKey::Insert), M::empty()));
}

#[test]
fn paste_keeps_ascii_and_drops_final_newline() {
    assert_eq!(
        paste_text("Mot2Passe!@#~ x\r\n").unwrap(),
        "Mot2Passe!@#~ x"
    );
    // Un retour à la ligne au milieu validerait le formulaire : il devient une espace.
    assert_eq!(paste_text("a\r\nb\tc\nd").unwrap(), "a b c d");
}

#[test]
fn paste_refuses_what_android_would_lose() {
    // Rien plutôt qu'un mot de passe amputé, et le message ne le répète jamais.
    let e = paste_text("secreté").unwrap_err();
    assert_eq!(
        e,
        "Collage impossible : « é » ne peut pas être envoyé à Android."
    );
    assert!(paste_text("a\u{7}b").is_err());
    assert_eq!(paste_text("\n").unwrap_err(), "Presse-papiers vide.");
    assert_eq!(
        paste_text(&"a".repeat(MAX_PASTE + 1)).unwrap_err(),
        "Collage impossible : texte trop long (2000 caractères au plus)."
    );
    assert_eq!(paste_text(&"a".repeat(MAX_PASTE)).unwrap().len(), MAX_PASTE);
}
