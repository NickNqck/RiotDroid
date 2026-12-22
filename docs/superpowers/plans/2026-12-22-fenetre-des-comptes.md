# Fenêtre des comptes : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Une fenêtre où l'on choisit, ajoute et supprime ses comptes Riot à la souris, sans terminal.

**Architecture:** Un second programme sans console, `riotdroidw.exe`, affiche la fenêtre (`egui`) et lance `riotdroid.exe` sans console. Le `riotdroid.exe` ouvert publie où il en est dans `etat.toml`, que la fenêtre relit. Toutes les décisions sont dans un modèle pur, testé sans écran ; l'installateur et la mise à jour portent les deux programmes.

**Tech Stack:** Rust 1.95+, `egui`/`eframe` 0.38 (OpenGL), `egui_kittest` 0.38 pour les tests, NSIS, GitHub Actions.

**Spec:** `docs/superpowers/specs/2026-12-22-fenetre-des-comptes-design.md`

## Global Constraints

- Textes, commentaires et commits en français ; l'utilisateur est tutoyé. Les textes cités ici et dans la spec sont à reprendre tels quels.
- `rust-version = "1.95"`. Dépendances ajoutées, et aucune autre : `egui` 0.38 (`default_fonts`) ; sous Windows seulement, `eframe` 0.38 (`default_fonts`, `glow`, `system_fonts`), sans ses fonctions par défaut ; en test, `egui_kittest` 0.38 sans ses fonctions par défaut.
- Les commandes `riotdroid …` et le menu du terminal ne changent pas de comportement.
- Une suppression, une installation ou une mise à jour ne modifie `comptes.toml` que par le code existant (`account_ops`). La fenêtre ne l'écrit jamais.
- Sortie d'un `riotdroid.exe` lancé par la fenêtre : fichier temporaire, **jamais un tube**.
- `instance.lock` n'est essayé que si `etat.toml` annonce une phase active.
- Les licences Google ne sont jamais acceptées automatiquement.
- Noms de comptes passés en `--compte=<nom>`, `--nouveau=<nom>` ou après `--` (un nom peut commencer par `-`).
- Aucun test ne touche Internet, `%APPDATA%`, le registre de Windows ni un émulateur.
- Couleurs : fond `#15181C`, carte `#1E2328`, texte `#E8EAED`, secondaire `#9AA3AD`, vert `#00C853`, rouge `#E5484D`. Aucun visuel de Riot Games.
- Avant chaque commit : `cargo test --locked`, `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, et le même clippy avec `--target x86_64-pc-windows-gnu`.
- Pas de lien de conversation Claude dans un commit. Ne jamais ajouter `spikes/`. Ne pas créer `.cargo/config.toml`.

## Review Focus

1. **Fenêtre des comptes fermée pendant que Riot Mobile est ouvert** : Riot Mobile continue normalement (tâche 3).
2. **`riotdroid.exe` tué dans le Gestionnaire des tâches** : `etat.toml` reste, mais le compte ne doit pas rester affiché « Ouvert » (tâche 1).
3. **Double-clic nerveux sur « Ouvrir »** : un seul lancement (tâche 2).
4. **`comptes.toml` illisible** : l'erreur est affichée, aucun bouton n'agit, et surtout pas « Aucun compte » (tâche 2).
5. **Quinze comptes aux noms de 32 lettres** : tout reste atteignable et cliquable dans la plus petite fenêtre (tâche 4).

## Fichiers

| Fichier | Rôle |
|---|---|
| `src/state.rs` (nouveau) | `etat.toml` : publier et lire l'état du RiotDroid ouvert |
| `src/launcher/mod.rs` (nouveau) | déclare les modules de la fenêtre |
| `src/launcher/model.rs` (nouveau) | état de la fenêtre et toutes les décisions, sans disque ni écran |
| `src/launcher/facts.rs` (nouveau) | lit le registre, l'état, Android et la caméra |
| `src/launcher/jobs.rs` (nouveau) | lance `riotdroid.exe` et suit sa fin |
| `src/launcher/args.rs` (nouveau) | arguments de `riotdroidw.exe` |
| `src/launcher/view.rs` (nouveau) | dessine le modèle avec `egui`, rend des événements |
| `src/desktop.rs` (nouveau) | appels Windows : premier plan, boîte de message |
| `src/bin/riotdroidw.rs` (nouveau) | le programme : arguments, fenêtre unique, boucle |

---

### Task 1: L'état publié et `--nouveau`

**Files:**
- Create: `src/state.rs`
- Modify: `src/lib.rs`, `src/main.rs` (`Cli`, `run`), `src/menu.rs`
- Test: `tests/state_test.rs`, `tests/menu_test.rs`

**Interfaces:**
- Consumes: `instance::is_open(&Path) -> bool`, `window::OpenAccount`.
- Produces:
  ```rust
  // src/state.rs
  pub enum Phase { Starting, Opening, Open, Closing, Failed } // Clone, Copy, Debug, PartialEq
  pub struct State { pub phase: Phase, pub account: Option<String>, pub message: Option<String> } // Clone, Debug, PartialEq
  pub fn state_path() -> Option<PathBuf>;                       // etat.toml, à côté de instance.toml
  pub struct Publisher; // Clone + Send + Sync
  impl Publisher { pub fn new(path: PathBuf) -> Self; pub fn publish(&self, state: &State); pub fn clear(&self); }
  pub fn read(state_file: &Path, instance_file: &Path) -> Option<State>;
  pub fn published(open: OpenAccount, publisher: Publisher) -> OpenAccount;
  // src/menu.rs
  pub fn select_new(reg: &Registry, name: &str) -> anyhow::Result<Selection>;
  ```
  Fichier : `phase = "demarrage" | "ouverture" | "ouvert" | "fermeture" | "echec"`, `compte` et `message` facultatifs.

- [ ] **Step 1: Écrire les tests** (`tests/state_test.rs`, dossiers temporaires ; « tenu » = un `Instance::start(&instance_file)` gardé en vie)

```rust
// publish puis read, verrou tenu
round_trip                     // les cinq phases, compte « Élodie », message sur deux lignes : read == Some(l'état publié)
absent_file_is_none            // read == None, et instance.lock n'a pas été créé
killed_owner_is_none           // « ouvert » publié, verrou libre : read == None et etat.toml est supprimé
failure_outlives_its_owner     // « echec » publié, verrou libre : read == Some, message gardé
failure_does_not_probe_the_lock // « echec », pas de instance.lock : il n'est pas créé
unknown_phase_is_starting      // phase = "danse", verrou tenu : Some(State { phase: Starting, account: None, message: None })
garbage_is_starting_if_held    // fichier « @@@ » : même résultat si tenu, None sinon
publish_never_panics           // dossier remplacé par un fichier : publish et clear ne paniquent pas
published_open_success         // open rend Account « Test » : états vus = Opening(Test) puis Open(Test)
published_open_failure         // open échoue « adb: x » : dernier état = Open, account None, message Some("adb: x"), et l'erreur est rendue
```

`tests/menu_test.rs` :

```rust
select_new_accepts_a_free_name   // Selection::New("Test3")
select_new_refuses_a_taken_name  // « test » alors que « Test » existe : "Le compte « test » existe déjà."
select_new_refuses_a_bad_name    // "a/b" : texte de validate_name
```

- [ ] **Step 2: Vérifier l'échec** : `cargo test --test state_test --test menu_test` ne compile pas (`state` introuvable).

- [ ] **Step 3: Écrire `src/state.rs` et `select_new`.** Écriture par fichier temporaire puis renommage ; un échec est ignoré (l'état est un confort). Ordre dans `read` : lire le fichier ; absent → `None` ; `echec` → rendu tel quel ; toute autre valeur → `is_open(instance_file)`, et si personne ne tient le verrou, supprimer `etat.toml` et rendre `None`.

- [ ] **Step 4: Brancher `run` dans `src/main.rs`.** Signature : `fn run(choice: Choice<'_>, double_click: bool) -> i32` avec `enum Choice<'a> { Menu, Named(&'a str), New(&'a str) }` ; option cachée `--nouveau <NOM>`, incompatible avec `--compte`, soumise au même refus que `--compte` avec une commande. Seul `Role::First` publie :
  - `Starting(compte)` juste après `join` ;
  - `Open(compte)` au début de la fermeture `window`, avec `c.account_name` ;
  - `published(open, …)` pour les changements de compte ;
  - `Closing` dans `closing`, seulement au premier appel ;
  - à la fin, **avant** la destruction de l'instance : `clear()` si tout va bien, `Failed(compte, format!("{e:#}"))` sinon ;
  - `clear()` dans le gestionnaire de Ctrl+C.

- [ ] **Step 5: Vérifier** : `cargo test --locked` passe ; `cargo run -- --nouveau a --compte b` est refusé par clap ; `cargo run -- --nouveau a comptes` rend le code 2.

- [ ] **Step 6: Commit** : `git add src/state.rs src/lib.rs src/main.rs src/menu.rs tests/state_test.rs tests/menu_test.rs && git commit -m "État : RiotDroid publie où il en est ; option --nouveau"`

---

### Task 2: Le modèle de la fenêtre

**Files:**
- Create: `src/launcher/mod.rs`, `src/launcher/model.rs`
- Modify: `src/lib.rs`
- Test: `tests/launcher_model_test.rs`

**Interfaces:**
- Consumes: `state::{State, Phase}`, `camera_install::InstallState`, `update::Version`, `accounts::{Registry, validate_name}`, `app::NOT_INSTALLED`.
- Produces:
  ```rust
  pub struct Facts { pub accounts: Result<Registry, String>, pub needs_setup: bool, pub state: Option<State>, pub camera: Option<InstallState> }
  pub enum Request { Open(String), Create(String), Remove(String), InstallApp, Camera, Update, Setup } // Clone, Debug, PartialEq
  pub enum Screen { List, Adding(String), Removing { account: String, typed: String } }
  pub struct Notice { pub text: String, pub action: Option<Request> }
  pub struct Available { pub version: Version, pub quiet: bool }  // quiet : refusée, ligne du bas seulement
  pub enum Event { Open(String), StartAdding, NameEdited(String), ConfirmAdd, StartRemoving(String), TypedEdited(String), ConfirmRemove, Cancel, InstallApp, Camera, Update, Later, Setup, DismissNotice }
  pub enum Effect { Run(Request), SkipVersion(Version), ClearFailure }  // ClearFailure : supprimer etat.toml
  pub enum RowStatus { Idle, Starting, Opening, Open, Closing }
  pub struct Model { pub facts: Facts, pub screen: Screen, pub notice: Option<Notice>, pub update: Option<Available>, /* travaux en cours : privé */ }
  impl Model {
      pub fn new(facts: Facts) -> Model;
      pub fn set_facts(&mut self, facts: Facts);
      pub fn handle(&mut self, event: Event) -> Option<Effect>;
      pub fn started(&mut self, request: Request);
      pub fn finished(&mut self, request: &Request, code: i32, output: &str);
      pub fn blocked(&self, request: &Request) -> Option<&'static str>;
      pub fn row(&self, account: &str) -> RowStatus;
      pub fn busy_text(&self) -> Option<String>;
      pub fn name_error(&self) -> Option<String>;      // écran Adding ; None si vide
      pub fn can_confirm(&self) -> bool;               // écran Adding ou Removing
  }
  ```

- [ ] **Step 1: Écrire les tests**

Ce qui est permis (tableau de la spec) :

```rust
nothing_open_allows_everything
open_riot_mobile_allows_only_accounts  // phases Starting, Opening, Open, Closing : Open et Create permis ; Remove, InstallApp, Camera, Update -> Some("Ferme d'abord Riot Mobile.")
exclusive_job_blocks_everything        // pour Remove, InstallApp, Camera, Update, Setup en cours : tout est Some("Attends la fin de l'opération en cours.")
missing_android_allows_only_setup      // needs_setup : les autres -> Some("Android n'est pas encore installé.")
unreadable_accounts_block_everything   // accounts Err : tout est bloqué, y compris Setup, avec "La liste des comptes est illisible."
```

Actions :

```rust
double_click_opens_once        // handle(Open("Test")) -> Run ; second appel avant tout nouvel état -> None
open_after_failure_is_possible // finished(Open, 1, …) puis Open -> Run
opening_another_account_while_open  // state Open(Test) ; Open("Test2") -> Run(Open("Test2"))
opening_the_open_account_shows_it   // state Open(Test) ; Open("Test") -> Run(Open("Test"))
row_follows_pending_then_state // started(Open Test) : Starting ; état Opening(Test) : Opening ; Open(Test) : Open ; None après finished : Idle
pending_switch_shows_on_the_target  // Open(Test) et started(Open Test2) : Test2 = Starting, Test = Open
row_ignores_case               // état « TEST », compte « Test »
add_validates_live             // "" -> None et can_confirm false ; "a/b" -> texte de validate_name ; "test" déjà pris -> "Le compte « test » existe déjà." ; "Test3" -> None et true
confirm_add_creates_and_returns_to_list   // Run(Create("Test3")), écran List
empty_registry_starts_on_adding           // Model::new avec 0 compte -> Adding("") ; pas si needs_setup
remove_needs_the_exact_name    // "test" -> can_confirm false, ConfirmRemove -> None ; "Test" -> Run(Remove("Test"))
removed_account_leaves_the_form // écran Removing(Test) et set_facts sans Test -> List
later_skips_the_version        // Later -> SkipVersion(v), update.quiet == true
dismiss_clears_the_failure     // avis venu d'un état Failed : DismissNotice -> ClearFailure ; sinon None ; notice None
old_failure_is_ignored         // Model::new avec un état Failed : aucun avis
```

Avis et textes :

```rust
failure_state_becomes_a_notice // set_facts avec Failed("x") : notice.text == "x", une seule fois tant qu'il ne change pas
switch_failure_becomes_a_notice // Open avec message Some("x") : notice "x"
missing_app_offers_the_install // message contenant NOT_INSTALLED : "Riot Mobile n'est pas encore installé.", action Some(InstallApp)
finished_uses_the_error_line   // sortie "Téléchargement…\n✘ Pas de place.\n" et code 1 : notice "Pas de place."
finished_joins_warnings_on_success // code 0, sortie avec "⚠ Raccourci non supprimé : x" : notice "Raccourci non supprimé : x"
finished_without_text          // code 1, sortie vide : "RiotDroid s'est arrêté (code 1)."
finished_does_not_repeat_the_state // état Failed("x") et finished(Open, 1, "✘ x") : un seul avis, "x"
```

`busy_text`, dans l'ordre : `Suppression de « Test »… (une à deux minutes)`, `Installation de Riot Mobile… (quelques minutes)`, `Réponds à la demande de Windows pour la caméra.`, `Mise à jour de RiotDroid…`, `Préparation d'Android dans la fenêtre noire…`, sinon `None`.

- [ ] **Step 2: Vérifier l'échec** : `cargo test --test launcher_model_test` ne compile pas.
- [ ] **Step 3: Écrire `model.rs`.** Aucun accès au disque, à l'heure ni à `egui`. L'erreur affichée est le texte de la dernière ligne commençant par `✘ ` et des lignes suivantes (une erreur d'adb tient sur plusieurs).
- [ ] **Step 4: Vérifier** : `cargo test --test launcher_model_test` passe.
- [ ] **Step 5: Commit** : `git add src/launcher src/lib.rs tests/launcher_model_test.rs && git commit -m "Fenêtre des comptes : décisions, sans écran"`

---

### Task 3: Lancer `riotdroid.exe` et lire les faits

**Files:**
- Create: `src/launcher/jobs.rs`, `src/launcher/facts.rs`
- Modify: `src/launcher/mod.rs`
- Test: `tests/launcher_jobs_test.rs`, `tests/launcher_facts_test.rs`

**Interfaces:**
- Consumes: `model::{Request, Facts}`, `state::read`, `flow::needs_setup`, `prerequis::pick_app`, `camera_install::{install_dir, state}`.
- Produces:
  ```rust
  // jobs.rs
  pub struct Launch { pub args: Vec<OsString>, pub stdin: Option<String>, pub console: bool }
  pub fn launch(request: &Request, file: Option<&Path>) -> Launch;
  pub struct Job { pub request: Request, /* privé */ }
  impl Job { pub fn start(program: &Path, request: Request, file: Option<&Path>) -> anyhow::Result<Job>;
             pub fn poll(&mut self) -> Option<(i32, String)>; }
  // facts.rs
  pub struct Sources { pub accounts: PathBuf, pub state: PathBuf, pub instance: PathBuf }
  pub fn read_facts(sources: &Sources, cfg: &Config, camera: Option<InstallState>) -> Facts;
  pub fn camera_state(cfg: &Config) -> Option<InstallState>;  // None si camera = false ou hors de Windows
  ```

- [ ] **Step 1: Écrire les tests de `launch`** : égalité exacte des arguments

| Demande | Arguments | Entrée | Console |
|---|---|---|---|
| `Open("-x")` | `--compte=-x` | – | non |
| `Create("Test3")` | `--nouveau=Test3` | – | non |
| `Remove("Test")` | `compte`, `supprimer`, `--`, `Test` | `Test\n` | non |
| `InstallApp` + `E:\a b.apkm` | `install`, `--`, `E:\a b.apkm` | – | non |
| `Camera` | `camera`, `installer` | – | non |
| `Update` | `maj` | – | non |
| `Setup` | `setup`, `--attendre` | – | **oui** |

- [ ] **Step 2: Écrire les tests de `Job`** (programme : `env!("CARGO_BIN_EXE_riotdroid")`, avec `HOME` et `XDG_CONFIG_HOME` jetables ; Windows n'offre pas cet isolement, donc ces tests sont `#[cfg(unix)]`)

```rust
job_returns_code_and_output    // Open("Inconnu") : poll finit par Some((1, sortie contenant "✘ Compte « Inconnu » inconnu"))
job_feeds_the_exact_name       // script shell témoin à la place du programme : il reçoit "Test\n" puis la fin de l'entrée
dropped_job_leaves_the_program_running  // le script attend 1 s, écrit 1000 lignes puis un fichier témoin ; Job détruit tout de suite : le témoin apparaît
missing_program_is_an_error    // start rend Err, texte contenant le chemin
```

- [ ] **Step 3: Écrire les tests de `read_facts`** : registre lu ; registre « @@@ » → `Err` contenant « comptes.toml illisible » et fichier inchangé ; absent → `Ok` vide ; `needs_setup` vrai pour un `sdk_dir` vide ; état transmis.
- [ ] **Step 4: Vérifier l'échec**, puis **écrire** `jobs.rs` et `facts.rs`. `Job::start` : `stdout` et `stderr` vers le même fichier temporaire, `CREATE_NO_WINDOW` (`CREATE_NEW_CONSOLE` et sorties non redirigées si `console`), entrée nulle sans `stdin`, et `RIOTDROID_MAJ` retirée de l'environnement. La sortie est lue avec `from_utf8_lossy`. Détruire un `Job` ne tue pas le programme.
- [ ] **Step 5: Vérifier** : `cargo test --test launcher_jobs_test --test launcher_facts_test` passe.
- [ ] **Step 6: Commit** : `git add src/launcher tests/launcher_jobs_test.rs tests/launcher_facts_test.rs && git commit -m "Fenêtre des comptes : lancement de riotdroid.exe sans console"`

---

### Task 4: Dessiner la fenêtre

**Files:**
- Create: `src/launcher/view.rs`
- Modify: `src/launcher/mod.rs`, `Cargo.toml`, `Cargo.lock`, `tools/licences.py`, `LICENCES-TIERCES.txt`
- Test: `tests/launcher_view_test.rs`, `tests/licence_test.rs`

**Interfaces:**
- Consumes: `model::{Model, Event, RowStatus, Screen}`.
- Produces: `pub fn style(ctx: &egui::Context)` ; `pub fn show(ui: &mut egui::Ui, model: &Model) -> Vec<Event>` ; `pub const TITLE: &str = "RiotDroid — Comptes"` ; `pub const SIZE: [f32; 2] = [420.0, 560.0]` ; `pub const MIN_SIZE: [f32; 2] = [360.0, 420.0]`.

- [ ] **Step 1: Ajouter `egui` et `egui_kittest`** (Global Constraints) et `rust-version = "1.95"`. Dans `tools/licences.py` : `OFL-1.1` et `Ubuntu-font-1.0` acceptées ; les textes `OFL.txt`, `UFL.txt`, `Hack-Regular.txt`, `egui-icons.txt` et `emoji-icon-font-mit-license.txt` du paquet `epaint_default_fonts` sont recueillis (leurs noms ne commencent pas par « license »). Régénérer `LICENCES-TIERCES.txt` ; `licence_test` exige aussi `egui`, `SIL OPEN FONT LICENSE` et `UBUNTU FONT LICENCE`.

- [ ] **Step 2: Écrire les tests** avec `egui_kittest::Harness`, fenêtre de `MIN_SIZE` ; les boutons sont trouvés par leur texte, avec un libellé accessible « Ouvrir Test » par ligne

```rust
click_on_open_returns_its_account     // deux comptes, clic sur « Ouvrir Test2 » : [Event::Open("Test2")]
double_click_on_the_row_opens
open_account_shows_afficher           // « Ouvert » et « Afficher » visibles pour Test
menu_offers_removal                   // « … » puis « Supprimer » : StartRemoving("Test")
adding_types_and_confirms_with_enter  // NameEdited("Test3"), puis Entrée : ConfirmAdd ; Échap : Cancel
bad_name_shows_its_error              // Adding("a/b") : texte de validate_name visible, « Créer et ouvrir » inactif
removal_button_waits_for_the_name     // typed "test" : inactif ; "Test" : ConfirmRemove
removal_states_what_is_lost           // « Supprimer « Test » et toutes ses données ? C'est définitif. »
setup_screen_replaces_the_list        // needs_setup : « Préparer Android » visible, aucun « Ouvrir »
unreadable_accounts_are_an_error      // texte de l'erreur visible, « Aucun compte pour l'instant. » absent
update_banner_and_quiet_line          // quiet false : bandeau ; true : seulement « 1.0.0 → 1.1.0 »
blocked_action_says_why               // Riot Mobile ouvert : « Installer Riot Mobile… » inactif, infobulle « Ferme d'abord Riot Mobile. »
fifteen_long_names_stay_reachable     // 15 comptes de 32 « W » : tous les « Ouvrir » dans la largeur ; le 15e cliquable après défilement ; « Ajouter un compte » toujours visible
foreign_letters_do_not_crash          // comptes « 漢字 » et « Élodie » : dessin sans panique (politique MissingGlyphPolicy::Tofu)
```

- [ ] **Step 3: Vérifier l'échec**, puis **écrire `view.rs`** selon « Ce qu'on voit » de la spec. Aucune décision ici : ce qui est actif vient de `blocked`, `can_confirm` et `row`. Seule la liste défile ; bandeau, encadré d'erreur et bas de fenêtre sont fixes. Le champ d'un écran prend le focus à son ouverture seulement.
- [ ] **Step 4: Vérifier** : `cargo test --test launcher_view_test --test licence_test` et `python3 tools/licences.py --verifier` passent.
- [ ] **Step 5: Commit** : `git add Cargo.toml Cargo.lock src/launcher tools/licences.py LICENCES-TIERCES.txt tests && git commit -m "Fenêtre des comptes : dessin"`

---

### Task 5: Le programme `riotdroidw.exe`

**Files:**
- Create: `src/bin/riotdroidw.rs`, `src/desktop.rs`, `src/launcher/args.rs`, `assets/riotdroidw.rc`
- Modify: `Cargo.toml` (`eframe`, `default-run = "riotdroid"`), `build.rs`, `assets/riotdroid.rc`, `src/shortcut.rs`, `src/lib.rs`
- Test: `tests/launcher_args_test.rs`, `tests/shortcut_test.rs`

**Interfaces:**
- Consumes: tout ce qui précède ; `instance::lock`, `update::{fetch_latest, offer, skipped, skip, releases, current, clean_old}`, `installation::installed_dir`.
- Produces:
  ```rust
  // launcher/args.rs
  pub enum Args { Window(Option<String>), Version }
  pub fn parse(args: impl Iterator<Item = OsString>) -> Args;  // --compte X, --compte=X, --version ; le reste est ignoré
  // shortcut.rs
  pub const WINDOW_PROGRAM: &str = "riotdroidw.exe";
  pub fn window_program(exe: &Path) -> PathBuf;  // le voisin riotdroidw.exe s'il existe, sinon exe
  // desktop.rs (sans effet hors de Windows)
  pub fn focus_window(title: &str) -> bool;      // FindWindowW, ShowWindow(SW_RESTORE), SetForegroundWindow
  pub fn allow_foreground();                     // AllowSetForegroundWindow(ASFW_ANY)
  pub fn error_box(text: &str);                  // MessageBoxW, titre « RiotDroid »
  ```

- [ ] **Step 1: Écrire les tests** : `parse` pour chaque forme, `--compte` sans valeur → `Window(None)` ; `create_shortcut` vise `riotdroidw.exe` quand il est à côté de l'exe donné (menu et compte), l'exe donné sinon. Les textes des scripts PowerShell ne changent pas.
- [ ] **Step 2: Vérifier l'échec**, puis écrire `args.rs`, `window_program` (appelée dans `create_shortcut`) et `desktop.rs` (blocs `extern "system"` écrits à la main, comme `update.rs`).
- [ ] **Step 3: Ressources.** `riotdroid.rc` prend `OriginalFilename` d'une macro `RD_FICHIER` ; `riotdroidw.rc` contient `#include "riotdroid.rc"`. `build.rs` appelle `embed_resource::compile_for` une fois par programme.
- [ ] **Step 4: Écrire `src/bin/riotdroidw.rs`** (`#![windows_subsystem = "windows"]` ; hors de Windows, `main` écrit « riotdroidw ne marche que sous Windows. » et rend 1). Déroulé :
  1. `--version` : écrit `riotdroidw <version>` et sort, sans fenêtre ni verrou.
  2. `lock(<config>/fenetre.toml)`. Déjà pris : lancer le compte demandé s'il existe et si Android est prêt, `focus_window(TITLE)`, sortir avec 0.
  3. `clean_old` pour les deux programmes ; supprimer un `etat.toml` en échec ; lire les faits.
  4. Compte demandé : `Event::Open`, ou l'avis « Compte « X » inconnu. ».
  5. `eframe::run_native(TITLE, …)` avec l'icône de `assets/riotdroid.ico`. Une erreur → `error_box` avec le texte de la spec, code 1.
  - Toutes les 500 ms : `read_facts`, `Job::poll`. `camera_state` seulement au départ et après un travail.
  - Dans un fil à part, réveil par `request_repaint` : recherche de mise à jour (15 s, si `cfg.maj` et `installed_dir`) et `pick_app` (annulé : rien).
  - Avant chaque lancement : `allow_foreground()`.
  - `Update` réussi : rendre `fenetre.lock`, lancer le nouveau `riotdroidw.exe`, sortir.
  - `Config` illisible : son erreur en avis, tout est bloqué.
- [ ] **Step 5: Vérifier** : tests et clippy des deux cibles ; compilé pour `x86_64-pc-windows-gnu`, `riotdroidw.exe --version | cat` sous Wine écrit la version ; sous Wine avec Xvfb et des comptes fictifs, une capture montre la liste (la regarder, et la comparer à la spec).
- [ ] **Step 6: Commit** : `git add Cargo.toml Cargo.lock build.rs assets src tests && git commit -m "Fenêtre des comptes : programme riotdroidw.exe et raccourcis"`

---

### Task 6: Installateur, mise à jour et publication à deux programmes

**Files:**
- Modify: `src/update.rs`, `src/main.rs`, `installateur/{construire.sh,riotdroid.nsi,essai-wine.sh}`, `.github/workflows/{verifier,publier}.yml`
- Test: `tests/update_test.rs`, tests internes de `src/update.rs`

**Interfaces:**
- Produces:
  ```rust
  pub struct Asset { pub sha256: String, pub size: u64 }
  pub struct Latest { pub version: Version, pub main: Asset, pub window: Asset }
  ```
  `apply` garde sa signature. `version.toml` : `version`, `sha256`, `taille`, `fenetre_sha256`, `fenetre_taille`. `construire.sh <riotdroid.exe> <riotdroidw.exe> <version> <sortie>`.

- [ ] **Step 1: Écrire les tests** (serveur local et faux `CommandRunner` existants)

```rust
both_programs_are_replaced            // après apply : les deux nouveaux en place, les deux « .ancien.exe » gardés
corrupt_window_program_changes_nothing // empreinte de riotdroidw fausse : les deux anciens intacts, aucun « .nouveau.exe »
window_program_of_another_version     // --version rend "riotdroidw 9.9.9" : erreur, rien ne change
window_program_missing_before         // riotdroidw.exe absent au départ : il est posé
description_without_window_is_refused // version.toml sans fenetre_* : erreur
main_program_is_replaced_last         // ordre des renommages vu par Files : riotdroidw puis riotdroid
failed_main_swap_restores_the_window  // renommage de riotdroid refusé : l'ancien riotdroidw est revenu
failed_window_restore_is_not_restored // et si ce retour échoue : NotRestored, dont le texte nomme riotdroidw.ancien.exe
clean_old_removes_both                // chacun seulement si son programme existe
```

- [ ] **Step 2: Vérifier l'échec**, puis adapter `update.rs`. Les deux programmes sont téléchargés, synchronisés et essayés avant le premier renommage ; `comptes` n'est essayé que sur `riotdroid`. `riotdroidw.exe` d'abord, `riotdroid.exe` en dernier.
- [ ] **Step 3: Installateur.** `riotdroid.nsi` : pose et retire `riotdroidw.exe` (et ses `.ancien`, `.nouveau`, `.part`) ; `VerifierFerme` contrôle les deux programmes ; la case de la dernière page devient « Ouvrir RiotDroid » et lance `riotdroidw.exe`, avec le texte « RiotDroid te proposera de préparer Android (environ 10 Go), puis de créer ton premier compte. »
- [ ] **Step 4: `essai-wine.sh`** : les essais 1 à 6 couvrent les deux programmes ; l'essai 3 est refait avec seulement `riotdroidw.exe` occupé (ouvert en écriture exclusive) ; l'essai 6 vérifie que `maj` remplace les deux et que `riotdroidw.exe --version` rend la nouvelle version.
- [ ] **Step 5: Workflows.** `publier.yml` : les deux programmes dans l'artefact et la publication (5 fichiers : installateur, deux exes, `version.toml`, licences), `--version` et `ProductVersion` des deux, `dumpbin` sans `vcruntime` pour les deux, cible du raccourci = `riotdroidw.exe`.
- [ ] **Step 6: Vérifier** : `cargo test --locked` et `installateur/essai-wine.sh` passent ; `actionlint` ne dit rien.
- [ ] **Step 7: Commit** : `git add src installateur .github tests && git commit -m "Installateur et mise à jour : riotdroid.exe et riotdroidw.exe"`

---

### Task 7: README

**Files:**
- Modify: `README.md`

- [ ] **Step 1:** « Utilisation » commence par la fenêtre des comptes (ouvrir, changer, ajouter, supprimer, installer Riot Mobile, mettre à jour) ; les commandes passent dans une section « Dans un terminal ». Dire que fermer la fenêtre des comptes ne ferme pas Riot Mobile, et que seule la préparation d'Android ouvre une fenêtre noire. Rust 1.95 pour compiler. « Publier une version » cite les cinq fichiers.
- [ ] **Step 2: Vérifier** chaque texte de bouton cité contre `src/launcher/view.rs`.
- [ ] **Step 3: Commit** : `git add README.md && git commit -m "README : fenêtre des comptes"`

---

## Après les tâches (avec NickNqck)

Pousser `dev`, attendre que « Vérifier » soit vert, puis lui donner un installateur d'essai. À vérifier sur son PC :

1. Le raccourci « RiotDroid » ouvre la fenêtre, sans terminal, même un instant ; `Test` et `Test2` sont là.
2. « Ouvrir » sur `Test`, puis sur `Test2` : la même fenêtre Riot Mobile bascule ; les états affichés suivent.
3. Raccourci « RiotDroid - Test », fenêtre des comptes fermée, puis déjà ouverte.
4. Fermer la fenêtre des comptes pendant que Riot Mobile est ouvert, puis la rouvrir : le compte est « Ouvert ».
5. Ajouter `Essai`, l'ouvrir, fermer, le supprimer ; `Test` et `Test2` sont toujours connectés.
6. Installer Riot Mobile depuis son fichier `.apkm` ; annuler le choix du fichier.
7. Scan d'un QR code : le cadre vert suit toujours la souris.
8. Écran à 125 ou 150 % : textes nets, rien de coupé.
9. Mise à jour vers une version d'essai depuis le bandeau : la fenêtre se rouvre.

La `v1.0.0` n'est étiquetée qu'ensuite, avec son accord.
