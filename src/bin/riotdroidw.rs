//! `riotdroidw.exe` : la fenêtre des comptes, sans terminal. Elle lance
//! `riotdroid.exe`, posé à côté, pour tout ce qu'on lui demande.

// Les essais gardent la console : leurs résultats y sont écrits.
#![cfg_attr(not(test), windows_subsystem = "windows")]

use riotdroid::launcher::args::{parse, Args};
use std::io::Write;

fn main() {
    let code = match parse(std::env::args_os().skip(1)) {
        Args::Version => {
            // Sans terminal ni redirection, il n'y a nulle part où écrire.
            let _ = writeln!(
                std::io::stdout(),
                "riotdroidw {}",
                env!("CARGO_PKG_VERSION")
            );
            0
        }
        Args::Window(account) => open(account),
    };
    std::process::exit(code);
}

#[cfg(not(windows))]
fn open(_account: Option<String>) -> i32 {
    eprintln!("riotdroidw ne marche que sous Windows.");
    1
}

#[cfg(windows)]
use window::open;

/// La fenêtre du système. Tout le reste est dans `app`, essayé partout.
#[cfg(windows)]
mod window {
    use super::app::{largest_png, open_in_first, App, Paths};
    use eframe::egui;
    use riotdroid::desktop::{error_box, focus_window};
    use riotdroid::instance::lock;
    use riotdroid::launcher::view::{self, MIN_SIZE, SIZE, TITLE};
    use riotdroid::prerequis::{pick_app, pick_folder};
    use riotdroid::runner::SystemRunner;
    use std::sync::Arc;

    impl eframe::App for App {
        /// Appelée aussi quand la fenêtre est réduite.
        fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
            if self.tick(ctx) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
            self.draw(ui);
        }
    }

    pub fn open(account: Option<String>) -> i32 {
        match run(account) {
            Ok(()) => 0,
            Err(e) => {
                error_box(&format!("{e:#}"));
                1
            }
        }
    }

    fn run(account: Option<String>) -> anyhow::Result<()> {
        let paths = Paths::find()?;
        // Sans verrou possible (dossier protégé), la fenêtre s'ouvre quand même.
        let lock = match lock(&paths.lock_file()) {
            Ok(None) => {
                let opened = open_in_first(&paths, account.as_deref());
                focus_window(TITLE);
                return opened;
            }
            Ok(lock) => lock,
            Err(_) => None,
        };
        let mut app = App::new(paths, lock, Arc::new(|| pick_app(&SystemRunner)))
            .with_folder_picker(Arc::new(|| pick_folder(&SystemRunner)));
        if let Some(name) = &account {
            app.open_account(name);
        }
        let mut viewport = egui::ViewportBuilder::default()
            .with_inner_size(SIZE)
            .with_min_inner_size(MIN_SIZE);
        let icon = largest_png(include_bytes!("../../assets/riotdroid.ico"))
            .and_then(|png| eframe::icon_data::from_png_bytes(png).ok());
        if let Some(icon) = icon {
            viewport = viewport.with_icon(icon);
        }
        let options = eframe::NativeOptions {
            viewport,
            ..Default::default()
        };
        eframe::run_native(
            TITLE,
            options,
            Box::new(|cc| {
                view::style(&cc.egui_ctx);
                app.search_update(&cc.egui_ctx, false);
                Ok(Box::new(app))
            }),
        )
        .map_err(|e| {
            let cause = e.to_string();
            anyhow::anyhow!(
                "La fenêtre de RiotDroid n'a pas pu s'ouvrir : {}. Tu peux utiliser la \
                 commande « riotdroid » dans un terminal.",
                cause.trim_end_matches('.')
            )
        })
    }
}

/// La boucle de la fenêtre, sans le système qui l'affiche.
#[cfg_attr(not(windows), allow(dead_code))]
mod app {
    use anyhow::Context as _;
    use egui::{Context, Ui};
    use riotdroid::accounts::accounts_path;
    use riotdroid::camera_install::InstallState;
    use riotdroid::config::{default_config_path, Config};
    use riotdroid::config_edit::{self, Change};
    use riotdroid::desktop::{allow_foreground, open_url};
    use riotdroid::installation::{installed_dir, UNINSTALLER};
    use riotdroid::instance::{instance_path, is_open, lock};
    use riotdroid::launcher::facts::{camera_state, read_facts, Sources};
    use riotdroid::launcher::jobs::{lock_within, Job, Warm};
    use riotdroid::launcher::model::{
        Available, Effect, Event, Facts, Model, Notice, Request, Search, BUSY, CLOSE_FIRST, SITE,
    };
    use riotdroid::launcher::view;
    use riotdroid::settings::{settings_path, Settings};
    use riotdroid::state::{self, state_path, Phase, Publisher};
    use riotdroid::update::{self, Offer, Version};
    use std::fs::File;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::mpsc::{self, Receiver, TryRecvError};
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    const CONSOLE_PROGRAM: &str = "riotdroid.exe";
    /// Pause entre deux lectures du disque.
    const REFRESH: Duration = Duration::from_millis(500);
    /// Attente maximale de la recherche de mise à jour.
    const SEARCH: Duration = Duration::from_secs(15);

    /// Essai de `travail.lock` par une seconde fenêtre.
    const WORK_TRY: Duration = Duration::from_millis(500);
    /// Attente maximale d'un `riotdroid.exe` lancé : qu'il tienne `travail.lock`,
    /// ou qu'il publie son état.
    const HANDOVER: Duration = Duration::from_secs(5);
    const HANDOVER_PAUSE: Duration = Duration::from_millis(20);

    /// Demande le fichier de Riot Mobile ; annulé : `None`.
    pub type Pick = Arc<dyn Fn() -> anyhow::Result<Option<PathBuf>> + Send + Sync>;

    /// Les fichiers et les programmes de la fenêtre.
    pub struct Paths {
        pub sources: Sources,
        /// `config.toml`.
        pub config: PathBuf,
        /// Dossier de `comptes.toml`.
        pub config_dir: PathBuf,
        /// `reglages.toml`.
        pub settings: PathBuf,
        /// `riotdroid.exe`.
        pub console: PathBuf,
        /// Ce programme. Lu au départ : une mise à jour change son nom.
        pub window: PathBuf,
    }

    impl Paths {
        pub fn find() -> anyhow::Result<Paths> {
            const NO_DIR: &str = "Dossier de configuration introuvable.";
            let accounts = accounts_path().context(NO_DIR)?;
            let window = std::env::current_exe()?;
            Ok(Paths {
                config: default_config_path(),
                config_dir: accounts.parent().context(NO_DIR)?.to_path_buf(),
                settings: settings_path().context(NO_DIR)?,
                console: window.with_file_name(CONSOLE_PROGRAM),
                window,
                sources: Sources {
                    accounts,
                    state: state_path().context(NO_DIR)?,
                    instance: instance_path().context(NO_DIR)?,
                },
            })
        }

        pub fn lock_file(&self) -> PathBuf {
            self.config_dir.join("fenetre.lock")
        }

        /// Tenu par `riotdroid.exe` pendant un travail qui interdit tout le reste.
        pub fn work_file(&self) -> PathBuf {
            self.config_dir.join("travail.lock")
        }

        pub fn uninstaller(&self) -> PathBuf {
            self.window.with_file_name(UNINSTALLER)
        }

        fn facts(&self, camera: Option<InstallState>) -> Facts {
            match Config::load_or_default(&self.config) {
                Ok(cfg) => read_facts(&self.sources, &cfg, camera),
                // Sans configuration, rien ne peut être lancé : l'erreur prend la
                // place de la liste et bloque tout, jusqu'à la correction du fichier.
                Err(e) => Facts {
                    accounts: Err(format!("{e:#}")),
                    needs_setup: false,
                    state: state::read(&self.sources.state, &self.sources.instance),
                    camera: None,
                    app: None,
                    config: Err(format!("{e:#}")),
                },
            }
        }

        fn phase(&self) -> Option<Phase> {
            state::read(&self.sources.state, &self.sources.instance).map(|state| state.phase)
        }

        /// Vrai si un RiotDroid annonce un compte ouvert, qui s'ouvre ou se ferme.
        fn riot_open(&self) -> bool {
            self.phase().is_some_and(Phase::is_session)
        }

        fn camera(&self) -> Option<InstallState> {
            let cfg = Config::load_or_default(&self.config).ok()?;
            camera_state(&cfg)
        }

        /// Supprime `etat.toml` s'il annonce un échec, déjà vu ou d'avant
        /// l'ouverture ; un RiotDroid ouvert depuis garde le sien.
        fn clear_failure(&self) {
            let sources = &self.sources;
            let failed = state::read(&sources.state, &sources.instance)
                .is_some_and(|state| state.phase == Phase::Failed);
            if failed {
                Publisher::new(sources.state.clone()).clear();
            }
        }

        /// Supprime les programmes d'avant la mise à jour. Sans `riotdroid.exe`,
        /// son ancien est le seul qui marche : tout est gardé.
        fn clean_old(&self) {
            if self.console.is_file() {
                update::clean_old(&self.console);
                update::clean_old(&self.window);
            }
        }
    }

    /// Une fenêtre des comptes est déjà ouverte : lance seulement le compte
    /// demandé, s'il existe et si Android est prêt. Pendant un travail de la
    /// première fenêtre, rien : elle affiche déjà lequel (`busy_text`).
    pub fn open_in_first(paths: &Paths, account: Option<&str>) -> anyhow::Result<()> {
        if account.is_none() {
            return Ok(());
        }
        // Gardé jusqu'à ce que RiotDroid annonce son démarrage : aucun travail ne
        // commence entre-temps.
        let _work = match lock_within(&paths.work_file(), WORK_TRY) {
            Ok(None) => return Ok(()),
            Ok(work) => work,
            // Sans verrou possible (dossier protégé), comme pour la fenêtre.
            Err(_) => None,
        };
        let facts = paths.facts(None);
        let (Some(name), Ok(registry), false) = (account, &facts.accounts, facts.needs_setup)
        else {
            return Ok(());
        };
        if let Some(account) = registry.find(name) {
            allow_foreground();
            let request = Request::Open(account.name.clone());
            let mut job = Job::start(&paths.console, request, None, None)?;
            wait_for(&mut job, || paths.riot_open());
            // Transmis à un Android prêt : ce programme a fini avant que l'état
            // nomme le compte, et un travail pourrait encore commencer.
            let deadline = Instant::now() + HANDOVER;
            while job.poll().is_some_and(|(code, _)| code == 0)
                && paths.phase() == Some(Phase::Ready)
                && Instant::now() < deadline
            {
                thread::sleep(HANDOVER_PAUSE);
            }
        }
        Ok(())
    }

    /// Attend `ready`, la fin de `job` ou `HANDOVER`.
    fn wait_for(job: &mut Job, ready: impl Fn() -> bool) {
        let deadline = Instant::now() + HANDOVER;
        while !ready() && job.poll().is_none() && Instant::now() < deadline {
            thread::sleep(HANDOVER_PAUSE);
        }
    }

    /// La mise à jour à proposer, si `latest` est plus récente que ce programme.
    fn available(config_dir: &Path, latest: Version, asked: bool) -> Option<Available> {
        // Demandée : la version refusée est dite aussi.
        let skipped = if asked {
            None
        } else {
            update::skipped(config_dir)
        };
        let quiet = match update::offer(update::current(), latest, skipped) {
            Offer::Nothing => return None,
            Offer::Ask => false,
            Offer::Remind => true,
        };
        Some(Available {
            version: latest,
            quiet,
        })
    }

    /// La plus grande image PNG d'un fichier `.ico`.
    pub fn largest_png(ico: &[u8]) -> Option<&[u8]> {
        let number = |at: usize| {
            let bytes = ico.get(at..at + 4)?.try_into().ok()?;
            usize::try_from(u32::from_le_bytes(bytes)).ok()
        };
        let count = usize::from(*ico.get(4)?);
        (0..count)
            .filter_map(|i| {
                // En-tête de 6 octets, puis 16 par image : sa taille est au
                // huitième, sa place au douzième.
                let entry = 6 + 16 * i;
                let start = number(entry + 12)?;
                ico.get(start..start.checked_add(number(entry + 8)?)?)
            })
            .filter(|image| image.starts_with(b"\x89PNG"))
            .max_by_key(|image| image.len())
    }

    /// La réponse d'une recherche : la mise à jour trouvée, ou la raison de l'échec.
    type Found = Result<Option<Available>, String>;

    pub struct App {
        paths: Paths,
        model: Model,
        camera: Option<InstallState>,
        jobs: Vec<Job>,
        /// Android démarré à l'avance ; détruit avec la fenêtre, il s'éteint.
        warm: Option<Warm>,
        /// Un compte s'est ouvert dans cet Android : sa fin est à montrer.
        warm_used: bool,
        /// Android est à préparer dès que rien ne s'en sert.
        preload_due: bool,
        /// Le dernier réglage « Préparer Android à l'avance ».
        preload: bool,
        /// Le travail affiché qui attend qu'Android soit prêt, ou éteint.
        queued: Option<(Request, Option<PathBuf>)>,
        pick: Pick,
        /// La réponse attendue du choix de fichier ouvert.
        picking: Option<Receiver<anyhow::Result<Option<PathBuf>>>>,
        /// Le choix d'un dossier pour Android, comme `pick`.
        pick_folder: Pick,
        /// La réponse attendue du choix de dossier.
        picking_folder: Option<Receiver<anyhow::Result<Option<PathBuf>>>>,
        /// La recherche de mise à jour en cours : demandée depuis « Réglages » ou
        /// au démarrage.
        searching: Option<(bool, Receiver<Found>)>,
        read_at: Instant,
        /// Le désinstalleur est lancé : la fenêtre se ferme pour lui.
        closing: bool,
        /// `fenetre.lock` : une seule fenêtre des comptes.
        lock: Option<File>,
    }

    impl App {
        pub fn new(paths: Paths, lock: Option<File>, pick: Pick) -> App {
            let outside_work = is_open(&paths.work_file());
            // Une mise à jour en cours peut avoir besoin des anciens programmes.
            if !outside_work {
                paths.clean_old();
            }
            paths.clear_failure();
            let camera = paths.camera();
            let mut model = Model::new(paths.facts(camera));
            model.outside_work = outside_work;
            model.settings = Settings::load(&paths.settings);
            model.installed = installed_dir(&paths.window).is_some();
            App {
                preload: model.settings.preload,
                model,
                paths,
                camera,
                jobs: Vec::new(),
                warm: None,
                warm_used: false,
                preload_due: true,
                queued: None,
                pick,
                picking: None,
                pick_folder: Arc::new(|| -> anyhow::Result<Option<PathBuf>> { Ok(None) }),
                picking_folder: None,
                searching: None,
                read_at: Instant::now(),
                closing: false,
                lock,
            }
        }

        /// Le choix de dossier d'Android, pour la fenêtre réelle et les tests.
        pub fn with_folder_picker(mut self, pick: Pick) -> App {
            self.pick_folder = pick;
            self
        }

        /// Ouvre le compte demandé par un raccourci.
        pub fn open_account(&mut self, name: &str) {
            let Ok(registry) = &self.model.facts.accounts else {
                return;
            };
            match registry.find(name).map(|account| account.name.clone()) {
                Some(name) => {
                    if let Some(Effect::Run(request)) = self.model.handle(Event::Open(name)) {
                        self.submit(request, None);
                    }
                }
                None => self.notify(format!("Compte « {name} » inconnu.")),
            }
        }

        /// Cherche une mise à jour dans un fil à part. Au démarrage, seulement si
        /// `maj = true` et si cette copie vient de l'installateur ; demandée depuis
        /// « Réglages », toujours, et sa réponse est dite, même pour une version
        /// refusée avant. Sans réseau, au démarrage, rien n'est dit.
        pub fn search_update(&mut self, ctx: &Context, asked: bool) {
            let wanted =
                asked || Config::load_or_default(&self.paths.config).is_ok_and(|cfg| cfg.maj);
            if !wanted || installed_dir(&self.paths.window).is_none() {
                return;
            }
            let config_dir = self.paths.config_dir.clone();
            self.searching = Some((
                asked,
                in_background(ctx, move || {
                    Some(match update::fetch_latest(&update::releases(), SEARCH) {
                        Ok(latest) => Ok(available(&config_dir, latest.version, asked)),
                        Err(e) => Err(format!("{e:#}")),
                    })
                }),
            ));
        }

        /// Reçoit la réponse de la recherche en cours, si elle est arrivée.
        fn follow_search(&mut self) {
            let Some((asked, receiver)) = &self.searching else {
                return;
            };
            let found = match receiver.try_recv() {
                Err(TryRecvError::Empty) => return,
                // Le fil s'est arrêté sans répondre.
                Err(TryRecvError::Disconnected) => {
                    Err("La recherche s'est arrêtée sans réponse.".to_string())
                }
                Ok(found) => found,
            };
            let asked = *asked;
            self.searching = None;
            match (asked, found) {
                (true, Ok(Some(update))) => {
                    self.model.update = Some(update);
                    self.model.search_ended(Search::Idle);
                }
                (true, Ok(None)) => self.model.search_ended(Search::UpToDate),
                (true, Err(e)) => self.model.search_ended(Search::Failed(e)),
                (false, Ok(Some(update))) => self.model.update = Some(update),
                (false, _) => {}
            }
        }

        /// Suit les fils, les programmes lancés et les fichiers. Vrai si la fenêtre
        /// mise à jour ou le désinstalleur vient d'être lancé : celle-ci doit se
        /// fermer.
        pub fn tick(&mut self, ctx: &Context) -> bool {
            if self.closing {
                return true;
            }
            ctx.request_repaint_after(REFRESH);
            self.follow_search();
            self.follow_picking();
            if self.read_at.elapsed() < REFRESH {
                return false;
            }
            let updated = self.follow_jobs();
            self.follow_warm();
            self.follow_outside_work();
            self.model.set_facts(self.paths.facts(self.camera));
            if let Some(effect) = self.model.due_reopen() {
                self.execute(effect, ctx);
            }
            self.read_at = Instant::now();
            if updated && self.relaunch() {
                return true;
            }
            self.follow_queue();
            if self.closing {
                return true;
            }
            self.follow_preload();
            false
        }

        pub fn draw(&mut self, ui: &mut Ui) {
            let events = view::show(ui, &self.model);
            if !events.is_empty() {
                // Dessinée avant l'événement : l'image suivante en montre l'effet.
                ui.ctx().request_repaint();
            }
            for event in events {
                if let Some(effect) = self.model.handle(event) {
                    self.execute(effect, ui.ctx());
                }
            }
        }

        fn execute(&mut self, effect: Effect, ctx: &Context) {
            match effect {
                // Le fichier d'abord : sans lui, `riotdroid install` est refusé.
                Effect::Run(Request::InstallApp) => self.pick_file(ctx),
                Effect::Run(request) => self.submit(request, None),
                Effect::SkipVersion(version) => {
                    if let Err(e) = update::skip(&self.paths.config_dir, version) {
                        self.notify(format!("{e:#}"));
                    }
                }
                Effect::ClearFailure => self.paths.clear_failure(),
                Effect::SaveSettings(settings) => {
                    if settings.preload != self.preload {
                        self.preload = settings.preload;
                        self.preload_due = settings.preload;
                        if !settings.preload {
                            self.release_android();
                        }
                    }
                    if let Err(e) = settings.save(&self.paths.settings) {
                        self.notify(format!(
                            "Les réglages n'ont pas pu être enregistrés : {e:#}"
                        ));
                    }
                }
                Effect::OpenSite => {
                    allow_foreground();
                    if open_url(SITE).is_err() {
                        self.notify(format!(
                            "Impossible d'ouvrir le navigateur. L'adresse est : {SITE}"
                        ));
                    }
                }
                Effect::SaveConfig(changes) => self.save_config(&changes),
                Effect::ResetConfig => self.reset_config(),
                Effect::ApplyConfig => self.apply_config(),
                Effect::PickFolder => self.pick_folder_window(ctx),
                Effect::SearchUpdate => self.search_update(ctx, true),
            }
        }

        /// Ouvre le choix du fichier de Riot Mobile, un seul à la fois.
        fn pick_file(&mut self, ctx: &Context) {
            if self.picking.is_some() {
                return;
            }
            allow_foreground();
            let pick = self.pick.clone();
            self.picking = Some(in_background(ctx, move || Some(pick())));
        }

        fn follow_picking(&mut self) {
            self.follow_folder();
            let Some(answer) = &self.picking else {
                return;
            };
            let answer = match answer.try_recv() {
                Err(TryRecvError::Empty) => return,
                // Le fil s'est arrêté sans réponse : comme un choix annulé.
                Err(TryRecvError::Disconnected) => Ok(None),
                Ok(answer) => answer,
            };
            self.picking = None;
            match answer {
                Ok(None) => {}
                // Un compte a pu être ouvert pendant le choix.
                Ok(Some(file)) => match self.model.blocked(&Request::InstallApp) {
                    Some(reason) => self.notify(reason.to_string()),
                    None => self.submit(Request::InstallApp, Some(file)),
                },
                Err(e) => self.failed(&Request::InstallApp, &e),
            }
        }

        /// Le dossier choisi remplit « Avancé » ; rien n'est écrit.
        fn follow_folder(&mut self) {
            let Some(answer) = &self.picking_folder else {
                return;
            };
            let answer = match answer.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Ok(None),
                Ok(answer) => answer,
            };
            self.picking_folder = None;
            match answer {
                Ok(Some(folder)) => self.model.folder_picked(&folder),
                Ok(None) => {}
                Err(e) => self.notify(format!("{e:#}")),
            }
        }

        /// Ouvre le choix du dossier d'Android, un seul à la fois.
        fn pick_folder_window(&mut self, ctx: &Context) {
            if self.picking_folder.is_some() {
                return;
            }
            allow_foreground();
            let pick = self.pick_folder.clone();
            self.picking_folder = Some(in_background(ctx, move || Some(pick())));
        }

        /// Écrit les réglages simples, puis les relit : c'est le fichier qui fait foi.
        fn save_config(&mut self, changes: &[Change]) {
            match config_edit::save(&self.paths.config, changes) {
                Ok(()) => {
                    self.camera = self.paths.camera();
                    self.reload_config();
                }
                Err(e) => self.notify(format!(
                    "Les réglages n'ont pas pu être enregistrés : {e:#}"
                )),
            }
        }

        fn reset_config(&mut self) {
            match config_edit::reset(&self.paths.config) {
                Ok(()) => {
                    self.camera = self.paths.camera();
                    match Config::load_or_default(&self.paths.config) {
                        Ok(cfg) => self.model.config_reset(cfg),
                        Err(e) => self.notify(format!("{e:#}")),
                    }
                }
                Err(e) => self.notify(format!(
                    "Les réglages n'ont pas pu être remis à zéro : {e:#}"
                )),
            }
        }

        /// Relit `config.toml` dans la fenêtre.
        fn reload_config(&mut self) {
            match Config::load_or_default(&self.paths.config) {
                Ok(cfg) => self.model.config_saved(cfg),
                Err(e) => self.notify(format!("{e:#}")),
            }
        }

        /// Quitter « Réglages » : Android repart une seule fois, pour les réglages
        /// qui valent au démarrage. Un compte ouvert garde le sien.
        fn apply_config(&mut self) {
            if !self.session_running() {
                self.release_android();
                self.preload_due = true;
            }
        }

        /// Lance `request`, ou l'affiche et la met en attente tant qu'Android
        /// n'est pas prêt pour elle.
        fn submit(&mut self, request: Request, file: Option<PathBuf>) {
            // Redémarrer ferme le compte ouvert : rien à attendre.
            let restart = matches!(request, Request::Restart(_));
            if !opens(&request) && !request.alongside() && !restart {
                self.model.set_facts(self.paths.facts(self.camera));
                if self.model.blocked(&request).is_none() && self.must_wait(&request) {
                    if !uses_android(&request) {
                        self.release_android();
                    }
                    self.model.started(request.clone());
                    self.queued = Some((request, file));
                    return;
                }
            }
            self.start(request, file.as_deref());
        }

        /// Vrai si `request` échouerait sur l'Android démarré à l'avance, dans
        /// son état actuel : il démarre, s'arrête, ou doit d'abord s'arrêter.
        fn must_wait(&self, request: &Request) -> bool {
            let phase = self.model.facts.state.as_ref().map(|s| s.phase);
            match phase {
                // Rendu, ou laissé par une fenêtre fermée : il va s'éteindre.
                Some(Phase::Ready) if uses_android(request) => {
                    self.warm.as_ref().is_none_or(Warm::is_released)
                }
                Some(Phase::Warming | Phase::Ready | Phase::Closing) => true,
                _ => self.warm.is_some(),
            }
        }

        /// Lance le travail en attente dès qu'il le peut. Un compte ouvert
        /// entre-temps l'annule.
        fn follow_queue(&mut self) {
            let Some((request, _)) = &self.queued else {
                return;
            };
            let cancelled = self.session_running();
            if !cancelled && (self.model.outside_work || self.must_wait(request)) {
                return;
            }
            let Some((request, file)) = self.queued.take() else {
                return;
            };
            self.model.withdrawn(&request);
            if cancelled {
                self.failed(&request, &anyhow::anyhow!(CLOSE_FIRST));
            } else {
                // Android est peut-être éteint : à refaire, même si rien ne part. Éteindre
                // Android ne le rallume pas.
                if request != Request::Stop {
                    self.preload_due = true;
                }
                self.start(request, file.as_deref());
            }
        }

        /// Vrai si un compte est ouvert ou s'ouvre. La fermeture ne compte pas :
        /// c'est aussi celle d'un Android qui n'a servi à personne.
        fn session_running(&self) -> bool {
            self.model
                .facts
                .state
                .as_ref()
                .is_some_and(|s| s.phase.is_session() && s.phase != Phase::Closing)
        }

        /// Démarre Android à l'avance s'il le faut, une seule fois : ni un échec
        /// ni la fermeture de Riot Mobile ne le redemandent.
        fn follow_preload(&mut self) {
            if !self.preload_due {
                return;
            }
            let held = self.warm.as_ref().is_some_and(|w| !w.is_released());
            if held || self.session_running() {
                self.preload_due = false;
            } else if self.warm.is_none() && self.model.may_preload() {
                self.preload_due = false;
                self.warm_used = false;
                // Personne ne l'a demandé : « Ouvrir » dira l'erreur.
                self.warm = Warm::start(&self.paths.console).ok();
            }
        }

        /// Suit l'Android démarré à l'avance. Sa fin n'est montrée que s'il a
        /// servi à un compte ; l'échec d'un compte demandé est dans `etat.toml`.
        fn follow_warm(&mut self) {
            let Some(warm) = &mut self.warm else {
                return;
            };
            self.warm_used |= self
                .model
                .facts
                .state
                .as_ref()
                .is_some_and(|s| s.phase.is_session() && s.account.is_some());
            if let Some((code, output)) = warm.poll() {
                self.warm = None;
                if self.warm_used {
                    self.model.warm_ended(code, &output);
                }
            }
        }

        fn release_android(&mut self) {
            if let Some(warm) = &mut self.warm {
                warm.release();
            }
        }

        /// Lance `riotdroid.exe` pour `request`.
        fn start(&mut self, request: Request, file: Option<&Path>) {
            if opens(&request) {
                self.preload_due = false;
                allow_foreground();
                let job = Job::start(&self.paths.console, request.clone(), file, None);
                return self.follow(request, job);
            }
            // Vérifier, raccourcis, redémarrer : sans verrou de travail, qui refuserait
            // un compte ouvert.
            if request.alongside() || matches!(request, Request::Restart(_)) {
                if let Some(reason) = self.model.blocked(&request) {
                    return self.notify(reason.to_string());
                }
                allow_foreground();
                let job = Job::start(&self.paths.console, request.clone(), file, None);
                return self.follow(request, job);
            }
            let path = self.paths.work_file();
            let held = match lock(&path) {
                // Une seconde fenêtre est en train de lancer un compte.
                Ok(None) => return self.failed(&request, &anyhow::anyhow!(BUSY)),
                Ok(held) => held,
                Err(_) => None,
            };
            // Elle a pu finir de le lancer depuis la dernière lecture.
            self.model.set_facts(self.paths.facts(self.camera));
            if let Some(reason) = self.model.blocked(&request) {
                return self.notify(reason.to_string());
            }
            allow_foreground();
            if request == Request::Uninstall {
                return self.uninstall(request);
            }
            let mut job = Job::start(&self.paths.console, request.clone(), file, Some(&path));
            let lockable = held.is_some();
            drop(held);
            // La fenêtre ne peut pas se fermer avant qu'il ait pris le verrou.
            if let (Ok(job), true) = (&mut job, lockable) {
                wait_for(job, || is_open(&path));
            }
            self.follow(request, job);
        }

        /// Lance le désinstalleur, qui refuse de travailler tant que cette fenêtre
        /// est ouverte.
        fn uninstall(&mut self, request: Request) {
            match Job::start(&self.paths.uninstaller(), request.clone(), None, None) {
                Ok(_) => self.closing = true,
                Err(e) => self.failed(&request, &e),
            }
        }

        fn follow(&mut self, request: Request, job: anyhow::Result<Job>) {
            match job {
                Ok(job) => {
                    self.model.started(request);
                    self.jobs.push(job);
                }
                Err(e) => self.failed(&request, &e),
            }
        }

        /// Rien n'a été lancé : le modèle montre la cause, lue sur la ligne « ✘ ».
        /// `started` d'abord : sans lui, la même erreur ne serait pas montrée une
        /// seconde fois.
        fn failed(&mut self, request: &Request, error: &anyhow::Error) {
            self.model.started(request.clone());
            self.model.finished(request, 1, &format!("✘ {error:#}"));
        }

        fn notify(&mut self, text: String) {
            self.model.notice = Some(Notice { text, action: None });
        }

        /// Signale au modèle les programmes terminés. Vrai après une mise à jour
        /// réussie.
        fn follow_jobs(&mut self) -> bool {
            let mut ended = Vec::new();
            self.jobs.retain_mut(|job| match job.poll() {
                Some((code, output)) => {
                    ended.push((job.request.clone(), code, output));
                    false
                }
                None => true,
            });
            let mut updated = false;
            for (request, code, output) in &ended {
                self.model.finished(request, *code, output);
                // Éteindre Android ne doit pas le rallumer tout de suite.
                self.preload_due |=
                    !opens(request) && !request.alongside() && *request != Request::Stop;
                updated |= *request == Request::Update && *code == 0;
            }
            if !ended.is_empty() {
                self.camera = self.paths.camera();
            }
            updated
        }

        /// `travail.lock` tenu sans travail d'ici : celui d'une fenêtre fermée
        /// depuis, ou une seconde fenêtre qui lance un compte.
        fn follow_outside_work(&mut self) {
            // Un Android rendu tient aussi ce verrou, le temps d'annoncer son arrêt.
            let ours = self.jobs.iter().any(|job| !opens(&job.request))
                || self.warm.as_ref().is_some_and(Warm::is_released);
            let before = self.model.outside_work;
            self.model.outside_work = !ours && is_open(&self.paths.work_file());
            if before && !self.model.outside_work {
                // C'était peut-être l'installation de la caméra.
                self.camera = self.paths.camera();
            }
        }

        /// Lance la fenêtre mise à jour, qui prend le verrou à son tour. Faux si
        /// elle ne démarre pas : celle-ci reste, avec l'erreur.
        fn relaunch(&mut self) -> bool {
            self.model.update = None;
            self.lock = None;
            allow_foreground();
            let launched = Command::new(&self.paths.window).spawn().map(drop);
            if let Err(e) = &launched {
                self.lock = lock(&self.paths.lock_file()).ok().flatten();
                self.notify(format!(
                    "RiotDroid est à jour, mais n'a pas pu être relancé : ouvre-le de nouveau ({e})."
                ));
            }
            launched.is_ok()
        }
    }

    /// Vrai si cette demande ouvre un compte ; toute autre interdit le reste.
    fn opens(request: &Request) -> bool {
        matches!(request, Request::Open(_) | Request::Create(_))
    }

    /// Vrai si ce travail se sert d'un Android déjà prêt. Les autres demandent
    /// qu'il soit éteint.
    fn uses_android(request: &Request) -> bool {
        matches!(
            request,
            Request::Remove(_) | Request::InstallApp | Request::Rename { .. }
        )
    }

    /// Fait `work` dans un fil à part, puis réveille la fenêtre. Sans résultat, la
    /// réponse ne vient jamais.
    fn in_background<T: Send + 'static>(
        ctx: &Context,
        work: impl FnOnce() -> Option<T> + Send + 'static,
    ) -> Receiver<T> {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            if let Some(result) = work() {
                // La fenêtre a pu se fermer entre-temps.
                let _ = sender.send(result);
            }
            ctx.request_repaint();
        });
        receiver
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn icon_is_the_largest_png() {
            let ico = include_bytes!("../../assets/riotdroid.ico");
            let png = largest_png(ico).unwrap();
            // Largeur et hauteur, en tête du bloc IHDR.
            assert_eq!(png[16..24], [0, 0, 1, 0, 0, 0, 1, 0]);
            assert_eq!(largest_png(&ico[..40]), None);
            assert_eq!(largest_png(b""), None);
        }

        #[test]
        fn refused_version_is_quiet() {
            let tmp = tempfile::tempdir().unwrap();
            let newer = Version(99, 0, 0);
            assert_eq!(available(tmp.path(), update::current(), false), None);
            assert!(!available(tmp.path(), newer, false).unwrap().quiet);
            update::skip(tmp.path(), newer).unwrap();
            assert!(available(tmp.path(), newer, false).unwrap().quiet);
        }

        #[test]
        fn asked_search_tells_a_refused_version() {
            let tmp = tempfile::tempdir().unwrap();
            let newer = Version(99, 0, 0);
            update::skip(tmp.path(), newer).unwrap();
            // Demandée depuis « Réglages » : la version refusée est proposée.
            assert!(!available(tmp.path(), newer, true).unwrap().quiet);
        }
    }

    /// Avec un faux `riotdroid.exe`, un script qui note ses arguments.
    #[cfg(all(test, unix))]
    mod flow_tests {
        use super::*;
        use riotdroid::avd::{avd_dir, avd_home};
        use riotdroid::config_edit::Change;
        use riotdroid::launcher::model::{RowStatus, Search};
        use riotdroid::sdk::SdkPaths;
        use riotdroid::state::State;
        use std::os::unix::fs::PermissionsExt;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Mutex, PoisonError};
        use tempfile::TempDir;

        /// Un script encore ouvert en écriture ne se lance pas : un autre essai
        /// qui lance le sien au même moment en hériterait.
        static SPAWN: Mutex<()> = Mutex::new(());

        fn script(path: &Path, body: &str) {
            std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(path, PermissionsExt::from_mode(0o755)).unwrap();
        }

        /// Un dossier avec le compte « Test » et un SDK complet ou absent.
        fn folder(ready: bool, body: &str) -> (TempDir, Paths) {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path();
            std::fs::write(
                dir.join("comptes.toml"),
                "[[compte]]\nnom = \"Test\"\nutilisateur = 10\n",
            )
            .unwrap();
            let sdk = dir.join("sdk");
            std::fs::write(
                dir.join("config.toml"),
                format!("sdk_dir = {:?}\nmaj = false\n", sdk.to_str().unwrap()),
            )
            .unwrap();
            // Android à l'avance a ses propres essais (`warm_folder`).
            std::fs::write(dir.join("reglages.toml"), "prechargement = false\n").unwrap();
            if ready {
                ready_sdk(&sdk);
            }
            script(
                &dir.join(CONSOLE_PROGRAM),
                // Comme le vrai, il tient `travail.lock` si la fenêtre le lui donne.
                &format!(
                    "if [ -n \"$RIOTDROID_TRAVAIL\" ]; then exec 9>>\"$RIOTDROID_TRAVAIL\"; flock 9; fi\n\
                     echo \"$@\" >> \"$(dirname \"$0\")/appels\"\n{body}"
                ),
            );
            let paths = paths_of(dir);
            (tmp, paths)
        }

        fn paths_of(dir: &Path) -> Paths {
            Paths {
                sources: Sources {
                    accounts: dir.join("comptes.toml"),
                    state: dir.join("etat.toml"),
                    instance: dir.join("instance.toml"),
                },
                config: dir.join("config.toml"),
                config_dir: dir.to_path_buf(),
                settings: dir.join("reglages.toml"),
                console: dir.join(CONSOLE_PROGRAM),
                window: dir.join("riotdroidw.exe"),
            }
        }

        fn ready_sdk(sdk: &Path) {
            let cfg = Config {
                sdk_dir: sdk.to_path_buf(),
                ..Config::default()
            };
            let paths = SdkPaths::new(sdk);
            for file in [
                paths.sdkmanager,
                paths.emulator,
                avd_dir(&cfg).join("config.ini"),
                avd_home(&cfg).join("riotdroid.ini"),
            ] {
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, "").unwrap();
            }
        }

        fn no_pick() -> Pick {
            Arc::new(|| panic!("aucun fichier à choisir"))
        }

        /// Une fenêtre de choix qui répond quand l'essai le veut.
        struct Dialog {
            opened: Arc<AtomicUsize>,
            answer: mpsc::Sender<anyhow::Result<Option<PathBuf>>>,
        }

        fn dialog() -> (Dialog, Pick) {
            let (answer, answers) = mpsc::channel();
            let answers = Mutex::new(answers);
            let opened = Arc::new(AtomicUsize::new(0));
            let count = opened.clone();
            let pick = Arc::new(move || {
                count.fetch_add(1, Ordering::SeqCst);
                answers.lock().unwrap().recv().unwrap()
            });
            (Dialog { opened, answer }, pick)
        }

        /// Fait tourner la boucle jusqu'à `done`, et rend si la fenêtre se ferme.
        fn run_until(app: &mut App, done: impl Fn(&App) -> bool) -> bool {
            let ctx = Context::default();
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                let close = app.tick(&ctx);
                if close || done(app) {
                    return close;
                }
                assert!(Instant::now() < deadline, "la boucle n'aboutit pas");
                thread::sleep(Duration::from_millis(20));
            }
        }

        fn send(app: &mut App, event: Event) {
            if let Some(effect) = app.model.handle(event) {
                app.execute(effect, &Context::default());
            }
        }

        fn calls(dir: &TempDir) -> Vec<String> {
            std::fs::read_to_string(dir.path().join("appels"))
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect()
        }

        fn notice(app: &App) -> Option<&str> {
            app.model.notice.as_ref().map(|n| n.text.as_str())
        }

        #[test]
        fn saved_change_is_read_back() {
            let (dir, paths) = folder(true, "");
            let mut app = App::new(paths, None, no_pick());
            send(&mut app, Event::Change(Change::Gpu("angle".into())));
            let saved = Config::load_or_default(&dir.path().join("config.toml")).unwrap();
            assert_eq!(saved.gpu, "angle");
            assert_eq!(app.model.facts.config.as_ref().unwrap().gpu, "angle");
            assert_eq!(notice(&app), None);
        }

        #[test]
        fn leaving_settings_restarts_the_warm_android_once() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = warm_folder("");
            android_is_ready(&dir);
            let mut app = App::new(paths, None, no_pick());
            run_until(&mut app, |app| in_phase(app, Phase::Ready));
            send(&mut app, Event::ShowSettings);
            send(&mut app, Event::Change(Change::Gpu("angle".into())));
            send(&mut app, Event::Change(Change::FlipFrames(true)));
            send(&mut app, Event::Cancel);
            run_until(&mut app, |_| calls(&dir).len() == 3);
            settle(&mut app);
            assert_eq!(calls(&dir), ["prechauffe", "fin", "prechauffe"]);
        }

        #[test]
        fn settings_never_touch_an_open_account() {
            let (dir, paths) = folder(true, "");
            publish(&dir, Phase::Open, Some("Test"));
            // Riot Mobile tient son verrou d'instance : il est bien ouvert.
            let _open = lock(&paths.sources.instance).unwrap();
            let mut app = App::new(paths, None, no_pick());
            send(&mut app, Event::ShowSettings);
            send(&mut app, Event::Change(Change::Gpu("angle".into())));
            send(&mut app, Event::Cancel);
            settle(&mut app);
            assert!(calls(&dir).is_empty());
            assert!(in_phase(&app, Phase::Open));
        }

        #[test]
        fn stop_is_not_followed_by_a_preload() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = warm_folder("");
            android_is_ready(&dir);
            let mut app = App::new(paths, None, no_pick());
            run_until(&mut app, |app| in_phase(app, Phase::Ready));
            send(&mut app, Event::Stop);
            run_until(&mut app, |_| calls(&dir).len() == 3);
            settle(&mut app);
            assert_eq!(calls(&dir), ["prechauffe", "fin", "stop"]);
        }

        #[test]
        fn rename_waits_for_a_warming_android_then_runs_without_stopping_it() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = warm_folder("");
            let mut app = App::new(paths, None, no_pick());
            run_until(&mut app, |app| in_phase(app, Phase::Warming));
            send(&mut app, Event::StartRenaming("Test".into()));
            send(&mut app, Event::RenameEdited("Autre".into()));
            send(&mut app, Event::ConfirmRename);
            settle(&mut app);
            assert!(!calls(&dir).iter().any(|c| c.starts_with("compte renommer")));
            android_is_ready(&dir);
            run_until(&mut app, |_| {
                calls(&dir)
                    .iter()
                    .any(|c| c == "compte renommer -- Test Autre")
            });
            assert!(!calls(&dir).iter().any(|c| c == "fin"));
        }

        #[test]
        fn doctor_runs_without_the_work_lock_and_with_an_open_account() {
            let (dir, paths) = folder(true, "");
            publish(&dir, Phase::Open, Some("Test"));
            let work = lock(&paths.work_file()).unwrap();
            assert!(work.is_some());
            let mut app = App::new(paths, None, no_pick());
            send(&mut app, Event::Doctor);
            run_until(&mut app, |app| app.jobs.is_empty());
            assert_eq!(calls(&dir), ["doctor"]);
            assert_eq!(notice(&app), None);
        }

        #[test]
        fn broken_config_can_be_reset_and_the_list_comes_back() {
            let (dir, paths) = folder(true, "");
            std::fs::write(dir.path().join("config.toml"), "sdk_dir = [\n").unwrap();
            let mut app = App::new(paths, None, no_pick());
            assert!(app.model.facts.config.is_err());
            send(&mut app, Event::ShowSettings);
            send(&mut app, Event::StartReset);
            send(&mut app, Event::ConfirmReset);
            run_until(&mut app, |app| app.model.facts.accounts.is_ok());
            assert!(app.model.facts.config.is_ok());
            assert!(dir.path().join("config.toml.ancien").is_file());
        }

        #[test]
        fn folder_choice_fills_the_field_without_saving() {
            let (dir, paths) = folder(true, "");
            let before = std::fs::read_to_string(dir.path().join("config.toml")).unwrap();
            let pick: Pick = Arc::new(|| Ok(Some(PathBuf::from("D:\\Android"))));
            let mut app = App::new(paths, None, no_pick()).with_folder_picker(pick);
            send(&mut app, Event::PickFolder);
            run_until(&mut app, |app| app.picking_folder.is_none());
            assert_eq!(app.model.advanced.sdk_dir, "D:\\Android");
            let after = std::fs::read_to_string(dir.path().join("config.toml")).unwrap();
            assert_eq!(before, after);
        }

        #[test]
        fn asked_search_tells_a_failure_and_an_up_to_date_answer() {
            let (_dir, paths) = folder(true, "");
            let mut app = App::new(paths, None, no_pick());
            let (sender, receiver) = mpsc::channel();
            sender.send(Err("pas de réseau".to_string())).unwrap();
            app.searching = Some((true, receiver));
            app.model.search = Search::Running;
            app.follow_search();
            assert_eq!(app.model.search, Search::Failed("pas de réseau".into()));

            let (sender, receiver) = mpsc::channel();
            sender.send(Ok(None)).unwrap();
            app.searching = Some((true, receiver));
            app.model.search = Search::Running;
            app.follow_search();
            assert_eq!(app.model.search, Search::UpToDate);
        }

        #[test]
        fn settings_are_read_at_opening_and_saved_on_click() {
            let (dir, paths) = folder(true, "");
            let file = dir.path().join("reglages.toml");
            std::fs::write(&file, "animations = false\n").unwrap();
            let mut app = App::new(paths, None, no_pick());
            assert!(!app.model.settings.animations);
            send(&mut app, Event::Preload(false));
            let saved = Settings::load(&file);
            assert_eq!((saved.animations, saved.preload), (false, false));
            assert_eq!(notice(&app), None);
        }

        #[test]
        fn unsaved_settings_are_told() {
            let (dir, paths) = folder(true, "");
            // Un dossier à la place du fichier : l'écriture échoue.
            std::fs::remove_file(dir.path().join("reglages.toml")).unwrap();
            std::fs::create_dir(dir.path().join("reglages.toml")).unwrap();
            let mut app = App::new(paths, None, no_pick());
            send(&mut app, Event::Animations(false));
            let text = notice(&app).unwrap();
            assert!(
                text.starts_with("Les réglages n'ont pas pu être enregistrés"),
                "{text}"
            );
        }

        #[test]
        fn requested_account_is_launched_with_its_exact_name() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = folder(true, "");
            let mut app = App::new(paths, None, no_pick());
            app.open_account("test");
            assert_eq!(app.model.row("Test"), RowStatus::Starting);
            run_until(&mut app, |app| app.jobs.is_empty());
            assert_eq!(calls(&dir), ["--compte=Test"]);
            assert_eq!(notice(&app), None);
        }

        #[test]
        fn unknown_account_is_told_and_opens_nothing() {
            let (dir, paths) = folder(true, "");
            let mut app = App::new(paths, None, no_pick());
            app.open_account("X");
            assert_eq!(notice(&app), Some("Compte « X » inconnu."));
            assert!(app.jobs.is_empty());
            assert!(calls(&dir).is_empty());
        }

        #[test]
        fn second_window_launches_only_a_known_account_when_android_is_ready() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = folder(true, "");
            open_in_first(&paths, None).unwrap();
            open_in_first(&paths, Some("X")).unwrap();
            open_in_first(&paths, Some("test")).unwrap();
            let deadline = Instant::now() + Duration::from_secs(20);
            while calls(&dir).is_empty() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(calls(&dir), ["--compte=Test"]);

            // Le programme absent serait une erreur : rien n'est donc lancé.
            let (_dir, paths) = folder(false, "");
            std::fs::remove_file(&paths.console).unwrap();
            open_in_first(&paths, Some("Test")).unwrap();
        }

        #[test]
        fn second_window_launches_nothing_during_exclusive_work() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = folder(true, "");
            let work = lock(&paths.work_file()).unwrap();
            assert!(work.is_some());
            // Sans programme, le moindre lancement serait une erreur.
            let hidden = dir.path().join("cache.exe");
            std::fs::rename(&paths.console, &hidden).unwrap();
            open_in_first(&paths, Some("Test")).unwrap();
            std::fs::rename(&hidden, &paths.console).unwrap();
            assert!(calls(&dir).is_empty());

            drop(work);
            open_in_first(&paths, Some("Test")).unwrap();
            let deadline = Instant::now() + Duration::from_secs(20);
            while calls(&dir).is_empty() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(calls(&dir), ["--compte=Test"]);
        }

        #[test]
        fn exclusive_work_holds_its_lock_until_it_ends() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            for (event, end) in [(Event::Camera, "exit 0"), (Event::Update, "exit 1")] {
                let (_dir, paths) = folder(true, &format!("sleep 1; {end}"));
                let file = paths.work_file();
                let mut app = App::new(paths, None, no_pick());
                send(&mut app, event);
                assert!(lock(&file).unwrap().is_none());
                assert!(app.model.busy_text().is_some());
                run_until(&mut app, |app| app.jobs.is_empty());
                assert!(lock(&file).unwrap().is_some());
            }
        }

        #[test]
        fn work_survives_its_window() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            // Le travail dure tant que ce fichier existe.
            let (dir, paths) = folder(
                true,
                "while [ -e \"$(dirname \"$0\")/dure\" ]; do sleep 0.05; done",
            );
            let lasting = dir.path().join("dure");
            std::fs::write(&lasting, "").unwrap();
            let old = paths.window.with_file_name("riotdroidw.ancien.exe");
            std::fs::write(&old, "").unwrap();
            let file = paths.work_file();
            let reopened = paths_of(dir.path());
            let mut app = App::new(paths, None, no_pick());
            std::fs::write(&old, "").unwrap();
            send(&mut app, Event::Camera);
            drop(app);

            // La fenêtre rouverte refuse tout, même le compte d'un raccourci, et
            // garde l'ancien programme, utile si une mise à jour échoue.
            let mut app = App::new(reopened, None, no_pick());
            app.open_account("Test");
            send(&mut app, Event::Open("Test".to_string()));
            send(&mut app, Event::Update);
            assert!(app.jobs.is_empty());
            assert_eq!(
                app.model.blocked(&Request::Open("Test".to_string())),
                Some(BUSY)
            );
            assert_eq!(app.model.busy_text().as_deref(), Some(BUSY));
            assert!(old.exists());
            open_in_first(&paths_of(dir.path()), Some("Test")).unwrap();
            assert_eq!(calls(&dir), ["camera installer"]);

            std::fs::remove_file(&lasting).unwrap();
            run_until(&mut app, |app| app.model.busy_text().is_none());
            assert!(lock(&file).unwrap().is_some());
            send(&mut app, Event::Open("Test".to_string()));
            assert_eq!(app.jobs.len(), 1);
            run_until(&mut app, |app| app.jobs.is_empty());
            assert_eq!(calls(&dir), ["camera installer", "--compte=Test"]);
        }

        #[test]
        fn work_cannot_slip_in_after_a_second_launch() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            // Comme le vrai : il prend son verrou, puis annonce son démarrage.
            let (dir, paths) = folder(
                true,
                "cd \"$(dirname \"$0\")\"; sleep 0.3; exec 8>>instance.lock; flock 8\n\
                 echo 'phase = \"demarrage\"' > neuf; mv neuf etat.toml; sleep 1",
            );
            let mut app = App::new(paths, None, no_pick());
            open_in_first(&paths_of(dir.path()), Some("Test")).unwrap();
            assert!(dir.path().join("etat.toml").exists());
            // La première fenêtre n'a encore rien relu.
            send(&mut app, Event::Camera);
            assert_eq!(notice(&app), Some("Ferme d'abord Riot Mobile."));
            assert!(app.jobs.is_empty());
            assert_eq!(calls(&dir), ["--compte=Test"]);
        }

        #[test]
        fn opening_an_account_is_not_exclusive() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (_dir, paths) = folder(true, "sleep 1");
            let file = paths.work_file();
            let mut app = App::new(paths, None, no_pick());
            send(&mut app, Event::Open("Test".to_string()));
            assert_eq!(app.jobs.len(), 1);
            assert!(lock(&file).unwrap().is_some());
        }

        #[test]
        fn work_that_does_not_start_releases_its_lock() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (_dir, paths) = folder(true, "");
            std::fs::remove_file(&paths.console).unwrap();
            let file = paths.work_file();
            let mut app = App::new(paths, None, no_pick());
            send(&mut app, Event::Camera);
            assert!(notice(&app).unwrap().starts_with("Impossible de lancer"));
            assert!(lock(&file).unwrap().is_some());
        }

        #[test]
        fn work_waits_for_a_second_window_that_is_launching() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = folder(true, "");
            let file = paths.work_file();
            let mut app = App::new(paths, None, no_pick());
            let held = lock(&file).unwrap();
            send(&mut app, Event::Camera);
            assert_eq!(notice(&app), Some(BUSY));
            assert!(app.jobs.is_empty() && calls(&dir).is_empty());
            drop(held);
        }

        #[test]
        fn one_file_dialog_then_one_installation() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = folder(true, "");
            let (dialog, pick) = dialog();
            let mut app = App::new(paths, None, pick);
            send(&mut app, Event::InstallApp);
            send(&mut app, Event::InstallApp);
            // Rien n'est lancé tant qu'aucun fichier n'est choisi.
            assert!(app.jobs.is_empty());
            dialog.answer.send(Ok(Some("/a b.apkm".into()))).unwrap();
            run_until(&mut app, |app| app.picking.is_none());
            assert_eq!(app.jobs.len(), 1);
            run_until(&mut app, |app| app.jobs.is_empty());
            assert_eq!(dialog.opened.load(Ordering::SeqCst), 1);
            assert_eq!(calls(&dir), ["install -- /a b.apkm"]);
        }

        #[test]
        fn cancelled_dialog_launches_nothing_and_can_be_reopened() {
            let (dir, paths) = folder(true, "");
            let (dialog, pick) = dialog();
            let mut app = App::new(paths, None, pick);
            for _ in 0..2 {
                send(&mut app, Event::InstallApp);
                dialog.answer.send(Ok(None)).unwrap();
                run_until(&mut app, |app| app.picking.is_none());
            }
            assert_eq!(dialog.opened.load(Ordering::SeqCst), 2);
            assert!(app.jobs.is_empty() && calls(&dir).is_empty());
            assert_eq!(notice(&app), None);

            send(&mut app, Event::InstallApp);
            dialog.answer.send(Err(anyhow::anyhow!("refus"))).unwrap();
            run_until(&mut app, |app| app.picking.is_none());
            assert_eq!(notice(&app), Some("refus"));
        }

        #[test]
        fn account_opened_during_the_dialog_stops_the_installation() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = folder(true, "sleep 2");
            let (dialog, pick) = dialog();
            let mut app = App::new(paths, None, pick);
            send(&mut app, Event::InstallApp);
            send(&mut app, Event::Open("Test".to_string()));
            dialog.answer.send(Ok(Some("/a.apk".into()))).unwrap();
            run_until(&mut app, |app| app.picking.is_none());
            assert_eq!(notice(&app), Some("Ferme d'abord Riot Mobile."));
            run_until(&mut app, |app| app.jobs.is_empty());
            assert_eq!(calls(&dir), ["--compte=Test"]);
        }

        #[test]
        fn failed_launch_shows_its_cause_and_can_be_retried() {
            let (_dir, paths) = folder(true, "");
            std::fs::remove_file(&paths.console).unwrap();
            let mut app = App::new(paths, None, no_pick());
            for _ in 0..2 {
                app.model.notice = None;
                send(&mut app, Event::Open("Test".to_string()));
                let text = notice(&app).expect("la cause");
                assert!(text.starts_with("Impossible de lancer"), "{text}");
                assert_eq!(app.model.row("Test"), RowStatus::Idle);
            }
        }

        #[test]
        fn old_failure_is_deleted_at_the_start() {
            let (_dir, paths) = folder(true, "");
            let file = paths.sources.state.clone();
            Publisher::new(file.clone()).publish(&State {
                phase: Phase::Failed,
                account: Some("Test".to_string()),
                message: Some("ancien".to_string()),
            });
            let app = App::new(paths, None, no_pick());
            assert!(!file.exists());
            assert_eq!(notice(&app), None);
        }

        #[test]
        fn unreadable_config_blocks_everything_until_it_is_fixed() {
            let (_dir, paths) = folder(true, "");
            let config = paths.config.clone();
            let good = std::fs::read_to_string(&config).unwrap();
            std::fs::write(&config, "camera = 3").unwrap();
            let mut app = App::new(paths, None, no_pick());
            app.open_account("Test");
            assert!(app.jobs.is_empty());
            let error = app.model.facts.accounts.as_ref().unwrap_err();
            assert!(error.starts_with("Configuration invalide"), "{error}");
            for request in [Request::Open("Test".to_string()), Request::Setup] {
                assert!(app.model.blocked(&request).is_some());
            }
            std::fs::write(&config, good).unwrap();
            run_until(&mut app, |app| app.model.facts.accounts.is_ok());
        }

        #[test]
        fn update_gives_the_lock_to_the_new_window() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = folder(true, "");
            let witness = dir.path().join("nouvelle");
            script(&paths.window, &format!("touch '{}'", witness.display()));
            let file = paths.lock_file();
            let held = lock(&file).unwrap();
            assert!(held.is_some());
            let mut app = App::new(paths, held, no_pick());
            send(&mut app, Event::Update);
            assert!(run_until(&mut app, |_| false));
            assert!(lock(&file).unwrap().is_some());
            let deadline = Instant::now() + Duration::from_secs(20);
            while !witness.exists() {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(calls(&dir), ["maj"]);
        }

        #[test]
        fn window_that_does_not_restart_stays_with_its_lock() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (_dir, paths) = folder(true, "");
            let file = paths.lock_file();
            let held = lock(&file).unwrap();
            let mut app = App::new(paths, held, no_pick());
            send(&mut app, Event::Update);
            assert!(!run_until(&mut app, |app| app.model.notice.is_some()));
            assert!(notice(&app).unwrap().contains("ouvre-le de nouveau"));
            assert!(lock(&file).unwrap().is_none());
        }

        #[test]
        fn failed_update_keeps_the_window() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (_dir, paths) = folder(true, "echo '✘ Serveur absent' >&2; exit 1");
            let mut app = App::new(paths, None, no_pick());
            send(&mut app, Event::Update);
            assert!(!run_until(&mut app, |app| app.jobs.is_empty()));
            assert_eq!(notice(&app), Some("Serveur absent"));
        }

        #[test]
        fn unopened_site_gives_its_address() {
            let (_tmp, paths) = folder(true, "");
            let mut app = App::new(paths, None, no_pick());
            app.execute(Effect::OpenSite, &Context::default());
            let notice = app.model.notice.unwrap();
            assert!(notice.text.contains(SITE), "{}", notice.text);
        }

        /// Le faux `prechauffe`, jusqu'à `$end`. Il publie son état comme le vrai
        /// et note sa fin. L'essai dit quand Android est prêt (fichier `pret`) ;
        /// comme le vrai, il finit de démarrer avant de regarder son entrée.
        fn warm_body(end: &str, other: &str) -> String {
            format!(
                "cd \"$(dirname \"$0\")\"\n\
                 phase() {{ echo \"phase = \\\"$1\\\"\" > neuf; mv neuf etat.toml; }}\n\
                 if [ \"$1\" = prechauffe ]; then\n\
                 exec 8>>instance.lock; flock 8; phase prechauffage\n\
                 while [ -e instance.lock ] && [ ! -e pret ]; do sleep 0.02; done\n\
                 phase pret; {end}; phase fermeture; sleep 0.7\n\
                 echo fin >> appels; rm etat.toml; exit 0\n\
                 fi\n{other}"
            )
        }

        /// Comme `folder`, avec le réglage coché et un faux `prechauffe`.
        fn warm_folder(other: &str) -> (TempDir, Paths) {
            let (dir, paths) = folder(true, &warm_body("cat", other));
            std::fs::remove_file(&paths.settings).unwrap();
            (dir, paths)
        }

        fn android_is_ready(dir: &TempDir) {
            std::fs::write(dir.path().join("pret"), "").unwrap();
        }

        fn in_phase(app: &App, phase: Phase) -> bool {
            app.model.facts.state.as_ref().map(|s| s.phase) == Some(phase)
        }

        /// Laisse à la fenêtre le temps de lancer ce qu'elle ne devrait pas.
        fn settle(app: &mut App) {
            let end = Instant::now() + 3 * REFRESH;
            run_until(app, |_| Instant::now() >= end);
        }

        fn publish(dir: &TempDir, phase: Phase, account: Option<&str>) {
            Publisher::new(dir.path().join("etat.toml")).publish(&State {
                phase,
                account: account.map(str::to_string),
                message: None,
            });
        }

        #[test]
        fn opens_with_android_warming() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = warm_folder("sleep 2");
            let mut app = App::new(paths, None, no_pick());
            run_until(&mut app, |app| in_phase(app, Phase::Warming));
            android_is_ready(&dir);
            run_until(&mut app, |app| in_phase(app, Phase::Ready));
            settle(&mut app);
            assert_eq!(calls(&dir), ["prechauffe"]);
            // Fermée, elle rend le tube : Android s'éteint.
            drop(app);
            wait_calls(&dir, &["prechauffe", "fin"]);

            // Ouverte par un raccourci : le compte seulement.
            let (dir, paths) = warm_folder("sleep 1");
            let mut app = App::new(paths, None, no_pick());
            app.open_account("Test");
            run_until(&mut app, |app| app.jobs.is_empty());
            settle(&mut app);
            assert_eq!(calls(&dir), ["--compte=Test"]);
        }

        /// Attend que les programmes aient noté exactement ces lignes.
        fn wait_calls(dir: &TempDir, expected: &[&str]) {
            let deadline = Instant::now() + Duration::from_secs(20);
            while calls(dir) != expected {
                assert!(Instant::now() < deadline, "{:?}", calls(dir));
                thread::sleep(Duration::from_millis(20));
            }
        }

        #[test]
        fn install_waits_until_android_is_ready() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = warm_folder("");
            let pick: Pick = Arc::new(|| Ok(Some("/a.apk".into())));
            let mut app = App::new(paths, None, pick);
            run_until(&mut app, |app| in_phase(app, Phase::Warming));
            send(&mut app, Event::InstallApp);
            run_until(&mut app, |app| app.picking.is_none());
            let text = "Installation de Riot Mobile… (quelques minutes)";
            assert_eq!(app.model.busy_text().as_deref(), Some(text));
            settle(&mut app);
            assert_eq!(calls(&dir), ["prechauffe"]);
            assert_eq!(app.model.busy_text().as_deref(), Some(text));

            android_is_ready(&dir);
            run_until(&mut app, |app| app.model.busy_text().is_none());
            // Android sert encore : il n'est ni éteint ni relancé.
            settle(&mut app);
            assert_eq!(calls(&dir), ["prechauffe", "install -- /a.apk"]);
            assert_eq!(notice(&app), None);
        }

        #[test]
        fn removal_uses_a_ready_android_at_once() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = warm_folder("");
            android_is_ready(&dir);
            let mut app = App::new(paths, None, no_pick());
            run_until(&mut app, |app| in_phase(app, Phase::Ready));
            app.execute(
                Effect::Run(Request::Remove("Test".to_string())),
                &Context::default(),
            );
            assert_eq!(app.jobs.len(), 1);
            run_until(&mut app, |app| app.jobs.is_empty());
            assert_eq!(calls(&dir), ["prechauffe", "compte supprimer -- Test"]);
        }

        #[test]
        fn removal_waits_for_an_android_that_is_stopping() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = warm_folder("");
            android_is_ready(&dir);
            let mut app = App::new(paths, None, no_pick());
            run_until(&mut app, |app| in_phase(app, Phase::Ready));
            // Décochée juste avant : l'état dit encore « prêt ».
            app.release_android();
            app.preload = false;
            app.model.settings.preload = false;
            app.execute(
                Effect::Run(Request::Remove("Test".to_string())),
                &Context::default(),
            );
            assert!(app.jobs.is_empty() && app.model.busy_text().is_some());
            run_until(&mut app, |app| app.model.busy_text().is_none());
            let expected = ["prechauffe", "fin", "compte supprimer -- Test"];
            assert_eq!(calls(&dir), expected);
        }

        #[test]
        fn update_stops_android_first() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = warm_folder("exit 1");
            let mut app = App::new(paths, None, no_pick());
            run_until(&mut app, |app| in_phase(app, Phase::Warming));
            send(&mut app, Event::Update);
            let text = "Mise à jour de RiotDroid…";
            assert_eq!(app.model.busy_text().as_deref(), Some(text));
            settle(&mut app);
            assert_eq!(calls(&dir), ["prechauffe"]);
            android_is_ready(&dir);
            run_until(&mut app, |app| app.model.busy_text().is_none());
            assert_eq!(calls(&dir)[..3], ["prechauffe", "fin", "maj"]);
            // Ratée : Android est de nouveau préparé.
            run_until(&mut app, |_| calls(&dir).len() == 4);
            assert_eq!(calls(&dir)[3], "prechauffe");
        }

        /// Pose un faux désinstalleur, qui note son lancement et ses arguments.
        fn uninstaller(paths: &Paths) {
            script(
                &paths.uninstaller(),
                "echo \"desinstalle $#\" >> \"$(dirname \"$0\")/appels\"",
            );
        }

        fn wait_for_call(dir: &TempDir, call: &str) {
            let deadline = Instant::now() + Duration::from_secs(20);
            while !calls(dir).iter().any(|c| c == call) {
                assert!(Instant::now() < deadline, "{call} : jamais lancé");
                thread::sleep(Duration::from_millis(20));
            }
        }

        #[test]
        fn uninstall_launches_the_uninstaller_and_closes() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = folder(true, "");
            assert!(
                !App::new(paths_of(dir.path()), None, no_pick())
                    .model
                    .installed
            );
            uninstaller(&paths);
            let mut app = App::new(paths, None, no_pick());
            assert!(app.model.installed);
            send(&mut app, Event::Uninstall);
            assert!(run_until(&mut app, |_| false));
            wait_for_call(&dir, "desinstalle 0");
            assert_eq!(calls(&dir), ["desinstalle 0"]);
        }

        #[test]
        fn uninstall_stops_android_first_then_closes() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = warm_folder("");
            uninstaller(&paths);
            let mut app = App::new(paths, None, no_pick());
            run_until(&mut app, |app| in_phase(app, Phase::Warming));
            send(&mut app, Event::Uninstall);
            assert!(app.model.busy_text().is_some());
            settle(&mut app);
            assert_eq!(calls(&dir), ["prechauffe"]);
            android_is_ready(&dir);
            assert!(run_until(&mut app, |_| false));
            wait_for_call(&dir, "desinstalle 0");
            assert_eq!(calls(&dir), ["prechauffe", "fin", "desinstalle 0"]);
        }

        #[test]
        fn uninstaller_that_does_not_start_keeps_the_window() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (_dir, paths) = folder(true, "");
            uninstaller(&paths);
            let file = paths.uninstaller();
            let mut app = App::new(paths, None, no_pick());
            std::fs::remove_file(file).unwrap();
            send(&mut app, Event::Uninstall);
            assert!(notice(&app).unwrap().contains("Impossible de lancer"));
            let end = Instant::now() + 3 * REFRESH;
            assert!(!run_until(&mut app, |_| Instant::now() >= end));
        }

        #[test]
        fn camera_stops_a_ready_android_first() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = warm_folder("");
            android_is_ready(&dir);
            let mut app = App::new(paths, None, no_pick());
            run_until(&mut app, |app| in_phase(app, Phase::Ready));
            send(&mut app, Event::Camera);
            assert!(app.model.busy_text().is_some());
            run_until(&mut app, |app| app.model.busy_text().is_none());
            assert_eq!(notice(&app), None);
            assert_eq!(calls(&dir)[..3], ["prechauffe", "fin", "camera installer"]);
        }

        #[test]
        fn unchecking_releases_android() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = warm_folder("");
            android_is_ready(&dir);
            let mut app = App::new(paths, None, no_pick());
            run_until(&mut app, |app| in_phase(app, Phase::Ready));
            // L'autre case n'y change rien.
            send(&mut app, Event::Animations(false));
            settle(&mut app);
            assert_eq!(calls(&dir), ["prechauffe"]);
            send(&mut app, Event::Preload(false));
            run_until(&mut app, |app| {
                calls(&dir).len() == 2 && app.model.facts.state.is_none()
            });
            settle(&mut app);
            assert_eq!(calls(&dir), ["prechauffe", "fin"]);
            assert_eq!(notice(&app), None);
        }

        #[test]
        fn checking_again_starts_it() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = warm_folder("");
            std::fs::write(&paths.settings, "prechargement = false\n").unwrap();
            android_is_ready(&dir);
            let mut app = App::new(paths, None, no_pick());
            settle(&mut app);
            assert!(calls(&dir).is_empty());
            send(&mut app, Event::Animations(false));
            settle(&mut app);
            assert!(calls(&dir).is_empty());
            send(&mut app, Event::Preload(true));
            run_until(&mut app, |app| in_phase(app, Phase::Ready));
            // Décochée puis recochée aussitôt : l'ancien finit d'abord.
            send(&mut app, Event::Preload(false));
            send(&mut app, Event::Preload(true));
            run_until(&mut app, |_| calls(&dir).len() == 3);
            assert_eq!(calls(&dir), ["prechauffe", "fin", "prechauffe"]);
        }

        #[test]
        fn failed_preload_is_not_retried() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = folder(
                true,
                "[ \"$1\" = prechauffe ] && { echo '✘ Port pris' >&2; exit 1; }; exit 0",
            );
            std::fs::remove_file(&paths.settings).unwrap();
            let mut app = App::new(paths, None, no_pick());
            run_until(&mut app, |_| !calls(&dir).is_empty());
            settle(&mut app);
            settle(&mut app);
            assert_eq!(calls(&dir), ["prechauffe"]);
            assert_eq!(notice(&app), None);

            send(&mut app, Event::Camera);
            settle(&mut app);
            settle(&mut app);
            assert_eq!(
                calls(&dir),
                ["prechauffe", "camera installer", "prechauffe"]
            );
            assert_eq!(notice(&app), None);

            // « Ouvrir » marche encore, sans nouvel essai ensuite.
            send(&mut app, Event::Open("Test".to_string()));
            settle(&mut app);
            assert_eq!(calls(&dir).len(), 4);
        }

        #[test]
        fn closing_riot_mobile_does_not_warm_again() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            // Celui-ci sert à un compte : il finit quand l'essai le dit.
            let session = "while [ -e instance.lock ] && [ ! -e fini ]; do sleep 0.02; done";
            let (dir, paths) = folder(true, &warm_body(session, ""));
            std::fs::remove_file(&paths.settings).unwrap();
            android_is_ready(&dir);
            let mut app = App::new(paths, None, no_pick());
            run_until(&mut app, |app| in_phase(app, Phase::Ready));
            send(&mut app, Event::Open("Test".to_string()));
            assert_eq!(app.model.row("Test"), RowStatus::Starting);
            run_until(&mut app, |app| app.jobs.is_empty());
            assert_eq!(app.model.row("Test"), RowStatus::Starting);
            publish(&dir, Phase::Open, Some("Test"));
            run_until(&mut app, |app| app.model.row("Test") == RowStatus::Open);
            std::fs::write(dir.path().join("fini"), "").unwrap();
            run_until(&mut app, |app| app.model.facts.state.is_none());
            settle(&mut app);
            assert_eq!(calls(&dir), ["prechauffe", "--compte=Test", "fin"]);
        }

        /// « Redémarrer Android maintenant » : l'Android démarré à l'avance est celui
        /// du compte ouvert, il ne doit pas faire attendre la demande.
        #[test]
        fn restart_closes_the_open_account_even_when_it_was_warmed() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let session = "while [ -e instance.lock ] && [ ! -e fini ]; do sleep 0.02; done";
            // Comme le vrai : `fermer` ferme le compte ouvert, et refuse un verrou de travail.
            let close = "[ \"$1\" = fermer ] && [ -z \"$RIOTDROID_TRAVAIL\" ] && touch fini\ntrue";
            let (dir, paths) = folder(true, &warm_body(session, close));
            std::fs::remove_file(&paths.settings).unwrap();
            android_is_ready(&dir);
            let mut app = App::new(paths, None, no_pick());
            run_until(&mut app, |app| in_phase(app, Phase::Ready));
            send(&mut app, Event::Open("Test".to_string()));
            run_until(&mut app, |app| app.jobs.is_empty());
            publish(&dir, Phase::Open, Some("Test"));
            run_until(&mut app, |app| app.model.row("Test") == RowStatus::Open);
            send(&mut app, Event::ShowSettings);
            send(&mut app, Event::Change(Change::Gpu("angle".into())));
            send(&mut app, Event::RestartNow);
            run_until(&mut app, |_| calls(&dir).len() == 5);
            assert_eq!(
                calls(&dir),
                [
                    "prechauffe",
                    "--compte=Test",
                    "fermer",
                    "fin",
                    "--compte=Test"
                ]
            );
        }

        #[test]
        fn riot_mobile_open_before_the_window_does_not_warm_after_it() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = warm_folder("");
            let riot = lock(&paths.sources.instance).unwrap();
            publish(&dir, Phase::Open, Some("Test"));
            let mut app = App::new(paths, None, no_pick());
            settle(&mut app);
            drop(riot);
            settle(&mut app);
            assert!(calls(&dir).is_empty());
        }

        #[test]
        fn account_opened_elsewhere_cancels_the_waiting_work() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (dir, paths) = warm_folder("");
            let mut app = App::new(paths, None, no_pick());
            run_until(&mut app, |app| in_phase(app, Phase::Warming));
            send(&mut app, Event::Update);
            assert!(app.model.busy_text().is_some());
            // Demandé dans un terminal juste avant l'arrêt.
            publish(&dir, Phase::Opening, Some("Test"));
            run_until(&mut app, |app| app.model.busy_text().is_none());
            assert_eq!(notice(&app), Some("Ferme d'abord Riot Mobile."));
            assert_eq!(calls(&dir), ["prechauffe"]);
        }

        #[test]
        fn second_window_waits_until_the_ready_android_names_its_account() {
            let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            // Le compte est transmis tout de suite, et nommé un peu après.
            let (dir, paths) = folder(true, "");
            let _riot = lock(&paths.sources.instance).unwrap();
            publish(&dir, Phase::Ready, None);
            assert!(!paths.riot_open());
            thread::scope(|scope| {
                scope.spawn(|| {
                    while calls(&dir).is_empty() {
                        thread::sleep(Duration::from_millis(20));
                    }
                    thread::sleep(Duration::from_millis(500));
                    publish(&dir, Phase::Opening, Some("Test"));
                });
                open_in_first(&paths, Some("Test")).unwrap();
                assert!(paths.riot_open());
            });
        }
    }
}
