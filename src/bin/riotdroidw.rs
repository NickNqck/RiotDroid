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
    use riotdroid::prerequis::pick_app;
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
        let mut app = App::new(paths, lock, Arc::new(|| pick_app(&SystemRunner)));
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
                app.search_update(&cc.egui_ctx);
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
    use riotdroid::desktop::{allow_foreground, open_url};
    use riotdroid::installation::installed_dir;
    use riotdroid::instance::{instance_path, is_open, lock};
    use riotdroid::launcher::facts::{camera_state, read_facts, Sources};
    use riotdroid::launcher::jobs::{lock_within, Job};
    use riotdroid::launcher::model::{
        Available, Effect, Event, Facts, Model, Notice, Request, BUSY, SITE,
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
                },
            }
        }

        /// Vrai si un RiotDroid annonce qu'il est ouvert.
        fn riot_open(&self) -> bool {
            state::read(&self.sources.state, &self.sources.instance)
                .is_some_and(|state| state.phase != Phase::Failed)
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
    fn available(config_dir: &Path, latest: Version) -> Option<Available> {
        let quiet = match update::offer(update::current(), latest, update::skipped(config_dir)) {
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

    pub struct App {
        paths: Paths,
        model: Model,
        camera: Option<InstallState>,
        jobs: Vec<Job>,
        pick: Pick,
        /// La réponse attendue du choix de fichier ouvert.
        picking: Option<Receiver<anyhow::Result<Option<PathBuf>>>>,
        /// La réponse attendue de la recherche de mise à jour.
        searching: Option<Receiver<Available>>,
        read_at: Instant,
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
            App {
                model,
                paths,
                camera,
                jobs: Vec::new(),
                pick,
                picking: None,
                searching: None,
                read_at: Instant::now(),
                lock,
            }
        }

        /// Ouvre le compte demandé par un raccourci.
        pub fn open_account(&mut self, name: &str) {
            let Ok(registry) = &self.model.facts.accounts else {
                return;
            };
            match registry.find(name).map(|account| account.name.clone()) {
                Some(name) => {
                    if let Some(Effect::Run(request)) = self.model.handle(Event::Open(name)) {
                        self.start(request, None);
                    }
                }
                None => self.notify(format!("Compte « {name} » inconnu.")),
            }
        }

        /// Cherche une mise à jour dans un fil à part, si `maj = true` et si cette
        /// copie vient de l'installateur. Sans réseau, rien n'est dit.
        pub fn search_update(&mut self, ctx: &Context) {
            let wanted = Config::load_or_default(&self.paths.config).is_ok_and(|cfg| cfg.maj);
            if !wanted || installed_dir(&self.paths.window).is_none() {
                return;
            }
            let config_dir = self.paths.config_dir.clone();
            self.searching = Some(in_background(ctx, move || {
                let latest = update::fetch_latest(&update::releases(), SEARCH).ok()?;
                available(&config_dir, latest.version)
            }));
        }

        /// Suit les fils, les programmes lancés et les fichiers. Vrai si la fenêtre
        /// mise à jour vient d'être lancée : celle-ci doit se fermer.
        pub fn tick(&mut self, ctx: &Context) -> bool {
            ctx.request_repaint_after(REFRESH);
            if let Some(update) = self.searching.as_ref().and_then(|r| r.try_recv().ok()) {
                self.model.update = Some(update);
                self.searching = None;
            }
            self.follow_picking();
            if self.read_at.elapsed() < REFRESH {
                return false;
            }
            let updated = self.follow_jobs();
            self.follow_outside_work();
            self.model.set_facts(self.paths.facts(self.camera));
            self.read_at = Instant::now();
            updated && self.relaunch()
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
                Effect::Run(request) => self.start(request, None),
                Effect::SkipVersion(version) => {
                    if let Err(e) = update::skip(&self.paths.config_dir, version) {
                        self.notify(format!("{e:#}"));
                    }
                }
                Effect::ClearFailure => self.paths.clear_failure(),
                Effect::SaveSettings(settings) => {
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
                    None => self.start(Request::InstallApp, Some(&file)),
                },
                Err(e) => self.failed(&Request::InstallApp, &e),
            }
        }

        /// Lance `riotdroid.exe` pour `request`.
        fn start(&mut self, request: Request, file: Option<&Path>) {
            if matches!(request, Request::Open(_) | Request::Create(_)) {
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
            let mut job = Job::start(&self.paths.console, request.clone(), file, Some(&path));
            let lockable = held.is_some();
            drop(held);
            // La fenêtre ne peut pas se fermer avant qu'il ait pris le verrou.
            if let (Ok(job), true) = (&mut job, lockable) {
                wait_for(job, || is_open(&path));
            }
            self.follow(request, job);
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
            let ours = self
                .jobs
                .iter()
                .any(|job| !matches!(job.request, Request::Open(_) | Request::Create(_)));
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
            assert_eq!(available(tmp.path(), update::current()), None);
            assert!(!available(tmp.path(), newer).unwrap().quiet);
            update::skip(tmp.path(), newer).unwrap();
            assert!(available(tmp.path(), newer).unwrap().quiet);
        }
    }

    /// Avec un faux `riotdroid.exe`, un script qui note ses arguments.
    #[cfg(all(test, unix))]
    mod flow_tests {
        use super::*;
        use riotdroid::avd::{avd_dir, avd_home};
        use riotdroid::launcher::model::RowStatus;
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
    }
}
