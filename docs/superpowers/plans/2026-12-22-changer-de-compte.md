# Changer de compte dans la même fenêtre Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Lancer un compte pendant qu'un autre est ouvert fait passer la fenêtre RiotDroid existante sur ce compte.

**Architecture:** Le premier RiotDroid écoute sur `127.0.0.1` et range les demandes dans une boîte (`Inbox`). Le second lui envoie son choix, puis se termine. Un fil de la fenêtre lit la boîte, change d'utilisateur Android avec `account_ops::enter`, puis prévient la fenêtre par `UserEvent`.

**Tech Stack:** Rust ≥ 1.88, bibliothèque standard (`std::net`, `std::sync`), `toml` et `tempfile` déjà présents, winit. Aucune nouvelle dépendance.

**Spec:** `docs/superpowers/specs/2026-12-22-changer-de-compte-design.md`

## Global Constraints

- `cargo test --locked`, `cargo clippy --all-targets --locked -- -D warnings` et `cargo fmt --check` propres à chaque commit.
- Textes et commentaires en français, tutoiement. Aucun lien de session Claude dans les commits. Ne jamais committer `spikes/`.
- Écoute sur `127.0.0.1` uniquement, port 0 (choisi par le système), jeton obligatoire.
- Fichier : `instance.toml`, dans le même dossier que `comptes.toml`, écrit par `NamedTempFile` puis renommé.
- Pendant un changement, aucun toucher, texte ou collage n'est envoyé à Android.
- Aucun test ne touche `%APPDATA%` ni un vrai émulateur.
- Un échec de l'écoute ou du fichier n'empêche pas RiotDroid de s'ouvrir : avertissement `⚠`.

## Review Focus

1. Double-clic impatient : `Test2` lancé pendant le démarrage de `Test` (environ une minute). La demande est gardée puis suivie. → Tâche 1, `request_before_window_is_kept`
2. RiotDroid tué par le Gestionnaire des tâches, port repris par un autre programme muet ou bavard : démarrage normal en moins de 3 s. → Tâche 1, `stale_file_*`
3. `Test2` lancé juste après la fermeture de `Test` : attente, puis démarrage normal. → Tâche 1, `closing_instance_is_waited_for`
4. Changement raté (compte absent d'Android, Riot Mobile manquant) : le titre n'affiche plus l'ancien compte, relancer réessaie. → Tâche 2, `failure_forgets_current_account`
5. Coupure et reconnexion à l'émulateur pendant ou après un changement : le titre garde le nouveau compte. → Tâche 2, `title_priorities`

---

### Task 1: Un seul RiotDroid, qui reçoit les demandes des suivants

**Files:**
- Create: `src/instance.rs`, `tests/instance_test.rs`
- Modify: `src/lib.rs`, `src/menu.rs` (dérivations de `Selection` : `Clone, Debug, PartialEq`)

**Interfaces:**
- Consumes: `menu::Selection`, `accounts::validate_name`.
- Produces:

```rust
pub fn instance_path() -> Option<PathBuf>;               // <dossier de comptes.toml>/instance.toml

#[derive(Clone)] pub struct Inbox { /* récepteur partagé, drapeau de fermeture */ }
impl Inbox {
    pub fn next(&self) -> Option<Selection>;             // bloque ; None une fois fermée ; saute aux demandes les plus récentes
    pub fn close(&self);                                 // les demandes suivantes reçoivent FERMETURE
}

pub struct Instance { pub inbox: Inbox, /* … */ }        // Drop : arrête l'écoute, supprime le fichier s'il porte encore son jeton
impl Instance { pub fn start(path: &Path) -> anyhow::Result<Instance>; }

#[derive(Debug, PartialEq)] pub enum Handover { NoInstance, Accepted }
pub fn hand_over(path: &Path, sel: &Selection, say: &dyn Fn(&str)) -> anyhow::Result<Handover>;
```

Protocole (UTF-8, une ligne par champ, fin par `\n`) :
- demande : `RIOTDROID 1 <jeton>`, puis `compte` ou `nouveau`, puis `<nom>` ;
- réponse : `RIOTDROID OK` ou `RIOTDROID FERMETURE`. Demande invalide : connexion fermée sans réponse.

- [ ] **Step 1: Écrire les tests** (`tests/instance_test.rs`, dossier temporaire ; `existing("Test2")` = `Selection::Existing(Account { name, user: 11 })`)

```rust
#[test] fn request_reaches_the_running_instance()
    // hand_over → Accepted ; inbox.next() == Some(existing) avec name "Élise Main" (user ignoré par le protocole : 0 à l'arrivée)
#[test] fn new_account_request()                  // Selection::New("Smurf") arrive tel quel
#[test] fn request_before_window_is_kept()        // hand_over puis, 300 ms après seulement, next() == Some(..)
#[test] fn only_the_latest_request_is_followed()  // 3 demandes avant next() : renvoie la 3e, puis bloque (close() → None)
#[test] fn no_file_means_no_instance()
#[test] fn stale_file_refused_connection()        // Instance détruite, ancien fichier réécrit : NoInstance
#[test] fn stale_file_silent_program()            // TcpListener qui accepte sans répondre : NoInstance en moins de 3 s
#[test] fn stale_file_other_program()             // répond "HTTP/1.1 400\r\n" : NoInstance
#[test] fn wrong_token_is_ignored()               // réponse vide, inbox sans demande
#[test] fn web_page_request_is_ignored()          // "POST / HTTP/1.1\r\n…" : réponse vide, inbox sans demande
#[test] fn invalid_name_is_ignored()              // "../x" et 33 caractères
#[test] fn huge_request_is_cut()                  // 1 Mo sans \n : connexion fermée, une demande valide passe ensuite
#[test] fn closing_instance_is_waited_for()       // close(), puis Drop après 700 ms : NoInstance, `say` appelé une seule fois avec
                                                  // "RiotDroid est en train de se fermer, un instant…"
#[test] fn drop_keeps_a_newer_file()              // fichier remplacé par un autre jeton : Drop ne le supprime pas
#[test] fn listens_on_loopback_only()             // adresse d'écoute == 127.0.0.1
```

- [ ] **Step 2: Vérifier l'échec** — `cargo test --test instance_test` : module absent.
- [ ] **Step 3: Implémenter `src/instance.rs`.** Valeurs :
  - `instance.toml` : `port` (u16) et `jeton` (32 caractères hexadécimaux, deux `RandomState::new().build_hasher().finish()`).
  - Écoute non bloquante, relue toutes les 50 ms, un client à la fois ; 1024 octets lus au plus ; lecture et écriture limitées à 2 s, connexion à 1 s.
  - `next` relit le drapeau de fermeture toutes les 200 ms (`recv_timeout`).
  - `hand_over` après `FERMETURE` : nouvel essai toutes les 500 ms, 90 s au plus, puis erreur `RiotDroid ne se ferme pas. Lance « riotdroid stop », puis réessaie.`
- [ ] **Step 4: Vérifier** — `cargo test --test instance_test` vert, dix fois de suite ; suite complète, clippy, fmt.
- [ ] **Step 5: Commit** — `Instance unique : un second RiotDroid transmet son compte au premier`

---

### Task 2: Logique du changement et titre de la fenêtre

**Files:**
- Create: `src/switch.rs`, `src/title.rs`, `tests/switch_test.rs`, `tests/title_test.rs`
- Modify: `src/lib.rs`, `src/menu.rs`, `tests/menu_test.rs`

**Interfaces:**
- Consumes: `menu::Selection`, `accounts::{Account, Registry}`, `account_ops::{enter, ShortcutFn}`, `app::launch`.
- Produces:

```rust
// menu.rs
pub fn resolve(reg: &Registry, sel: &Selection) -> anyhow::Result<Selection>;
    // nom présent → Existing du registre ; New absent → New ; Existing absent → erreur de select_named

// switch.rs
#[derive(Debug, Clone, PartialEq)]
pub enum SwitchEvent { Started(String), Opened(String), Failed(String), Focus }
pub fn open_account(r: &dyn CommandRunner, cfg: &Config, reg_path: &Path, sel: &Selection, shortcut: &ShortcutFn) -> anyhow::Result<Account>;
    // Registry::load, resolve, enter, app::launch
pub fn run_requests(next: &dyn Fn() -> Option<Selection>, current: Option<String>,
                    open: &dyn Fn(&Selection) -> anyhow::Result<Account>, notify: &dyn Fn(SwitchEvent));

// title.rs
#[derive(Default)] pub struct Title { pub account: Option<String>, pub switching: Option<String>,
                                      pub error: Option<String>, pub notice: Option<String>, pub lost: bool }
impl Title { pub fn text(&self) -> String; pub fn apply(&mut self, ev: &SwitchEvent); }
```

- [ ] **Step 1: Écrire les tests**

```rust
// switch_test.rs
#[test] fn switches_and_notifies()        // courant "Test", demande "Test2" → [Started("Test2"), Opened("Test2")]
#[test] fn same_account_only_focuses()    // "test" (casse) alors que "Test" est ouvert → [Focus], open jamais appelé
#[test] fn failure_forgets_current_account()
    // open échoue pour "Test2" → [Started, Failed(texte)] ; demande suivante "Test" (l'ancien) → open appelé de nouveau
#[test] fn open_account_uses_fresh_registry()   // FakeRunner : bascule vers l'id du registre, pas celui de la demande ; puis monkey
#[test] fn missing_app_is_a_failure()           // Err contenant "Riot Mobile n'est pas installé"

// menu_test.rs
#[test] fn resolve_cases()                // New("smurf") déjà créé → Existing("Smurf") ; New libre → New ; Existing inconnu → Err

// title_test.rs
#[test] fn title_texts()
    // défaut "RiotDroid — Riot Mobile" ; account "Élise" → "RiotDroid — Élise" ;
    // switching → "RiotDroid — ouverture de « Test2 »…" ; lost → "RiotDroid — connexion perdue, reconnexion…" ;
    // error → "RiotDroid — <texte>" ; notice → le texte seul
#[test] fn title_priorities()             // switching > notice > lost > error > account ; lost puis retour → nouveau compte
#[test] fn apply_events()
    // Started : switching rempli, error et notice vidés ; Opened : account = nom, switching vidé ;
    // Failed : account = None, error rempli ; Focus : rien ne change
```

- [ ] **Step 2: Vérifier l'échec** — `cargo test --test switch_test --test title_test --test menu_test`.
- [ ] **Step 3: Implémenter.** Comparaison des noms sans tenir compte de la casse, comme `Registry::find`. `run_requests` écrit aussi l'échec sur la sortie d'erreur : `✘ <texte>`.
- [ ] **Step 4: Vérifier** — tests verts, suite complète, clippy, fmt.
- [ ] **Step 5: Commit** — `Comptes : logique du changement de compte et titre de la fenêtre`

---

### Task 3: Branchement dans la fenêtre et au lancement

**Files:**
- Modify: `src/window.rs`, `src/main.rs`, `tests/config_test.rs` (retrait du test de `window_title`, repris par `title_test`), `README.md`

**Interfaces:**
- Consumes: tout ce que produisent les tâches 1 et 2.
- Produces:

```rust
pub type OpenAccount = Arc<dyn Fn(&Selection) -> anyhow::Result<Account> + Send + Sync>;
pub fn run_window(cfg: &Config, inbox: Option<Inbox>, open: OpenAccount) -> anyhow::Result<()>;
pub enum UserEvent { FrameReady, Connected, Lost, Switch(SwitchEvent) }   // remplace Status(String)
pub fn accepts_input(title: &Title) -> bool;                              // faux pendant un changement
```

- [ ] **Step 1: Écrire le test** (dans `window.rs`, module `tests`)

```rust
#[test] fn input_is_ignored_while_switching()   // Title par défaut → true ; switching = Some → false ; error = Some → true
```

- [ ] **Step 2: Vérifier l'échec** — `cargo test --lib window`.
- [ ] **Step 3: Modifier `window.rs`.**
  - `Title` remplace `window_title`, `title`, `notice` et `TITLE_LOST` ; chaque événement recalcule le titre.
  - Un fil `riotdroid-comptes` exécute `run_requests(inbox.next, cfg.account_name, open, proxy)`. Sans `inbox`, pas de fil.
  - `Started` : doigt relâché, puis souris, molette, clavier et collage ignorés tant que `accepts_input` est faux. La position de la souris reste suivie.
  - `Started` et `Focus` : `set_minimized(false)`, puis `focus_window()`.
  - `CloseRequested` : `inbox.close()` avant de cacher la fenêtre. `run_window` attend ensuite la fin du fil, 90 s au plus.
- [ ] **Step 4: Modifier `run` dans `main.rs`.** Ordre : choix du compte ; `hand_over` ; `Accepted` → affiche `RiotDroid est déjà ouvert : « <nom> » s'y ouvre.` et code 0 ; `NoInstance` → `Instance::start` (échec : `⚠ Changement de compte indisponible : <cause>`, suite sans `inbox`), Ctrl+C, `run_all`. `Instance` vit jusqu'après `run_all`, donc jusqu'à l'arrêt de l'émulateur. `open` appelle `switch::open_account` avec `SystemRunner` et `create_shortcut`.
- [ ] **Step 5: README.** Section des comptes : remplacer « Un seul compte à la fois… » par le changement de compte dans la fenêtre ouverte. Section caméra : retirer « Un seul RiotDroid à la fois » et la ligne « un second RiotDroid lancé en même temps » de la liste des essais restants.
- [ ] **Step 6: Vérifier** — `cargo test --locked`, clippy (Linux et `x86_64-pc-windows-gnu`), fmt.
- [ ] **Step 7: Commit** — `Fenêtre : un compte lancé en plus s'ouvre dans la fenêtre existante`

---

## À vérifier sous Windows (pas automatisable ici)

1. `Test` ouvert, raccourci `Test2` : le terminal se ferme, la fenêtre passe devant et affiche `Test2`, puis retour à `Test`.
2. Après un changement : scan d'un QR code avec le nouveau compte, cadre vert présent.
3. `Test2` lancé pendant le démarrage de `Test`, puis juste après sa fermeture.
4. Même compte lancé deux fois, fenêtre réduite : elle revient devant.
5. Nouveau compte créé depuis le menu pendant qu'un autre est ouvert.
6. Aucune demande du pare-feu Windows au premier lancement.
