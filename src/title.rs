//! Titre de la fenêtre selon ce qui se passe.

use crate::switch::SwitchEvent;

/// État dont dépend le titre.
#[derive(Debug, Default)]
pub struct Title {
    /// Compte ouvert.
    pub account: Option<String>,
    /// Compte en cours d'ouverture.
    pub switching: Option<String>,
    /// Pourquoi le dernier changement a échoué.
    pub error: Option<String>,
    /// Avis affiché tel quel.
    pub notice: Option<String>,
    /// Connexion à l'émulateur perdue.
    pub lost: bool,
}

impl Title {
    /// Titre à afficher : changement en cours, sinon avis, échec, connexion
    /// perdue, puis compte ouvert.
    pub fn text(&self) -> String {
        if let Some(name) = &self.switching {
            format!("RiotDroid — ouverture de « {name} »…")
        } else if let Some(notice) = &self.notice {
            notice.clone()
        } else if let Some(error) = &self.error {
            // L'erreur d'adb peut tenir sur plusieurs lignes, pas le titre.
            let lines: Vec<&str> = error
                .split(['\r', '\n'])
                .filter(|l| !l.is_empty())
                .collect();
            format!("RiotDroid — {}", lines.join(" "))
        } else if self.lost {
            "RiotDroid — connexion perdue : si ça dure, ferme la fenêtre puis relance".to_string()
        } else if let Some(name) = &self.account {
            format!("RiotDroid — {name}")
        } else {
            "RiotDroid — Riot Mobile".to_string()
        }
    }

    /// Met l'état à jour après un événement du changement de compte.
    pub fn apply(&mut self, ev: &SwitchEvent) {
        match ev {
            SwitchEvent::Started(name) => {
                self.switching = Some(name.clone());
                self.error = None;
                self.notice = None;
            }
            SwitchEvent::Opened(name) => {
                self.account = Some(name.clone());
                self.switching = None;
            }
            SwitchEvent::Failed(text) => {
                self.account = None;
                self.switching = None;
                self.error = Some(text.clone());
            }
            SwitchEvent::Focus => {}
        }
    }
}
