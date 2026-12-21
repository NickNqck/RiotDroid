# RiotDroid : plusieurs comptes Riot, sans compte Google — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** RiotDroid sans Play Store ni compte Google : Riot Mobile installé depuis un fichier, et autant de comptes Riot que voulu, chacun dans son propre utilisateur Android, choisi par un menu ou par un raccourci du bureau.

**Architecture:** Image `google_apis` (sans Play Store, `adb root` permis). Un compte Riot = un utilisateur Android secondaire : la base (Android, APK de Riot Mobile) est commune, les données sont séparées par Android. RiotDroid tient un registre `comptes.toml` (nom → id Android), choisit le compte avant de démarrer l'émulateur, puis bascule sur l'utilisateur Android du compte avant de lancer Riot Mobile.

**Tech Stack:** existant (Rust ≥ 1.88, `CommandRunner`, `zip` 2, `toml`, `serde`, `tempfile` en dev). Aucune nouvelle dépendance.

**Spec:** `docs/superpowers/specs/2026-12-21-comptes-sans-google-design.md` (complète les specs du 20/12/2026)

## Global Constraints

- Toutes les règles v1 et v2 restent : arguments un par un (`Command::arg`), textes utilisateur en français, commits « Zone : description » en français, aucun lien de session Claude, la caméra ne bloque jamais RiotDroid.
- Image : `system-images;android-34;google_apis;x86_64` ; override AVD `PlayStore.enabled` = `no`. Ancienne image reconnue : `google_apis_playstore` dans `image.sysdir.1` de `config.ini`, ou `PlayStore.enabled=yes`.
- `adb shell` recolle ses arguments en une ligne de commande pour le shell d'Android : toute valeur variable (nom de compte) passe par `users::sh_quote` (apostrophes simples, `'` → `'\''`).
- `MAX_USERS` = `64` (`setprop fw.max_users 64` après `adb root`, à chaque session). Attente de `adb root` : `shell id -u` = `0`, toutes les 1 s, 20 s au plus.
- Comptes = utilisateurs Android d'id ≥ 10 ; l'utilisateur 0 n'est jamais un compte.
- Création : `pm create-user <nom>` (sortie `Success: created user id <N>`), puis `settings put --user <N> secure user_setup_complete 1`, puis `pm install-existing --user <N> com.riotgames.mobile.leagueconnect` si Riot Mobile est installé pour l'utilisateur 0.
- Bascule : `am switch-user <id>` ; prête quand `am get-current-user` = id ET `getprop sys.user.<id>.ce_available` = `true` ; toutes les 1 s, 60 s au plus ; puis `am stop-user <autre>` pour chaque autre utilisateur d'id ≥ 10 marqué `running`.
- Installation : `adb install-multiple -r --user all <apk…>`, chaque fichier un argument.
- Registre : `BaseDirs::config_dir()/RiotDroid/comptes.toml`, tables `[[compte]]` avec `nom` (String) et `utilisateur` (u32). Écriture par fichier temporaire puis renommage.
- Nom de compte : 1 à 32 caractères ; chaque caractère `char::is_alphanumeric()` ou ` `, `-`, `_` ; pas d'espace au début ni à la fin ; unique sans tenir compte de la casse.
- Raccourcis : `RiotDroid.lnk` (menu) et `RiotDroid - <nom>.lnk` ; le nom passe par la variable d'environnement `RIOTDROID_ACCOUNT`, jamais collé dans le script ; arguments du raccourci de compte : `--compte "<nom>"`.
- Titre de la fenêtre : `RiotDroid — <nom>`.
- Messages fixes :
  - `NOT_INSTALLED` : « Riot Mobile n'est pas installé dans l'émulateur. Télécharge-le (.apk, .xapk ou .apkm) puis lance `riotdroid install <fichier>`. »
  - Migration : « L'appareil virtuel utilise l'image avec Play Store, qui demande un compte Google. Il va être recréé sans Play Store : les données de l'émulateur seront effacées et l'ancienne image (~1,5 Go) supprimée. Continuer ? (o/N) »
  - Refus de la migration : « Appareil virtuel gardé tel quel. RiotDroid ne peut pas l'utiliser sans compte Google : relance `riotdroid setup` pour le remplacer. »

## Review Focus

1. **Nom de compte avec espace ou accent** (« Mon Smurf », « Élise ») : il arrive intact à `pm create-user`, dans `comptes.toml` et dans le nom du raccourci. Tests dans Task 3 (`sh_quote`) et Task 5 (raccourci).
2. **Utilisateur qui vient de v1/v2** (appareil virtuel avec Play Store) : `setup` propose la migration ; un refus ne touche à rien et donne la marche à suivre. Test dans Task 1.
3. **Fichier .xapk/.apkm, fichier chiffré ou autre appli** : installation de tous les .apk, ou erreur française claire, jamais de panique. Tests dans Task 2.
4. **Limite d'utilisateurs non levée** (`adb root` refusé, `fw.max_users` ignoré) : erreur qui donne la limite lue, pas de compte à moitié créé dans le registre. Tests dans Task 3 et Task 5.
5. **Registre et Android désaccordés** (compte supprimé dans Android, `comptes.toml` abîmé) : message qui explique, aucun autre compte perdu, fichier abîmé jamais écrasé. Tests dans Task 4 et Task 5.

---

### Task 1: Image sans Play Store et migration de l'appareil virtuel

**Files:**
- Modify: `src/setup.rs` (`SYSTEM_IMAGE`, migration), `src/avd.rs` (override, détection), `src/app.rs` (plus de Play Store), `src/flow.rs` (plus de `PLAY_STORE_MESSAGE`), `src/main.rs`
- Test: `tests/setup_test.rs`, `tests/app_test.rs`, `tests/main_flow_test.rs`

**Interfaces:**
- Produces:
  - `SYSTEM_IMAGE` et `PlayStore.enabled = "no"` (Global Constraints) ; `pub const OLD_SYSTEM_IMAGE: &str = "system-images;android-34;google_apis_playstore;x86_64";`
  - `avd::uses_play_store(cfg: &Config) -> bool` (Global Constraints) ; `flow::needs_setup` vrai aussi dans ce cas.
  - `run_setup_with` gagne un dernier paramètre `confirm: &dyn Fn(&str) -> bool` ; `run_setup` le branche sur une lecture de la console (`o`/`O` = oui, tout le reste = non). Si `uses_play_store` : `confirm(MIGRATION)` ; non → `Err(REFUSED)` sans aucun appel ; oui → `emulator::stop_if_installed`, puis le chemin existant (installation de l'image, `create avd --force`, patch), puis `sdkmanager --uninstall OLD_SYSTEM_IMAGE` (échec = avertissement).
  - `app::launch(r, cfg) -> anyhow::Result<()>` : installé → monkey ; sinon `Err` avec `NOT_INSTALLED`. `Launched` et `PLAY_STORE_MESSAGE` disparaissent. `pub const NOT_INSTALLED: &str`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn new_image_has_no_play_store() { assert_eq!(SYSTEM_IMAGE, "system-images;android-34;google_apis;x86_64"); assert!(AVD_OVERRIDES.contains(&("PlayStore.enabled", "no"))); }
#[test] fn old_avd_is_detected() { /* config.ini avec image.sysdir.1=system-images\android-34\google_apis_playstore\x86_64\ → true ; avec google_apis → false */ }
#[test] fn refused_migration_touches_nothing() { /* confirm → false : Err == REFUSED, FakeRunner sans aucun appel, config.ini inchangé */ }
#[test] fn accepted_migration_recreates_and_uninstalls_old_image() { /* confirm → true : appels avdmanager create … --force puis sdkmanager --uninstall OLD_SYSTEM_IMAGE, dans cet ordre */ }
#[test] fn missing_app_is_an_error_with_install_hint() { /* pm list packages sans Riot → Err contenant "riotdroid install" ; aucun appel "market://" */ }
```

- [ ] **Step 2: Run tests to verify they fail** — `cargo test --test setup_test --test app_test` → FAIL
- [ ] **Step 3: Implement** ; mettre à jour tous les appels de `run_setup_with` et de `app::launch` (tests compris).
- [ ] **Step 4: Run tests** — `cargo test` puis `cargo clippy --all-targets -- -D warnings` → PASS
- [ ] **Step 5: Commit** — `git add -A && git commit -m "Installation : image sans Play Store et migration de l'appareil virtuel"`

---

### Task 2: Installer Riot Mobile depuis un fichier

**Files:**
- Create: `src/apk.rs`
- Modify: `src/emulator.rs` (`with_running`), `src/main.rs` (sous-commande `install`), `src/lib.rs`
- Test: `tests/apk_test.rs`, `tests/emulator_test.rs`

**Interfaces:**
- Produces:
  - `pub fn apk_parts(file: &Path, dest: &Path) -> anyhow::Result<Vec<PathBuf>>` : zip avec `AndroidManifest.xml` à la racine → `vec![file]` ; sinon extrait chaque entrée finissant par `.apk` (insensible à la casse, dossiers compris) dans `dest` sous son seul nom de fichier ; autres entrées ignorées, avec un avertissement si l'une finit par `.obb`. Pas un zip, ou zéro .apk → erreur « Ce fichier ne contient aucun .apk lisible (fichier chiffré ?) : utilise un .apk ou un .xapk. »
  - `pub fn install_args(serial: &str, parts: &[PathBuf]) -> Vec<OsString>` : `["-s", serial, "install-multiple", "-r", "--user", "all", parts…]`.
  - `pub fn install(r: &dyn CommandRunner, cfg: &Config, file: &Path) -> anyhow::Result<()>` : `apk_parts` vers un `tempfile::TempDir` (passer `tempfile` des dev-dependencies aux dependencies), adb, code ≠ 0 → « L'installation a échoué : <stderr> » ; puis `app::is_installed` faux → « Le fichier installé n'est pas Riot Mobile (com.riotgames.mobile.leagueconnect absent). »
  - `pub fn with_running<T>(r: &dyn CommandRunner, cfg: &Config, f: impl FnOnce() -> anyhow::Result<T>) -> anyhow::Result<T>` dans `emulator.rs` : `start` (sans caméra) ; `f` ; arrêt (`stop` + `wait_or_kill`) seulement si `start` a renvoyé un enfant, y compris quand `f` échoue.
  - `main` : `riotdroid install <fichier>` → `with_running(… install …)`, « Riot Mobile installé pour tous les comptes. », code 1 en cas d'erreur.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn single_apk_is_kept_as_is() { /* zip temp avec AndroidManifest.xml → vec![ce fichier] */ }
#[test] fn bundle_parts_are_extracted() { /* zip avec manifest.json, base.apk, config.arm64_v8a.apk, Android/obb/x.obb → 2 chemins dans dest, noms "base.apk" et "config.arm64_v8a.apk" */ }
#[test] fn non_zip_or_empty_bundle_is_french_error() { /* fichier texte → Err contenant ".xapk" ; zip sans .apk → même erreur */ }
#[test] fn install_args_are_separate() { /* chemin "C:\\Users\\Élise\\Mes apk\\base.apk" = un seul argument, après "all" */ }
#[test] fn wrong_app_is_reported() { /* FakeRunner : install OK, pm list packages sans Riot → Err "n'est pas Riot Mobile" */ }
#[test] fn with_running_stops_only_what_it_started() { /* start → Ok(None) : aucun "emu kill" ; f en erreur avec émulateur démarré → arrêt quand même */ }
```

- [ ] **Step 2: Run tests to verify they fail** — `cargo test --test apk_test --test emulator_test` → FAIL
- [ ] **Step 3: Implement `src/apk.rs`, `with_running` et la sous-commande**
- [ ] **Step 4: Run tests** — `cargo test` puis `cargo clippy --all-targets -- -D warnings` → PASS
- [ ] **Step 5: Commit** — `git add -A && git commit -m "Installation : Riot Mobile installé depuis un .apk, .xapk ou .apkm"`

---

### Task 3: Utilisateurs Android

**Files:**
- Create: `src/users.rs`
- Modify: `src/lib.rs`
- Test: `tests/users_test.rs`

**Interfaces:**
- Consumes: `CommandRunner`, `Config`, `app::is_installed`.
- Produces (toutes les commandes : `adb -s emulator-<console_port> shell …`, valeurs des Global Constraints) :
  - `pub const MAX_USERS: u32 = 64;` `pub struct AndroidUser { pub id: u32, pub name: String, pub running: bool }`
  - `pub fn sh_quote(s: &str) -> String`
  - `pub fn parse_created_user(stdout: &str) -> Option<u32>`, `pub fn parse_users(stdout: &str) -> Vec<AndroidUser>` (lignes `UserInfo{10:Mon Smurf:410} running`), `pub fn parse_max_users(stdout: &str) -> Option<u32>` (`Maximum supported users: 64`).
  - `pub fn prepare(r, cfg) -> anyhow::Result<()>` : `adb root` (« cannot run as root » → « Cette image ne permet pas adb root : relance `riotdroid setup`. »), attente de `id -u` = 0, `setprop fw.max_users 64`, puis `pm get-max-users` < 2 → « Android limite les comptes à <n> : impossible d'en ajouter. »
  - `pub fn create(r, cfg, name: &str) -> anyhow::Result<u32>` ; échec → « Création du compte impossible : <sortie> » (le texte d'Android contient la limite atteinte).
  - `pub fn remove(r, cfg, id: u32) -> anyhow::Result<()>` (`Success: removed user` attendu), `pub fn list(r, cfg) -> anyhow::Result<Vec<AndroidUser>>`.
  - `pub fn switch_to(r, cfg, id: u32, timeout: Duration) -> anyhow::Result<()>` ; délai dépassé → « Le compte n'a pas démarré dans l'émulateur en <s> s. »
  - `pub fn ensure_app(r, cfg, id: u32) -> anyhow::Result<bool>` : installé pour `id` (`pm list packages --user <id> <pkg>`) → true ; sinon installé pour 0 → `install-existing` → true ; sinon false.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn quote_survives_spaces_accents_and_apostrophes() { assert_eq!(sh_quote("Mon Smurf"), "'Mon Smurf'"); assert_eq!(sh_quote("l'Élise"), "'l'\\''Élise'"); }
#[test] fn parses_android_outputs() { /* "Success: created user id 11\n" → Some(11) ; "Error: couldn't create User.\n" → None ; liste "Users:\n\tUserInfo{0:Owner:c13} running\n\tUserInfo{10:Mon Smurf:410}\r\n" → [(0,"Owner",true),(10,"Mon Smurf",false)] ; max "Maximum supported users: 64" → Some(64) */ }
#[test] fn create_quotes_name_and_finishes_setup() { /* FakeRunner : l'argument après "create-user" == "'Mon Smurf'" ; puis settings put --user 11 secure user_setup_complete 1 ; puis install-existing --user 11 */ }
#[test] fn root_refused_is_french_error() {}
#[test] fn low_user_limit_is_reported() { /* get-max-users → 1 : Err contenant "1" */ }
#[test] fn switch_waits_then_stops_other_accounts() { /* get-current-user 0 puis 10, ce_available true ; liste avec 11 running → am stop-user 11 ; jamais stop-user 0 ni 10 */ }
#[test] fn switch_times_out() { /* get-current-user toujours 0, timeout 0 s → Err "n'a pas démarré" */ }
```

- [ ] **Step 2: Run tests to verify they fail** — `cargo test --test users_test` → FAIL
- [ ] **Step 3: Implement `src/users.rs`** (attentes injectables : le délai est un paramètre, la pause d'1 s ne s'applique pas quand il reste 0)
- [ ] **Step 4: Run tests** — `cargo test` puis `cargo clippy --all-targets -- -D warnings` → PASS
- [ ] **Step 5: Commit** — `git add -A && git commit -m "Comptes : utilisateurs Android créés, listés, ouverts et supprimés"`

---

### Task 4: Registre des comptes et menu

**Files:**
- Create: `src/accounts.rs`, `src/menu.rs`
- Modify: `src/lib.rs`
- Test: `tests/accounts_test.rs`, `tests/menu_test.rs`

**Interfaces:**
- Produces:
  - `#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)] pub struct Account { #[serde(rename = "nom")] pub name: String, #[serde(rename = "utilisateur")] pub user: u32 }`
  - `pub struct Registry { pub accounts: Vec<Account> }` (fichier : `[[compte]]`) ; `pub fn accounts_path() -> Option<PathBuf>` ; `Registry::load(path) -> anyhow::Result<Registry>` (absent → vide ; illisible → « comptes.toml illisible (<chemin>) : <erreur>. Corrige ou supprime ce fichier. ») ; `save(&self, path) -> anyhow::Result<()>` (temporaire + renommage, dossiers créés) ; `find(&self, name) -> Option<&Account>` (casse ignorée) ; `add(&mut self, Account) -> anyhow::Result<()>` (doublon → « Le compte « X » existe déjà. ») ; `remove(&mut self, name) -> Option<Account>`.
  - `pub fn validate_name(name: &str) -> anyhow::Result<()>` (Global Constraints ; message qui cite les caractères permis).
  - `pub enum Selection { Existing(Account), New(String) }`
  - `pub fn choose(reg: &Registry, input: &mut dyn BufRead, out: &mut dyn Write) -> anyhow::Result<Selection>` dans `menu.rs` : affiche « Comptes RiotDroid : », `  1. <nom>`…, `  a. Ajouter un compte`, « Ton choix : » ; numéro valide → `Existing` ; `a`/`A` → demande « Nom du compte : » jusqu'à un nom valide et nouveau → `New` ; autre → « Choix invalide. » et redemande ; registre vide → directement « Aucun compte. Nom du premier compte : » ; fin de l'entrée → Err « Aucun compte choisi. »

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn names_follow_the_rules() { /* ok : "Main", "Mon Smurf", "Élise_2", "a-b" ; refus : "", " Main", "Main ", "a/b", "a\"b", 33 caractères */ }
#[test] fn registry_round_trip_in_accented_folder() { /* save puis load == ; le fichier contient "[[compte]]", "nom = \"Mon Smurf\"", "utilisateur = 10" */ }
#[test] fn duplicate_is_case_insensitive() { /* "main" après "Main" → Err */ }
#[test] fn broken_file_is_reported_and_kept() { /* contenu "pas du toml [[" → Err contenant "comptes.toml" ; fichier inchangé */ }
#[test] fn menu_picks_by_number_and_retries() { /* entrée "9\n2\n" sur 2 comptes → Existing(2e) ; la sortie contient "Choix invalide." */ }
#[test] fn menu_adds_with_valid_new_name() { /* entrée "a\nMain\nbad/name\nSmurf\n" avec "Main" existant → New("Smurf") */ }
#[test] fn empty_registry_asks_first_name() { /* entrée "Main\n" → New("Main") ; sortie contient "Aucun compte." */ }
#[test] fn closed_input_is_an_error() {}
```

- [ ] **Step 2: Run tests to verify they fail** — `cargo test --test accounts_test --test menu_test` → FAIL
- [ ] **Step 3: Implement `src/accounts.rs` et `src/menu.rs`**
- [ ] **Step 4: Run tests** — `cargo test` puis `cargo clippy --all-targets -- -D warnings` → PASS
- [ ] **Step 5: Commit** — `git add -A && git commit -m "Comptes : registre comptes.toml et menu de choix"`

---

### Task 5: Ajouter, supprimer, ouvrir un compte ; raccourcis par compte

**Files:**
- Create: `src/account_ops.rs`
- Modify: `src/shortcut.rs`, `src/setup.rs` (appel du raccourci), `src/main.rs` (sous-commandes), `src/lib.rs`
- Test: `tests/account_ops_test.rs`, `tests/shortcut_test.rs`

**Interfaces:**
- Consumes: Tasks 2–4.
- Produces:
  - `shortcut::create_shortcut(r, exe: &Path, account: Option<&str>) -> anyhow::Result<PathBuf>` : nom `RiotDroid.lnk` ou `RiotDroid - <nom>.lnk`, variable `RIOTDROID_ACCOUNT` (absente si `None`), `Arguments = '--compte "' + $env:RIOTDROID_ACCOUNT + '"'` seulement pour un compte. `pub fn shortcut_name(account: Option<&str>) -> String`. `pub fn remove_shortcut(r, account: &str) -> anyhow::Result<()>` : `Remove-Item -LiteralPath` du `.lnk` du Bureau réel, absent = Ok.
  - `pub type ShortcutFn<'a> = dyn Fn(&str) -> anyhow::Result<PathBuf> + 'a;`
  - `pub fn add(r, cfg, reg_path: &Path, name: &str, shortcut: &ShortcutFn) -> anyhow::Result<Account>` : `validate_name` et doublon **avant** l'émulateur ; `users::prepare` + `users::create` ; puis registre ajouté et sauvé ; puis raccourci (échec = avertissement « Raccourci non créé : … »). Si la sauvegarde échoue : erreur qui cite l'id Android créé.
  - `pub fn remove(r, cfg, reg_path, name, confirm: &dyn Fn(&str) -> bool, unshortcut: &dyn Fn(&str) -> anyhow::Result<()>) -> anyhow::Result<()>` : compte inconnu → « Compte « X » inconnu. » ; `confirm` reçoit « Supprimer le compte « X » et toutes ses données ? Tape son nom pour confirmer : » et compare la saisie au nom exact ; non → « Suppression annulée. » (Ok, rien touché) ; oui → `users::remove` (utilisateur déjà absent de `users::list` = avertissement, on continue) ; registre ; raccourci (échec = avertissement).
  - `pub fn enter(r, cfg, reg_path, sel: &Selection, shortcut: &ShortcutFn) -> anyhow::Result<Account>` (émulateur déjà démarré) : `prepare` ; `New` → comme `add` sans relancer l'émulateur ; `Existing` absent de `users::list` → « Le compte « X » n'existe plus dans l'émulateur : supprime-le avec `riotdroid compte supprimer X` puis recrée-le. » ; `switch_to(…, 60 s)` ; `ensure_app` faux → `Err(NOT_INSTALLED)`.
  - `main` : `riotdroid comptes` (liste ou « Aucun compte. »), `riotdroid compte ajouter <nom>` (`add` dans `with_running`), `riotdroid compte supprimer <nom>` (`remove` dans `with_running`), `riotdroid shortcut [--compte <nom>]` (compte inconnu → erreur). Toutes : code 1 en cas d'erreur.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn account_shortcut_name_and_env() { /* shortcut_name(Some("Mon Smurf")) == "RiotDroid - Mon Smurf.lnk" ; env RIOTDROID_ACCOUNT == "Mon Smurf" ; aucun argument ne contient le nom ; script contient "--compte" */ }
#[test] fn menu_shortcut_has_no_account() { /* None → "RiotDroid.lnk", pas de RIOTDROID_ACCOUNT */ }
#[test] fn bad_name_never_starts_the_emulator() { /* add "a/b" → Err, FakeRunner sans appel */ }
#[test] fn add_registers_after_android_success() { /* create OK id 10 → comptes.toml contient Main/10, shortcut appelé avec "Main" */ }
#[test] fn android_failure_leaves_registry_untouched() { /* create-user → Error → Err ; comptes.toml inchangé */ }
#[test] fn remove_needs_exact_name() { /* confirm faux → Ok, aucun remove-user, compte gardé ; vrai → pm remove-user 10, compte retiré, unshortcut appelé ; l'autre compte reste */ }
#[test] fn missing_android_user_is_explained() { /* enter Existing absent de pm list users → Err contenant "compte supprimer" */ }
#[test] fn enter_switches_then_checks_app() { /* ordre : root…, switch-user 10, …, list packages --user 10 */ }
```

- [ ] **Step 2: Run tests to verify they fail** — `cargo test --test account_ops_test --test shortcut_test` → FAIL
- [ ] **Step 3: Implement** ; mettre à jour les appels existants de `create_shortcut` (`None`).
- [ ] **Step 4: Run tests** — `cargo test` puis `cargo clippy --all-targets -- -D warnings` → PASS
- [ ] **Step 5: Commit** — `git add -A && git commit -m "Comptes : ajout, suppression et ouverture d'un compte, raccourci par compte"`

---

### Task 6: Lancement par compte, README

**Files:**
- Modify: `src/flow.rs`, `src/main.rs`, `src/config.rs`, `src/window.rs`, `README.md`
- Test: `tests/main_flow_test.rs`, `tests/config_test.rs`

**Interfaces:**
- Consumes: Tasks 1–5.
- Produces:
  - `Config` gagne `#[serde(skip)] pub account_name: Option<String>` (`None`) ; `window::run_window` affiche « RiotDroid — <nom> » quand il est présent (sinon le titre actuel), y compris après une reconnexion.
  - `pub type EnterFn<'a> = dyn Fn(&dyn CommandRunner, &Config, &Selection) -> anyhow::Result<Account> + 'a;`
  - `run_all_with(r, cfg, window, setup, start, camera, enter: &EnterFn, sel: &Selection)` : setup si besoin → caméra → start → `enter` → `app::launch` → fenêtre avec `account_name = Some(account.name)`. Ordre des gardes inchangé (caméra relâchée après l'arrêt de l'émulateur) ; une erreur de `enter` arrête l'émulateur démarré et relâche la caméra.
  - `run_all(r, cfg, window, sel)` branche `account_ops::enter` avec le vrai raccourci.
  - `main` : option globale `--compte <nom>` ; avec elle, compte inconnu → « Compte « X » inconnu. Comptes : A, B. » (ou « Aucun compte. »), code 1 ; sans elle, `menu::choose` sur la console. Le registre est lu **avant** le démarrage de l'émulateur.
  - README : Riot Mobile sans Google (`riotdroid install`, où télécharger n'est pas imposé), comptes (menu, `--compte`, `comptes`, `compte ajouter/supprimer`, raccourcis), migration depuis l'image Play Store, limites (un compte à la fois, 63 comptes, données d'un compte supprimé perdues).

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn account_title_reaches_window() { /* enter factice → Account Main ; window reçoit cfg.account_name == Some("Main") */ }
#[test] fn enter_runs_after_start_and_before_launch() { /* ordre enregistré : "start", "enter", "launch", "window" */ }
#[test] fn enter_error_stops_emulator_and_releases_camera() { /* ordre : …, "emu kill", "release" ; Err remonté */ }
#[test] fn account_name_is_never_read_from_file() { /* "account_name = \"x\"" → None */ }
```

- [ ] **Step 2: Run tests to verify they fail** — `cargo test --test main_flow_test --test config_test` → FAIL
- [ ] **Step 3: Implement le flux, `--compte`, le titre et le README**
- [ ] **Step 4: Run all checks** — `cargo test` puis `cargo clippy --all-targets -- -D warnings` puis `cargo build --release` → PASS
- [ ] **Step 5: Commit** — `git add -A && git commit -m "Comptes : choix du compte au lancement et README"`

---

## À vérifier au premier essai sous Windows (pas automatisable ici)
- `adb root` fonctionne sur l'image `google_apis`, et `pm get-max-users` donne 64 après `setprop fw.max_users 64`.
- Le premier passage sur un nouveau compte n'affiche pas d'assistant de configuration ; Riot Mobile s'ouvre déjà installé.
- Un .xapk d'APKPure et un .apkm d'APKMirror de Riot Mobile s'installent ; Riot Mobile se connecte sans compte Google.
- Deux comptes gardent chacun leur connexion Riot après plusieurs bascules ; le scan du QR code par la caméra marche sur chaque compte.
- Les raccourcis « RiotDroid - <nom> » ouvrent le bon compte, y compris avec un nom accentué.
- Vérifier que la bonne session (compte) s'ouvre au lancement d'un compte : monkey lancé sans --user peut ouvrir l'utilisateur 0.
