# Installation visible, Android à l'avance, écran de chargement — plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Rendre l'installation de Riot Mobile évidente, démarrer Android dès l'ouverture de la fenêtre des comptes et afficher un écran de chargement animé.

**Architecture:** `riotdroid.exe` fait tourner la boucle de sa fenêtre sur le fil principal dès le départ, et `run_all` dans un fil à part qui la pilote. `riotdroid prechauffe` est cette même session, dont le choix du compte arrive plus tard par `Inbox`. La fenêtre des comptes tient ce programme par un tube sur son entrée.

**Tech Stack:** Rust 1.97.0 (minimum 1.95), winit 0.30, softbuffer 0.4, egui/eframe 0.38, `ab_glyph` 0.2 (nouveau, pour le texte).

**Spec:** `docs/superpowers/specs/2026-12-22-installation-prechauffage-animations-design.md`

## Global Constraints

- Textes en français, tutoiement, exactement ceux de la spec.
- Couleurs : fond `#15181C`, texte `#E8EAED`, secondaire `#9AA3AD`, vert `#00C853`.
- Aucun logo ni visuel de Riot Games.
- `config.toml` n'est jamais écrit.
- L'émulateur démarre toujours avec `-no-snapshot`.
- Sorties d'un programme lancé : un fichier, jamais un tube. Seule l'**entrée** de `prechauffe` est un tube.
- Fermer la fenêtre des comptes ne ferme jamais un compte ouvert.
- Avant chaque commit : `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`, `python3 tools/licences.py --verifier`. Ajouter `CARGO_PROFILE_DEV_DEBUG=0` (disque).
- Commits en français, sans lien de session. `spikes/` n'est jamais commité.

## Review Focus

1. Clic sur « Ouvrir » pendant qu'Android se prépare : le compte s'ouvre dès qu'il est prêt, sans second clic (tâche 5, `waiting_account_wins_over_a_closed_window`).
2. Fenêtre des comptes fermée ou plantée sans compte ouvert : Android s'éteint ; avec un compte ouvert, il reste (tâche 5, `closed_window_stops_an_unused_android`).
3. Fenêtre de Riot Mobile fermée pendant le chargement : aucun compte ouvert, Android arrêté (tâche 4, `no_choice_stops_android_without_entering`).
4. Démarrage à l'avance raté (ports pris, pilote graphique) : pas d'erreur que personne n'a demandée, et « Ouvrir » marche encore (tâche 5, `failure_is_published_only_for_a_requested_account` ; tâche 6, `failed_preload_is_not_retried`).
5. « Installer » ou « Supprimer » cliqué pendant qu'Android se prépare : le travail attend, au lieu d'échouer sur « port déjà utilisé » (tâche 6, `install_waits_until_android_is_ready`).

## Fichiers

| Fichier | Rôle |
|---|---|
| `src/app.rs` | mémoire « Riot Mobile installé » |
| `src/settings.rs` (nouveau) | `reglages.toml` |
| `src/loader.rs` (nouveau) | dessin de l'écran de chargement, sans fenêtre |
| `src/window.rs` | boucle de fenêtre dès le départ, écran de chargement |
| `src/flow.rs` | `Hooks` |
| `src/preload.rs` (nouveau) | attente du compte par `prechauffe` |
| `src/state.rs`, `src/instance.rs`, `src/main.rs` | phases, boîte de demandes, commande |
| `src/launcher/{model,view,facts,jobs}.rs`, `src/bin/riotdroidw.rs`, `src/desktop.rs` | fenêtre des comptes |

---

### Task 1: Installer Riot Mobile se voit

**Files:** Modify `src/app.rs`, `src/main.rs`, `src/flow.rs`, `src/switch.rs`, `src/desktop.rs`, `src/launcher/{model,view,facts}.rs`, `src/bin/riotdroidw.rs`. Test `tests/app_test.rs`, `tests/launcher_{model,view,facts}_test.rs`.

**Interfaces — Produces:**
- `app::remembered(cfg: &Config) -> Option<bool>` ; `app::remember(cfg: &Config, installed: bool)` (écrit `avd_dir(cfg)/riot-mobile.txt`, un échec est ignoré).
- `Facts.app: Option<bool>` ; `Model::app_missing(&self) -> bool`.
- `Screen::Help` ; `Event::{ShowHelp, OpenSite}` ; `Effect::OpenSite` ; `model::SITE: &str`.
- `desktop::open_url(url: &str) -> anyhow::Result<()>` (`ShellExecuteW`, FFI directe comme le reste du fichier ; hors Windows : erreur).

- [ ] **Step 1: Tests de la mémoire** (`app_test.rs`) : `remembered` rend `None` sans fichier et avec le contenu `peut-être` ; `Some(true)` après `remember(true)` ; `Some(false)` après `remember(false)` ; `remember` sans dossier `.avd` ne panique pas et ne crée pas ce dossier.
- [ ] **Step 2:** `cargo test --test app_test` → échec de compilation.
- [ ] **Step 3: Implémenter**, puis appeler `remember` : `true` après `install` réussi (`main.rs`) ; dans `app::launch`, avec le résultat de `is_installed` ; `false` quand l'ouverture d'un compte rend `NOT_INSTALLED` (`flow.rs` et `switch.rs`).
- [ ] **Step 4: Tests du modèle :**
  - `app_missing` : vrai pour `Some(false)` ; vrai pour `None` avec zéro compte ; faux pour `None` avec un compte ; faux pour `Some(true)` ; faux si `needs_setup`.
  - `ShowHelp` donne `Screen::Help`, `Cancel` revient à `Screen::List`, et l'aide s'ouvre aussi quand `blocked(&InstallApp)` rend une raison.
  - `OpenSite` rend `Effect::OpenSite`. `InstallApp` depuis l'aide revient à la liste.
- [ ] **Step 5: Tests de la vue** (egui_kittest, en 420×560 et 360×420) :
  - absent : « Il manque Riot Mobile » est au-dessus de « Tes comptes », et un seul bouton « Installer Riot Mobile… » existe, même avec l'avis « Riot Mobile n'est pas encore installé. » (son bouton disparaît alors) ;
  - installé : l'encadré n'existe pas, le bouton est en bas ;
  - l'aide affiche les trois étapes, l'avertissement complet et ses trois boutons, tous atteignables en 360×420 ;
  - avec « 1.0.0 → 1.1.0 » en bas à droite, aucun bouton du bas n'en recouvre un autre en 360 de large.
- [ ] **Step 6:** Lancer ces tests → échec. Implémenter. `Facts.app` vient de `app::remembered` dans `read_facts`. L'aide remplace le contenu central et défile. Un échec d'`open_url` devient un avis qui donne l'adresse.
- [ ] **Step 7:** Vérifications globales, puis commit « Riot Mobile : installation bien visible et aide pour trouver le fichier ».

### Task 2: Réglages

**Files:** Create `src/settings.rs`, `tests/settings_test.rs`. Modify `src/lib.rs`, `src/launcher/{model,view}.rs`, `src/bin/riotdroidw.rs`. Test `tests/launcher_{model,view}_test.rs`.

**Interfaces — Produces:**
- `#[derive(Clone, Copy, Debug, PartialEq)] pub struct Settings { pub animations: bool, pub preload: bool }`, clés TOML `animations` et `prechargement`, `Default` tout vrai.
- `settings::settings_path() -> Option<PathBuf>` (à côté de `comptes.toml`) ; `Settings::load(path: &Path) -> Settings` ; `Settings::save(&self, path: &Path) -> anyhow::Result<()>` (fichier temporaire puis renommage, réessayé comme `state::Publisher`).
- `Model.settings: Settings` ; `Event::{Animations(bool), Preload(bool)}` ; `Effect::SaveSettings(Settings)`.

- [ ] **Step 1: Tests :** absent, illisible ou clé manquante → valeur par défaut ; `save` puis `load` rend la même valeur ; une clé inconnue ne fait pas échouer la lecture.
- [ ] **Step 2: Tests de la fenêtre :** « Réglages » montre les deux cases dans leur état ; décocher « Animations » rend `Animations(false)` ; `handle` met `Model.settings` à jour et rend `SaveSettings` ; les cases restent actives pendant un travail et avec un compte ouvert.
- [ ] **Step 3:** Lancer → échec. Implémenter avec `Popup::menu`, qui reste ouvert quand on coche une case. Un échec de `save` devient un avis.
- [ ] **Step 4:** Vérifications globales, puis commit « Réglages : animations et Android à l'avance ».

### Task 3: Dessin de l'écran de chargement

**Files:** Create `src/loader.rs`, `tests/loader_test.rs`. Modify `src/lib.rs`, `Cargo.toml` (`ab_glyph = "0.2"`, `epaint_default_fonts = "0.38"`), `LICENCES-TIERCES.txt`, `tools/licences.py` si une licence manque.

**Interfaces — Produces:**
```rust
#[derive(Clone, Debug, PartialEq)]
pub enum Step { Android, Account(String), App }
impl Step { pub fn text(&self) -> String; pub fn progress(&self) -> f32 } // 1/3, 2/3, 1.0
pub struct Loader;
impl Loader {
    pub fn new(start: Instant) -> Loader;
    pub fn set_step(&mut self, step: Step, now: Instant);
    /// `dst` : `w` × `h` pixels 0x00RRGGBB ; `scale` : échelle de l'écran.
    pub fn draw(&mut self, dst: &mut [u32], w: u32, h: u32, scale: f32, now: Instant, animated: bool);
}
pub struct Pace;                              // Default : 60 images par seconde
impl Pace { pub fn record(&mut self, drawing: Duration); pub fn interval(&self) -> Duration }
/// 0 : `from` ; 255 : `dst` inchangé.
pub fn fade(from: &[u32], dst: &mut [u32], alpha: u8);
```
Le nom du compte reste affiché à l'étape `App`.

- [ ] **Step 1: Tests :**
  - `text()` rend les trois textes de la spec ; `progress()` 1/3, 2/3, 1.
  - Même `now`, même image, au pixel près. Deux heures écartées de 100 ms : images différentes si `animated`, identiques sinon.
  - `draw` ne panique pas pour 0×0, 1×1, 200×80, 459×918, 2000×300, ni avec un nom de 32 caractères « Œ » ou « W » ; le nom trop long finit par « … » et aucun texte ne touche les bords.
  - Coin supérieur gauche égal à `0x0015181C` sans animation.
  - `fade` : 0 rend `from`, 255 rend `dst`, 128 est à ±1 du milieu sur chaque couleur.
  - `Pace` : 16 ms au départ ; 33 ms après 10 dessins de 9 ms ; retour à 16 ms seulement quand la moyenne passe sous 4 ms (pas d'aller-retour entre 4 et 8).
- [ ] **Step 2:** Lancer → échec de compilation.
- [ ] **Step 3: Implémenter.** Calculés une fois par taille : le fond, un halo, le texte. À chaque image : copie du fond, deux halos ajoutés, puis arc, téléphone, ligne et 24 points, dessinés dans leur seul rectangle avec bords lissés par la distance. Positions fixées par des sinus de l'heure, sans hasard. Police `epaint_default_fonts::UBUNTU_LIGHT`. Aucune allocation par image à taille constante.
- [ ] **Step 4: Mesure :** test `#[ignore] drawing_is_fast`, 200 images en 900×1960, moyenne affichée et inférieure à 6 ms. `cargo test --release --test loader_test -- --ignored --nocapture`.
- [ ] **Step 5: Regarder :** un test `#[ignore] save_images` écrit en PNG les trois étapes à 0 s, 0,5 s et 1 s dans le dossier donné par `RIOTDROID_IMAGES`. Les ouvrir et corriger ce qui est laid ou illisible. Joindre une image au rapport.
- [ ] **Step 6:** `python3 tools/licences.py`, vérifications globales, puis commit « Écran de chargement : dessin et rythme ».

### Task 4: La fenêtre de Riot Mobile s'ouvre dès le clic

**Files:** Modify `src/window.rs`, `src/flow.rs`, `src/main.rs`. Test `tests/main_flow_test.rs`, tests internes de `src/window.rs`.

**Interfaces — Consumes:** `loader::*`, `Settings::load`, `settings_path`.
**Produces:**
```rust
// flow.rs
pub struct Hooks<'a> {
    /// Après l'installation d'Android, avant la caméra.
    pub starting: &'a dyn Fn(),
    /// Android est prêt : le compte à ouvrir ; `None` : tout éteindre.
    pub choose: &'a dyn Fn() -> Option<Selection>,
    pub window: &'a dyn Fn(&Config) -> anyhow::Result<()>,
    pub closing: &'a dyn Fn(),
}
pub fn run_all(r: &dyn CommandRunner, cfg: &Config, hooks: &Hooks<'_>) -> anyhow::Result<Ready>;
pub fn run_all_with(r, cfg, hooks, setup, start, camera, enter) -> anyhow::Result<Ready>;
// window.rs
#[derive(Clone)] pub struct Screen;
impl Screen {
    pub fn show(&self, step: Step);           // crée la fenêtre la première fois
    pub fn closed(&self) -> bool;
    /// Bloque le fil appelant jusqu'à la fermeture (remplace `run_window`).
    pub fn run(&self, cfg: &Config, inbox: Option<Inbox>, open: OpenAccount) -> anyhow::Result<()>;
}
/// Boucle de fenêtre sur ce fil (le principal), `work` dans un autre. Rend ce que
/// rend `work`, une fois les deux terminés.
pub fn with_window<T: Send>(settings: Option<PathBuf>, inbox: Option<Inbox>,
    work: impl FnOnce(&Screen) -> T + Send) -> anyhow::Result<T>;
```

- [ ] **Step 1: Tests de `run_all_with`** (adapter les existants à `Hooks`), et :
  - `no_choice_stops_android_without_entering` : `choose` rend `None` → `Ok(Ready::Continue)`, `enter` et `window` jamais appelés, `emu kill` une fois, `closing` appelé ;
  - `hooks_run_in_order` : `starting`, `start`, `choose`, `enter`, `window`, `closing` ;
  - `reboot_shows_nothing` : installation qui rend `Reboot` → `starting` et `choose` jamais appelés.
- [ ] **Step 2: Tests internes de `window.rs`,** sur une fonction pure `shown(loading: bool, fading: bool, frame: bool) -> View` (`Loader`, `Fade`, `Android`, `Black`) : chargement → `Loader` même si une image existe ; fondu avec image → `Fade` ; image seule → `Android` ; rien → `Black`. Et : `accepts_input` est faux tant que le chargement est affiché.
- [ ] **Step 3:** Lancer → échec. Implémenter `flow.rs`. Dans `run_all`, `enter` relit le registre par `menu::resolve`, comme `switch::open_account`.
- [ ] **Step 4: Implémenter `window.rs` :**
  - `with_window` crée la boucle **avant** de lancer `work` (sans écran, rien n'est démarré) ; un garde envoie `UserEvent::Done` à la fin de `work`, même s'il panique ; la boucle s'arrête alors.
  - Fil gRPC, fil des comptes et arrêt ordonné de `run_window` passent dans `Screen::run`, sans changement de comportement. Une erreur de la fenêtre est rendue par `with_window`.
  - Croix pendant le chargement : boîte fermée, fenêtre cachée, `closed()` vrai.
  - `about_to_wait` programme l'image suivante par `ControlFlow::WaitUntil(Pace::interval)` tant que le chargement ou le fondu est animé et que la fenêtre n'est pas réduite ; `Wait` sinon. Les réglages sont relus toutes les 500 ms pendant le chargement.
  - Le chargement finit à la première image reçue après `run`. `SwitchEvent::Started(nom)` le remet à l'étape `Account(nom)` ; `Opened` et `Failed` le terminent. Fondu de 250 ms, aucun si les animations sont coupées.
- [ ] **Step 5: Brancher `main.rs` :** `run` choisit le compte et rejoint l'instance comme avant, puis appelle `with_window`. `starting` publie `Starting` et montre `Step::Android` ; `choose` rend `None` si `closed()`, sinon montre `Step::Account(nom)` ; `window` montre `Step::App`, publie `Open`, puis `Screen::run`.
- [ ] **Step 6: Essai sous Wine ou Xvfb** avec un faux émulateur qui met 5 s à répondre : la fenêtre apparaît tout de suite et s'anime, la croix la ferme et le programme se termine. Joindre une capture. Si l'environnement ne le permet pas, écrire « NON FAIT » dans le rapport.
- [ ] **Step 7:** Vérifications globales, puis commit « Riot Mobile : fenêtre dès le clic, avec écran de chargement ».

### Task 5: `riotdroid prechauffe`

**Files:** Create `src/preload.rs`, `tests/preload_test.rs`. Modify `src/lib.rs`, `src/state.rs`, `src/instance.rs`, `src/emulator.rs`, `src/main.rs`. Test `tests/state_test.rs`, `tests/instance_test.rs`.

**Interfaces — Consumes:** `Hooks`, `with_window`, `Screen`, `app::is_installed`, `app::remember`.
**Produces:**
- `Phase::{Warming, Ready}` (mots `prechauffage`, `pret`) ; `Phase::is_session(self) -> bool`, faux pour `Warming`, `Ready` et `Failed`.
- `Inbox::next_until(&self, stop: &dyn Fn() -> bool) -> Option<Selection>` : une demande déjà reçue passe avant `stop` ; `next()` devient `next_until(&|| false)`. `Inbox::close_and_take(&self) -> Option<Selection>` : ferme et rend la dernière demande en attente, sans bloquer.
- `emulator::running(cfg: &Config) -> bool` (port console ou gRPC occupé).
- `preload::watch(input: impl Read + Send + 'static) -> Arc<AtomicBool>` : vrai à la fin de l'entrée.
- `preload::wait_choice(inbox: &Inbox, gone: &dyn Fn() -> bool) -> Option<Selection>` : ferme la boîte quand elle rend `None`.
- `preload::failure(pending: Option<Selection>, error: &anyhow::Error) -> Option<State>` : `Failed` avec le compte, ou `None`.

- [ ] **Step 1: Tests :**
  - `state_test` : aller-retour des deux phases, `account` absent ; sans verrou tenu, `read` rend `None` ; `is_session` pour les sept phases.
  - `waiting_account_wins_over_a_closed_window` : demande reçue, puis `gone` vrai → `Some(compte)`.
  - `closed_window_stops_an_unused_android` : `gone` vrai → `None` en moins d'une seconde ; une demande envoyée ensuite reçoit `FERMETURE`.
  - `watch` : faux tant que le tube est ouvert, vrai après sa fermeture, y compris si des octets ont été écrits avant.
  - `failure_is_published_only_for_a_requested_account`.
- [ ] **Step 2:** Lancer → échec. Implémenter ces fonctions.
- [ ] **Step 3: Commande cachée** `Prechauffe` (`#[command(hide = true)]`) dans `main.rs`. Extraire de `run` une fonction de session commune aux deux, plutôt que la copier. Différences de `prechauffe` :
  - ni question, ni mise à jour, ni proposition de caméra ; code 0 sans rien faire si `needs_setup` ou si `instance.lock` est déjà pris (`Instance::start`, jamais `join`) ;
  - `starting` publie `Warming` et ne montre rien ;
  - `choose` appelle `app::is_installed` puis `app::remember` (échec ignoré), publie `Ready`, puis `wait_choice`, où `gone` est « entrée fermée ou `!emulator::running` » ; le compte reçu, il publie `Opening`, montre `Step::Account`, et **l'entrée n'est plus regardée** ;
  - en échec avant le choix : `close_and_take`, puis `failure` publié, ou état effacé.
- [ ] **Step 4:** `hold_work` reçoit une fonction qui rend faux si l'état lu est `Ready`, pour qu'installer et supprimer se servent de cet Android. `update_command` garde `riotdroid_open`.
- [ ] **Step 5: Essai Linux** avec de faux `emulator` et `adb` (scripts) : lancer `prechauffe` avec un tube ; `etat.toml` passe à `prechauffage`, puis `pret` ; fermer le tube ; le programme sort avec 0, `emu kill` a été appelé et `etat.toml` a disparu. En faire un test `#[cfg(unix)]` si `with_window` marche sans écran ; sinon « NON FAIT » dans le rapport, et le dire.
- [ ] **Step 6:** Vérifications globales, puis commit « Android à l'avance : commande prechauffe ».

### Task 6: La fenêtre des comptes prépare Android

**Files:** Modify `src/launcher/{model,view,jobs}.rs`, `src/bin/riotdroidw.rs`. Test `tests/launcher_{model,view,jobs}_test.rs`, tests internes de `src/bin/riotdroidw.rs`.

**Interfaces — Consumes:** `Phase::{Warming, Ready}`, `is_session`, `Settings.preload`.
**Produces:**
- `jobs::Warm` : `start(program: &Path) -> anyhow::Result<Warm>` (argument `prechauffe`, entrée en tube, sorties dans un fichier, sans console), `release(&mut self)` (ferme le tube), `poll(&mut self) -> Option<(i32, String)>`. Le détruire ferme le tube sans arrêter le programme.
- `Model::may_preload(&self) -> bool` ; `Model::android_text(&self) -> Option<&'static str>` ; `Model::warnings(&mut self, output: &str)` (extrait de `finished`).
- Dans `App` : `warm: Option<Warm>`, `preload_due: bool`, `queued: Option<(Request, Option<PathBuf>)>`.

- [ ] **Step 1: Tests du modèle :**
  - `Warming` et `Ready` ne bloquent aucune demande ; toute autre phase active bloque comme avant.
  - `may_preload` : vrai si réglage coché, liste lisible, Android installé, aucun état, aucun travail ; faux dès qu'une de ces conditions manque.
  - `android_text` : « Android se prépare… », « Android est prêt. », sinon `None`.
  - Un clic sur « Ouvrir » pendant `Warming` donne « Démarrage… » sur sa ligne, et un second clic est ignoré.
- [ ] **Step 2: Tests de `App`** avec un faux programme, comme les tests existants :
  - `opens_with_android_warming` : une fenêtre ouverte sans compte lance `prechauffe` une fois ; ouverte avec un compte, jamais.
  - `install_waits_until_android_is_ready` : demandée en `Warming`, elle ne part qu'en `Ready`, et « Installation de Riot Mobile… » s'affiche dès le clic.
  - `update_stops_android_first` : tube fermé, puis `maj` lancé seulement après la fin de `prechauffe`.
  - `unchecking_releases_android`, `checking_again_starts_it`.
  - `failed_preload_is_not_retried` : code 1 → aucun avis, aucun nouvel essai en boucle ; après un travail terminé, un nouvel essai.
  - `closing_riot_mobile_does_not_warm_again`.
- [ ] **Step 3:** Lancer → échec. Implémenter. Une demande mise en attente appelle `Model::started` au clic ; si elle ne peut plus partir (compte ouvert entre-temps par un terminal), `failed` avec `CLOSE_FIRST`. `Remove` et `InstallApp` partent en `Ready` ou quand `warm` est fini ; les autres seulement quand `warm` est fini.
- [ ] **Step 4:** `Paths::riot_open` et `open_in_first` utilisent `is_session` ; un raccourci lancé pendant `Ready` attend donc que l'état nomme le compte.
- [ ] **Step 5:** `android_text` s'affiche en texte secondaire au-dessus des boutons du bas ; test de la vue en 360×420 avec la ligne de la caméra présente.
- [ ] **Step 6:** Vérifications globales, puis commit « Fenêtre des comptes : Android prêt à l'avance ».

### Task 7: README et relecture

- [ ] **Step 1: README :** premier lancement, « Installer Riot Mobile » (aide et avertissement), « Réglages », « Android à l'avance » (4 Go de mémoire, comment le couper), écran de chargement, vie privée de la caméra (la webcam existe aussi pendant qu'Android est prêt, sans filmer), `reglages.toml`. Corriger « Un émulateur déjà lancé… » et la durée de démarrage.
- [ ] **Step 2:** Comparer chaque texte cité avec `view.rs` et `loader.rs` par `grep`.
- [ ] **Step 3:** Vérifications globales, commit « README : installation, réglages et Android à l'avance », push. Les trois jobs de « Vérifier » doivent être verts.
- [ ] **Step 4:** Relecture complète de la branche.

## Après les tâches — à essayer par NickNqck sous Windows

1. Ouvrir RiotDroid, attendre « Android est prêt. », ouvrir un compte : noter le temps, et le comparer à celui réglage décoché.
2. Cliquer sur « Ouvrir » avant « Android est prêt. » : la fenêtre de Riot Mobile arrive au premier plan.
3. Animation fluide pendant le démarrage d'Android, puis « Animations » décoché et recoché en plein chargement.
4. Fermer la fenêtre des comptes sans compte ouvert : plus de `qemu` ni de `riotdroid.exe` dans le Gestionnaire des tâches au bout d'une à deux minutes.
5. La même chose avec Riot Mobile ouvert : il reste ouvert.
6. Installer un fichier et supprimer un compte pendant qu'Android se prépare.
7. Scanner un QR code après un démarrage à l'avance.
8. « Où le trouver ? » puis « Ouvrir APKMirror » : la page est bien celle de Riot Mobile (adresse non vérifiée pendant l'écriture du plan).

Avant la fusion dans `main` : supprimer ce plan (demande de NickNqck).
