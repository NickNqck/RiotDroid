//! L'état de la fenêtre des comptes et toutes ses décisions, sans disque, sans
//! heure ni dessin : la fenêtre donne des faits et des événements, le modèle
//! rend les effets à exécuter.

use crate::account_ops::typed_confirms;
use crate::accounts::{validate_name, Registry};
use crate::app::NOT_INSTALLED;
use crate::camera_install::InstallState;
use crate::config::Config;
use crate::config_edit::{Advanced, Applies, Change};
use crate::launcher::wording;
use crate::menu::{select_new, CLOSE_PROMPT};
use crate::pc::Pc;
use crate::settings::Settings;
use crate::state::{Phase, State};
use crate::update::Version;
use std::path::Path;

const UNREADABLE: &str = "La liste des comptes est illisible.";
pub const BUSY: &str = "Attends la fin de l'opération en cours.";
const NO_ANDROID: &str = "Android n'est pas encore installé.";
pub const CLOSE_FIRST: &str = "Ferme d'abord Riot Mobile.";
const NO_APP: &str = "Riot Mobile n'est pas encore installé.";
/// La page où l'on trouve le fichier de Riot Mobile (site indépendant).
pub const SITE: &str = "https://www.apkmirror.com/apk/riot-games-inc/league-friends/";

/// Ce qui a été lu sur le disque.
#[derive(Clone, Debug)]
pub struct Facts {
    /// Le registre, ou pourquoi il est illisible.
    pub accounts: Result<Registry, String>,
    pub needs_setup: bool,
    pub state: Option<State>,
    pub camera: Option<InstallState>,
    /// Riot Mobile installé, d'après ce qui a été retenu ; `None` : inconnu.
    pub app: Option<bool>,
    /// `config.toml`, ou pourquoi il est illisible.
    pub config: Result<Config, String>,
}

/// Ce que la fenêtre demande à `riotdroid.exe`, ou au désinstalleur.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Open(String),
    Create(String),
    Remove(String),
    InstallApp,
    Camera,
    Update,
    Setup,
    /// Lancer `Desinstaller.exe`, qui pose lui-même ses questions.
    Uninstall,
    /// Renommer un compte (le registre seulement, Android n'est pas touché).
    Rename {
        account: String,
        new: String,
    },
    /// Créer le raccourci du menu (`None`) ou celui d'un compte.
    Shortcut(Option<String>),
    /// Retirer la webcam.
    CameraRemove,
    /// Éteindre l'émulateur.
    Stop,
    /// Vérifier la machine.
    Doctor,
    /// Fermer Riot Mobile proprement (`riotdroid fermer`), pour rouvrir le compte.
    Restart(String),
}

impl Request {
    /// Vrai si cette demande peut tourner pendant un autre travail ou un compte
    /// ouvert : elle ne touche ni à Android ni au registre.
    pub fn alongside(&self) -> bool {
        matches!(self, Request::Shortcut(_) | Request::Doctor)
    }

    /// Le compte que cette demande ouvre.
    fn opens(&self) -> Option<&str> {
        match self {
            Request::Open(name) | Request::Create(name) => Some(name),
            _ => None,
        }
    }
}

/// Ce qui occupe la fenêtre sous la liste des comptes.
#[derive(Clone, Debug, PartialEq)]
pub enum Screen {
    List,
    /// Le nom saisi pour un nouveau compte.
    Adding(String),
    Removing {
        account: String,
        typed: String,
    },
    /// L'aide pour trouver le fichier de Riot Mobile, à la place de la liste.
    Help,
    /// Le nouveau nom saisi pour un compte.
    Renaming {
        account: String,
        new: String,
    },
    /// Les réglages, à la place de la liste.
    Settings,
    /// Le rapport de « Vérifier l'ordinateur ».
    Report(String),
}

/// La recherche de mise à jour demandée depuis « Réglages ».
#[derive(Clone, Debug, PartialEq)]
pub enum Search {
    Idle,
    Running,
    UpToDate,
    Failed(String),
}

/// L'encadré d'erreur, avec le bouton qui la répare s'il y en a un.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub text: String,
    pub action: Option<Request>,
}

impl Notice {
    fn from_message(message: &str) -> Notice {
        if message.contains(NOT_INSTALLED) {
            Notice {
                text: NO_APP.to_string(),
                action: Some(Request::InstallApp),
            }
        } else {
            Notice {
                text: wording::for_window(message),
                action: None,
            }
        }
    }
}

/// Une version plus récente.
#[derive(Clone, Debug, PartialEq)]
pub struct Available {
    pub version: Version,
    /// Refusée : la ligne du bas seulement, pas de bandeau.
    pub quiet: bool,
}

/// Ce que l'utilisateur fait dans la fenêtre.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Open(String),
    StartAdding,
    NameEdited(String),
    ConfirmAdd,
    StartRemoving(String),
    TypedEdited(String),
    ConfirmRemove,
    Cancel,
    InstallApp,
    ShowHelp,
    OpenSite,
    Camera,
    Update,
    Later,
    Setup,
    Uninstall,
    DismissNotice,
    /// La case « Animations ».
    Animations(bool),
    /// La case « Préparer Android à l'avance ».
    Preload(bool),
    StartRenaming(String),
    RenameEdited(String),
    ConfirmRename,
    ShowSettings,
    /// Un réglage simple, enregistré aussitôt.
    Change(Change),
    /// Une saisie dans « Avancé » (pas encore enregistrée).
    AdvancedEdited(Advanced),
    SaveAdvanced,
    PickFolder,
    StartReset,
    /// Renoncer à la remise à zéro, sans quitter « Réglages ».
    CancelReset,
    ConfirmReset,
    Shortcut(Option<String>),
    CameraRemove,
    Stop,
    Doctor,
    /// Fermer Riot Mobile, puis le rouvrir, pour appliquer un réglage.
    RestartNow,
    SearchUpdate,
}

/// Ce que la fenêtre doit faire après un événement.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Run(Request),
    SkipVersion(Version),
    /// Supprimer `etat.toml`.
    ClearFailure,
    /// Ouvrir `SITE` dans le navigateur.
    OpenSite,
    /// Enregistrer `reglages.toml`.
    SaveSettings(Settings),
    /// Écrire ces réglages dans `config.toml`.
    SaveConfig(Vec<Change>),
    /// Remettre `config.toml` à zéro.
    ResetConfig,
    /// Appliquer les réglages qui valent au prochain démarrage d'Android.
    ApplyConfig,
    /// Choisir un dossier pour Android.
    PickFolder,
    /// Chercher une mise à jour à la demande.
    SearchUpdate,
}

/// Ce qu'une ligne de compte affiche.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RowStatus {
    Idle,
    Starting,
    Opening,
    Open,
    Closing,
}

fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Le message d'échec que porte cet état.
fn message_of(state: Option<&State>) -> Option<&str> {
    state
        .filter(|s| matches!(s.phase, Phase::Failed | Phase::Open))
        .and_then(|s| s.message.as_deref())
}

/// Aucun compte, Android prêt : le champ d'ajout s'ouvre de lui-même.
fn wants_first_account(facts: &Facts) -> bool {
    !facts.needs_setup && matches!(&facts.accounts, Ok(reg) if reg.accounts.is_empty())
}

/// L'erreur d'un programme terminé : de sa dernière ligne « ✘ » à la fin, sans
/// l'invite à fermer la console.
fn error_text(code: i32, output: &str) -> String {
    let lines: Vec<&str> = output.lines().filter(|l| *l != CLOSE_PROMPT).collect();
    match lines.iter().rposition(|l| l.starts_with("✘ ")) {
        Some(start) => lines[start..]
            .join("\n")
            .trim_start_matches("✘ ")
            .trim_end()
            .to_string(),
        None => format!("RiotDroid s'est arrêté (code {code})."),
    }
}

pub struct Model {
    pub facts: Facts,
    pub screen: Screen,
    pub notice: Option<Notice>,
    pub update: Option<Available>,
    /// Les cases de « Réglages » ; la fenêtre les lit à son ouverture.
    pub settings: Settings,
    /// Copie posée par l'installateur : elle peut se désinstaller.
    pub installed: bool,
    /// Un travail lancé par une autre fenêtre, fermée depuis, dure encore.
    pub outside_work: bool,
    /// Programmes lancés et pas encore terminés.
    running: Vec<Request>,
    /// Compte cliqué dont rien n'a encore bougé : un second clic est ignoré.
    clicked: Option<String>,
    /// Dernier compte lancé, ou transmis à un Android qui se prépare, tant que
    /// l'état publié ne le nomme pas.
    pending: Option<String>,
    /// Dernier compte nommé par l'état : la fermeture ne le redit pas.
    last_open: Option<String>,
    /// Message de l'état déjà vu.
    seen: Option<String>,
    /// Message d'ouverture déjà montré dans l'encadré.
    reported: Option<String>,
    /// « Avancé » : la saisie, pas encore enregistrée.
    pub advanced: Advanced,
    /// L'ordinateur, pour les cœurs et la mémoire proposés.
    pub pc: Pc,
    /// Remise à zéro demandée, en attente de confirmation.
    pub resetting: bool,
    /// La recherche de mise à jour demandée depuis « Réglages ».
    pub search: Search,
    /// Un réglage qui ne vaut qu'au prochain démarrage d'Android a changé.
    config_changed: bool,
    /// Compte à rouvrir une fois Riot Mobile fermé (« Redémarrer Android maintenant »).
    reopen: Option<String>,
    /// Un réglage attend le prochain démarrage (Riot Mobile ou Android).
    config_waiting: bool,
}

impl Model {
    pub fn new(facts: Facts) -> Model {
        // Un échec d'avant l'ouverture de la fenêtre n'est pas signalé.
        let advanced = facts
            .config
            .as_ref()
            .map(Advanced::from_config)
            .unwrap_or_default();
        let old_failure = facts
            .state
            .as_ref()
            .filter(|s| s.phase == Phase::Failed)
            .and_then(|s| s.message.clone());
        let mut model = Model {
            screen: if wants_first_account(&facts) {
                Screen::Adding(String::new())
            } else {
                Screen::List
            },
            facts: Facts {
                state: None,
                ..facts.clone()
            },
            notice: None,
            update: None,
            settings: Settings::default(),
            installed: false,
            outside_work: false,
            running: Vec::new(),
            clicked: None,
            pending: None,
            reopen: None,
            last_open: None,
            seen: old_failure,
            reported: None,
            advanced,
            pc: Pc::read(),
            resetting: false,
            search: Search::Idle,
            config_changed: false,
            config_waiting: false,
        };
        model.set_facts(facts);
        model
    }

    pub fn set_facts(&mut self, facts: Facts) {
        let changed = facts.state != self.facts.state;
        if changed {
            self.clicked = None;
        }
        let message = message_of(facts.state.as_ref()).map(str::to_string);
        if message != self.seen {
            // Déjà montré à la fin du programme : pas de second avis.
            if let Some(text) = message.as_ref().filter(|_| message != self.reported) {
                self.notice = Some(Notice::from_message(text));
                self.reported = message.clone();
                self.pending = None;
            }
            self.seen = message.clone();
        }
        if changed && message.is_none() {
            self.reported = None;
        }
        match &facts.state {
            Some(state) if state.phase != Phase::Failed => {
                if let Some(account) = &state.account {
                    if self
                        .pending
                        .as_deref()
                        .is_some_and(|p| same_name(p, account))
                    {
                        self.pending = None;
                    }
                    self.last_open = Some(account.clone());
                } else if state.phase != Phase::Closing {
                    self.last_open = None;
                }
            }
            _ => self.last_open = None,
        }
        // Un compte transmis attend la fin du démarrage d'Android. Sans lui ni
        // programme qui l'ouvre encore, plus rien ne l'ouvrira.
        let warming = matches!(
            facts.state.as_ref().map(|s| s.phase),
            Some(Phase::Warming | Phase::Ready)
        );
        if !warming && !self.running.iter().any(|r| r.opens().is_some()) {
            self.pending = None;
        }

        if let (Screen::Removing { account, .. } | Screen::Renaming { account, .. }, Ok(reg)) =
            (&self.screen, &facts.accounts)
        {
            if reg.find(account).is_none() {
                self.screen = Screen::List;
            }
        }
        if self.screen == Screen::List
            && wants_first_account(&facts)
            && !wants_first_account(&self.facts)
        {
            self.screen = Screen::Adding(String::new());
        }
        self.facts = facts;
    }

    pub fn handle(&mut self, event: Event) -> Option<Effect> {
        match event {
            Event::Open(name) => {
                let waiting = [&self.clicked, &self.pending]
                    .into_iter()
                    .flatten()
                    .any(|other| same_name(other, &name));
                if waiting {
                    return None;
                }
                let effect = self.run(Request::Open(name.clone()))?;
                self.clicked = Some(name);
                Some(effect)
            }
            Event::StartAdding => {
                if self.blocked(&Request::Create(String::new())).is_none() {
                    self.screen = Screen::Adding(String::new());
                }
                None
            }
            Event::NameEdited(text) => {
                if let Screen::Adding(name) = &mut self.screen {
                    *name = text;
                }
                None
            }
            Event::ConfirmAdd => {
                let Screen::Adding(name) = &self.screen else {
                    return None;
                };
                let name = name.clone();
                if !self.can_confirm() {
                    return None;
                }
                let effect = self.run(Request::Create(name.clone()))?;
                self.clicked = Some(name);
                self.screen = Screen::List;
                Some(effect)
            }
            Event::StartRemoving(account) => {
                if self.blocked(&Request::Remove(account.clone())).is_none() {
                    self.screen = Screen::Removing {
                        account,
                        typed: String::new(),
                    };
                }
                None
            }
            Event::TypedEdited(text) => {
                if let Screen::Removing { typed, .. } = &mut self.screen {
                    *typed = text;
                }
                None
            }
            Event::ConfirmRemove => {
                let Screen::Removing { account, .. } = &self.screen else {
                    return None;
                };
                let account = account.clone();
                if !self.can_confirm() {
                    return None;
                }
                let effect = self.run(Request::Remove(account))?;
                self.screen = Screen::List;
                Some(effect)
            }
            Event::Cancel => {
                self.resetting = false;
                match std::mem::replace(&mut self.screen, Screen::List) {
                    Screen::Report(_) => {
                        self.screen = Screen::Settings;
                        None
                    }
                    Screen::Settings => self.leave_settings(),
                    _ => None,
                }
            }
            Event::StartRenaming(account) => {
                let request = Request::Rename {
                    account: account.clone(),
                    new: account.clone(),
                };
                if self.blocked(&request).is_none() {
                    self.screen = Screen::Renaming {
                        new: account.clone(),
                        account,
                    };
                }
                None
            }
            Event::RenameEdited(text) => {
                if let Screen::Renaming { new, .. } = &mut self.screen {
                    *new = text;
                }
                None
            }
            Event::ConfirmRename => {
                let Screen::Renaming { account, new } = &self.screen else {
                    return None;
                };
                let request = Request::Rename {
                    account: account.clone(),
                    new: new.clone(),
                };
                if !self.can_confirm() {
                    return None;
                }
                let effect = self.run(request)?;
                self.screen = Screen::List;
                Some(effect)
            }
            Event::ShowSettings => {
                self.screen = Screen::Settings;
                None
            }
            Event::Change(change) => {
                if self.facts.config.is_err() {
                    return None;
                }
                self.note_applies(std::slice::from_ref(&change));
                Some(Effect::SaveConfig(vec![change]))
            }
            Event::AdvancedEdited(advanced) => {
                self.advanced = advanced;
                None
            }
            Event::SaveAdvanced => {
                if let Some(reason) = self.advanced_blocked() {
                    self.notice = Some(Notice {
                        text: reason.to_string(),
                        action: None,
                    });
                    return None;
                }
                let changes = self.advanced.changes(self.facts.config.as_ref().ok()?)?;
                if changes.is_empty() {
                    return None;
                }
                self.note_applies(&changes);
                Some(Effect::SaveConfig(changes))
            }
            Event::PickFolder => self
                .advanced_blocked()
                .is_none()
                .then_some(Effect::PickFolder),
            Event::StartReset => {
                if self.advanced_blocked().is_none() {
                    self.resetting = true;
                }
                None
            }
            Event::CancelReset => {
                self.resetting = false;
                None
            }
            Event::ConfirmReset => {
                if self.advanced_blocked().is_some() || !self.resetting {
                    return None;
                }
                self.resetting = false;
                Some(Effect::ResetConfig)
            }
            Event::Shortcut(name) => self.run(Request::Shortcut(name)),
            Event::CameraRemove => self.run(Request::CameraRemove),
            Event::Stop => self.run(Request::Stop),
            Event::RestartNow => {
                if !self.config_changed {
                    return None;
                }
                let account = self.open_account()?;
                self.reopen = Some(account.clone());
                self.run(Request::Restart(account))
            }
            Event::Doctor => self.run(Request::Doctor),
            Event::SearchUpdate => {
                if self.search == Search::Running {
                    return None;
                }
                self.search = Search::Running;
                Some(Effect::SearchUpdate)
            }
            Event::InstallApp => {
                let effect = self.run(Request::InstallApp);
                if effect.is_some() && self.screen == Screen::Help {
                    self.screen = Screen::List;
                }
                effect
            }
            Event::ShowHelp => {
                self.screen = Screen::Help;
                None
            }
            Event::OpenSite => Some(Effect::OpenSite),
            Event::Camera => self.run(Request::Camera),
            Event::Update => self.run(Request::Update),
            Event::Setup => self.run(Request::Setup),
            Event::Uninstall => self.run(Request::Uninstall),
            Event::Later => {
                let update = self.update.as_mut().filter(|u| !u.quiet)?;
                update.quiet = true;
                Some(Effect::SkipVersion(update.version))
            }
            Event::DismissNotice => {
                let notice = self.notice.take()?;
                let failure = self
                    .facts
                    .state
                    .as_ref()
                    .filter(|s| s.phase == Phase::Failed)
                    .and_then(|s| s.message.as_deref())
                    .map(Notice::from_message);
                (failure == Some(notice)).then_some(Effect::ClearFailure)
            }
            // Toujours permis : ni un travail ni un compte ouvert n'en dépendent.
            Event::Animations(on) => {
                self.settings.animations = on;
                Some(Effect::SaveSettings(self.settings))
            }
            Event::Preload(on) => {
                self.settings.preload = on;
                Some(Effect::SaveSettings(self.settings))
            }
        }
    }

    fn run(&self, request: Request) -> Option<Effect> {
        self.blocked(&request)
            .is_none()
            .then_some(Effect::Run(request))
    }

    /// Le programme de cette demande est lancé.
    pub fn started(&mut self, request: Request) {
        if let Some(name) = request.opens() {
            // Un nouvel essai : son échec sera montré, même au texte identique.
            self.reported = None;
            let shown = self.facts.state.as_ref().is_some_and(|s| {
                s.phase != Phase::Failed && s.account.as_deref().is_some_and(|a| same_name(a, name))
            });
            self.pending = (!shown).then(|| name.to_string());
        }
        if self
            .notice
            .as_ref()
            .is_some_and(|n| n.action.as_ref() == Some(&request))
        {
            self.notice = None;
        }
        self.running.push(request);
    }

    /// Le programme de cette demande est terminé, avec ce code et cette sortie.
    pub fn finished(&mut self, request: &Request, code: i32, output: &str) {
        self.withdrawn(request);
        if *request == Request::Doctor {
            self.report(output);
            return;
        }
        if matches!(request, Request::Restart(_)) && code != 0 {
            self.reopen = None;
        }
        if matches!(request, Request::Shortcut(_)) && code == 0 {
            self.notice = Some(Notice {
                text: "Le raccourci est sur le bureau.".to_string(),
                action: None,
            });
            self.warnings(output);
            return;
        }
        if let Some(name) = request.opens() {
            let is =
                |waiting: &Option<String>| waiting.as_deref().is_some_and(|w| same_name(w, name));
            if is(&self.clicked) {
                self.clicked = None;
            }
            // Réussi : le compte a pu être transmis à un Android qui se prépare.
            // Il reste attendu, jusqu'à ce que `set_facts` en décide.
            if code != 0 && is(&self.pending) {
                self.pending = None;
            }
        }
        if code == 0 {
            self.warnings(output);
        } else if request.opens().is_some() {
            self.session_failed(code, output);
        } else {
            self.notice = Some(Notice::from_message(&error_text(code, output)));
        }
    }

    /// L'Android démarré à l'avance s'est arrêté après avoir servi à un compte.
    pub fn warm_ended(&mut self, code: i32, output: &str) {
        if code == 0 {
            self.warnings(output);
        } else {
            self.session_failed(code, output);
        }
    }

    /// Cette demande, mise en attente, n'attend plus.
    pub fn withdrawn(&mut self, request: &Request) {
        if let Some(i) = self.running.iter().position(|r| r == request) {
            self.running.remove(i);
        }
    }

    /// Montre les avertissements d'un programme réussi.
    pub fn warnings(&mut self, output: &str) {
        let warnings: Vec<&str> = output
            .lines()
            .filter_map(|l| l.strip_prefix("⚠ "))
            .collect();
        if !warnings.is_empty() {
            self.notice = Some(Notice::from_message(&warnings.join("\n")));
        }
    }

    /// Le rapport de « Vérifier l'ordinateur » : à l'écran, ou dans l'encadré si
    /// une saisie occupe l'écran.
    fn report(&mut self, output: &str) {
        if matches!(self.screen, Screen::List | Screen::Settings) {
            self.screen = Screen::Report(wording::for_window(output));
        } else {
            self.notice = Some(Notice {
                text: wording::for_window(output),
                action: None,
            });
        }
    }

    /// En quittant « Réglages » : Android doit repartir si un réglage l'exige.
    fn leave_settings(&mut self) -> Option<Effect> {
        self.config_waiting = false;
        std::mem::take(&mut self.config_changed).then_some(Effect::ApplyConfig)
    }

    /// Vrai si Riot Mobile est ouvert, s'ouvre ou va s'ouvrir.
    /// Le compte ouvert dans Riot Mobile, s'il y en a un.
    fn open_account(&self) -> Option<String> {
        self.riot_open()
            .then(|| self.facts.state.as_ref()?.account.clone())
            .flatten()
    }

    /// Vrai si « Redémarrer Android maintenant » doit être proposé : un réglage l'attend
    /// et un compte est ouvert.
    pub fn can_restart_now(&self) -> bool {
        self.config_changed
            && self.open_account().is_some()
            && !self
                .running
                .iter()
                .any(|r| matches!(r, Request::Restart(_)))
    }

    /// Une fois Riot Mobile fermé, rend la demande de le rouvrir (une seule fois). Annulée si
    /// un autre compte est ouvert entre-temps.
    pub fn due_reopen(&mut self) -> Option<Effect> {
        let name = self.reopen.clone()?;
        if let Some(open) = self.open_account() {
            if !same_name(&open, &name) {
                self.reopen = None;
            }
            return None;
        }
        if self.riot_open()
            || self
                .running
                .iter()
                .any(|r| matches!(r, Request::Restart(_)))
        {
            return None;
        }
        self.reopen = None;
        self.run(Request::Open(name))
    }

    fn riot_open(&self) -> bool {
        self.facts
            .state
            .as_ref()
            .is_some_and(|s| s.phase.is_session())
            || self.pending.is_some()
            || self.running.iter().any(|r| r.opens().is_some())
    }

    /// Pourquoi « Avancé » ne peut pas être enregistré ou remis à zéro maintenant.
    pub fn advanced_blocked(&self) -> Option<&'static str> {
        self.riot_open().then_some(CLOSE_FIRST)
    }

    /// Retient ce qu'un réglage enregistré exige : Android à redémarrer, ou une
    /// phrase à montrer tant que Riot Mobile est ouvert.
    fn note_applies(&mut self, changes: &[Change]) {
        self.config_changed |= changes
            .iter()
            .any(|c| c.applies() == Applies::AndroidRestart);
        self.config_waiting |= changes.iter().any(|c| c.applies() != Applies::Now);
    }

    /// La phrase sous « Avancé » : les changements attendent le prochain démarrage.
    pub fn change_note(&self) -> Option<&'static str> {
        (self.riot_open() && self.config_waiting)
            .then_some("Ces changements s'appliqueront au prochain démarrage de Riot Mobile.")
    }

    /// La ligne caméra du bas de la fenêtre, si la caméra est active.
    pub fn camera_offer(&self) -> Option<InstallState> {
        match &self.facts.config {
            Ok(cfg) if !cfg.camera => None,
            _ => self.facts.camera,
        }
    }

    /// `config.toml` a été écrit : les faits suivent, « Avancé » garde sa saisie.
    pub fn config_saved(&mut self, cfg: Config) {
        self.facts.config = Ok(cfg);
    }

    /// `config.toml` a été remis à zéro : « Avancé » repart des valeurs d'origine.
    pub fn config_reset(&mut self, cfg: Config) {
        self.advanced = Advanced::from_config(&cfg);
        self.facts.config = Ok(cfg);
    }

    /// Le résultat de la recherche de mise à jour.
    pub fn search_ended(&mut self, search: Search) {
        self.search = search;
    }

    /// Le dossier choisi pour Android : il remplit le champ, sans rien enregistrer.
    pub fn folder_picked(&mut self, folder: &Path) {
        self.advanced.sdk_dir = folder.display().to_string();
    }

    /// L'échec d'un compte est aussi publié dans `etat.toml` : un seul avis.
    fn session_failed(&mut self, code: i32, output: &str) {
        let text = error_text(code, output);
        if self.reported.as_deref() != Some(text.as_str()) {
            self.notice = Some(Notice::from_message(&text));
            self.reported = Some(text);
        }
    }

    /// Vrai si Android peut être démarré à l'avance : le réglage le veut, il est
    /// installé et rien ne s'en sert. Un ancien échec n'occupe rien.
    pub fn may_preload(&self) -> bool {
        self.settings.preload
            && self.facts.accounts.is_ok()
            && !self.facts.needs_setup
            && self
                .facts
                .state
                .as_ref()
                .is_none_or(|s| s.phase == Phase::Failed)
            && !self.outside_work
            && self.running.is_empty()
            && self.pending.is_none()
    }

    /// Où en est l'Android démarré à l'avance.
    pub fn android_text(&self) -> Option<&'static str> {
        match self.facts.state.as_ref()?.phase {
            Phase::Warming => Some("Android se prépare…"),
            Phase::Ready => Some("Android est prêt"),
            _ => None,
        }
    }

    /// Vrai s'il faut mettre en avant l'installation de Riot Mobile : il est
    /// absent, ou rien ne le dit et aucun compte n'a encore servi.
    pub fn app_missing(&self) -> bool {
        let unused = matches!(&self.facts.accounts, Ok(reg) if reg.accounts.is_empty());
        !self.facts.needs_setup && self.facts.app.map_or(unused, |installed| !installed)
    }

    /// Pourquoi cette demande n'est pas permise maintenant.
    pub fn blocked(&self, request: &Request) -> Option<&'static str> {
        if request.alongside() {
            return self.blocked_alongside(request);
        }
        // Désinstaller répare aussi une copie abîmée ou jamais préparée.
        let uninstall = *request == Request::Uninstall;
        if self.facts.accounts.is_err() && !uninstall {
            return Some(UNREADABLE);
        }
        if self.outside_work || self.exclusive_job().is_some() {
            return Some(BUSY);
        }
        if self.facts.needs_setup && *request != Request::Setup && !uninstall {
            return Some(NO_ANDROID);
        }
        let restart = matches!(request, Request::Restart(_));
        (self.riot_open() && request.opens().is_none() && !restart).then_some(CLOSE_FIRST)
    }

    /// Une demande « à côté » n'attend que sa propre fin.
    fn blocked_alongside(&self, request: &Request) -> Option<&'static str> {
        if self.running.contains(request) {
            return Some(BUSY);
        }
        match request {
            Request::Shortcut(Some(_)) if self.facts.accounts.is_err() => Some(UNREADABLE),
            _ => None,
        }
    }

    /// Le travail en cours qui interdit tout le reste.
    fn exclusive_job(&self) -> Option<&Request> {
        self.running
            .iter()
            .find(|r| r.opens().is_none() && !r.alongside())
    }

    pub fn row(&self, account: &str) -> RowStatus {
        let is = |name: &Option<String>| name.as_deref().is_some_and(|n| same_name(n, account));
        if let Some(state) = &self.facts.state {
            let named = match state.phase {
                Phase::Failed => false,
                Phase::Closing if state.account.is_none() => is(&self.last_open),
                _ => is(&state.account),
            };
            if named {
                match state.phase {
                    Phase::Starting => return RowStatus::Starting,
                    Phase::Opening => return RowStatus::Opening,
                    Phase::Open => return RowStatus::Open,
                    Phase::Closing => return RowStatus::Closing,
                    Phase::Warming | Phase::Ready | Phase::Failed => {}
                }
            }
        }
        if is(&self.pending) {
            RowStatus::Starting
        } else {
            RowStatus::Idle
        }
    }

    pub fn busy_text(&self) -> Option<String> {
        let Some(job) = self.exclusive_job() else {
            return self.outside_work.then(|| BUSY.to_string());
        };
        Some(match job {
            Request::Remove(name) => {
                format!("Suppression de « {name} »… (une à deux minutes)")
            }
            Request::InstallApp => "Installation de Riot Mobile… (quelques minutes)".to_string(),
            Request::Camera => "Réponds à la demande de Windows pour la caméra.".to_string(),
            Request::Update => "Mise à jour de RiotDroid…".to_string(),
            Request::Setup => "Préparation d'Android dans la fenêtre noire…".to_string(),
            Request::Uninstall => "Fermeture d'Android avant la désinstallation…".to_string(),
            Request::Rename { account, .. } => format!("Renommage de « {account} »…"),
            Request::CameraRemove => "Réponds à la demande de Windows pour la caméra.".to_string(),
            Request::Stop => "Arrêt d'Android…".to_string(),
            Request::Restart(_) => "Fermeture de Riot Mobile pour redémarrer Android…".to_string(),
            Request::Open(_) | Request::Create(_) | Request::Shortcut(_) | Request::Doctor => {
                return None
            }
        })
    }

    /// L'erreur du nom saisi (écran `Adding`) ; `None` s'il est vide.
    pub fn name_error(&self) -> Option<String> {
        match &self.screen {
            Screen::Adding(name) => {
                if name.is_empty() {
                    return None;
                }
                let checked = match &self.facts.accounts {
                    Ok(reg) => select_new(reg, name).map(|_| ()),
                    Err(_) => validate_name(name),
                };
                checked.err().map(|e| e.to_string())
            }
            Screen::Renaming { account, new } => {
                if new.is_empty() || new == account {
                    return None;
                }
                if let Err(e) = validate_name(new) {
                    return Some(e.to_string());
                }
                match &self.facts.accounts {
                    Ok(reg) if reg.find(new).is_some_and(|a| a.name != *account) => {
                        Some(format!("Le compte « {new} » existe déjà."))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Vrai si la saisie permet de confirmer (écran `Adding` ou `Removing`).
    pub fn can_confirm(&self) -> bool {
        match &self.screen {
            Screen::List | Screen::Help | Screen::Settings | Screen::Report(_) => false,
            Screen::Adding(name) => !name.is_empty() && self.name_error().is_none(),
            Screen::Removing { account, typed } => typed_confirms(typed, account),
            Screen::Renaming { account, new } => {
                new != account && !new.is_empty() && self.name_error().is_none()
            }
        }
    }
}
