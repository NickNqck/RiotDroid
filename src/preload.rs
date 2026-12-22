//! `riotdroid prechauffe` : Android démarré à l'avance attend qu'un compte soit
//! demandé, tant que la fenêtre des comptes tient son entrée ouverte.

use crate::instance::Inbox;
use crate::menu::Selection;
use crate::state::{Phase, State};
use std::io::{ErrorKind, Read};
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
