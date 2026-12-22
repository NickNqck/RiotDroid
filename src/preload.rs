//! `riotdroid prechauffe` : Android démarré à l'avance attend qu'un compte soit
//! demandé, tant que la fenêtre des comptes tient son entrée ouverte.

use crate::instance::{lock, Inbox};
use crate::menu::Selection;
use crate::state::{Phase, State};
use std::cell::RefCell;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

/// Lit `input` dans un fil à part ; vrai une fois sa fin atteinte. Ce qui y est
/// écrit est ignoré.
pub fn watch(mut input: impl Read + Send + 'static) -> Arc<AtomicBool> {
    let ended = Arc::new(AtomicBool::new(false));
    let end = ended.clone();
    thread::spawn(move || {
        let mut buf = [0; 64];
        loop {
            match input.read(&mut buf) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        end.store(true, Ordering::SeqCst);
    });
    ended
}

/// Vrai quand Android n'a plus à attendre : il ne tourne plus, ou la fenêtre est
/// fermée et aucun travail ne tient `work` (`travail.lock`). Dans ce second cas,
/// le verrou est gardé dans `held` : aucun travail ne peut commencer sur un
/// Android qui va s'arrêter.
pub fn gone(
    window_closed: bool,
    android_running: bool,
    work: &Path,
    held: &RefCell<Option<File>>,
) -> bool {
    if !android_running {
        return true;
    }
    if !window_closed {
        return false;
    }
    if held.borrow().is_some() {
        return true;
    }
    match lock(work) {
        Ok(None) => false,
        Ok(free) => {
            held.replace(free);
            true
        }
        // Sans verrou possible (dossier protégé), aucun travail ne le tient.
        Err(_) => true,
    }
}

/// Suit les comptes demandés pendant qu'Android démarre : `asked` reçoit chacun,
/// aussitôt. Rend le dernier, une fois Android prêt (`ready`) ou la boîte fermée.
pub fn follow_early(
    inbox: &Inbox,
    ready: &AtomicBool,
    asked: &dyn Fn(&Selection),
) -> Option<Selection> {
    let mut latest = None;
    while let Some(sel) = inbox.next_until(&|| ready.load(Ordering::SeqCst)) {
        asked(&sel);
        latest = Some(sel);
    }
    latest
}

/// Attend le compte à ouvrir ; `None` quand `gone` est vrai (plus de fenêtre ou
/// plus d'Android) sans compte demandé. La boîte est alors fermée ; sinon elle
/// reste ouverte, pour les changements de compte.
pub fn wait_choice(inbox: &Inbox, gone: &dyn Fn() -> bool) -> Option<Selection> {
    // Une demande a pu être acceptée juste après le dernier regard.
    inbox.next_until(gone).or_else(|| inbox.take_or_close())
}

/// L'échec à publier : seulement si un compte a été demandé.
pub fn failure(pending: Option<Selection>, error: &anyhow::Error) -> Option<State> {
    let account = pending?.name().to_string();
    Some(State {
        phase: Phase::Failed,
        account: Some(account),
        message: Some(format!("{error:#}")),
    })
}
