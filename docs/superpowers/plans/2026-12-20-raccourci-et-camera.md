# RiotDroid : raccourci du bureau et caméra = écran — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ajouter à RiotDroid un raccourci « RiotDroid » sur le bureau Windows (avec icône) et faire de l'écran principal du PC la caméra de Riot Mobile, via OBS Virtual Camera piloté par RiotDroid.

**Architecture:** Le raccourci est créé par PowerShell (`WScript.Shell`) à travers le `CommandRunner` existant. L'icône est embarquée dans l'exe par `embed-resource` (cible Windows seulement). La caméra : RiotDroid active le serveur WebSocket d'OBS (fichier de config JSON), lance OBS si besoin, et prépare par WebSocket (crate `obws`) une scène « capture d'écran » et la caméra virtuelle. L'émulateur démarre ensuite avec `-camera-back`/`-camera-front` sur la webcam « OBS Virtual Camera » trouvée par `emulator -webcam-list`. Tout ce qui touche OBS passe par un trait synchrone `ObsApi`, pour que l'orchestration se teste sans OBS.

**Tech Stack:** existant (Rust ≥ 1.88, `CommandRunner`, tokio) + `obws` 0.15, `serde_json`, `rand` (mot de passe), `embed-resource` 3 (build), Python/Pillow une seule fois pour dessiner l'icône.

**Spec:** `docs/superpowers/specs/2026-12-20-raccourci-et-camera-design.md` (complète `docs/superpowers/specs/2026-12-20-riotdroid-design.md`)

## Global Constraints

- Toutes les règles de la v1 restent : arguments un par un (`Command::arg`), textes utilisateur en français, commits « Zone : description » en français, aucun lien de session Claude, aucun jeton dans le dépôt.
- Raccourci : `RiotDroid.lnk` dans le dossier Bureau réel (`[Environment]::GetFolderPath('Desktop')`), cible = `std::env::current_exe()`, dossier de travail = dossier de l'exe, icône = `<exe>,0`.
- Icône : originale (aucun logo Riot, Android ni OBS), fichier `assets/riotdroid.ico` (16, 32, 48, 256 px).
- Config (`#[serde(default)]`) : `camera: bool` = `true`, `obs_path: PathBuf` = `C:\Program Files\obs-studio\bin\64bit\obs64.exe`, `obs_port: u16` = `4455`. Champ d'exécution non lu du fichier : `#[serde(skip)] camera_webcam: Option<String>` = `None`.
- Mot de passe WebSocket : 24 caractères alphanumériques aléatoires, gardé dans `%LOCALAPPDATA%\RiotDroid\obs-password` (même dossier parent que `sdk`), réutilisé s'il existe.
- Config WebSocket d'OBS : `%APPDATA%\obs-studio\plugin_config\obs-websocket\config.json` ; clés écrites : `server_enabled: true`, `server_port: <obs_port>`, `auth_required: true`, `server_password: <mot de passe>` ; toutes les autres clés gardées telles quelles. Le fichier n'est modifié que si OBS ne tourne pas (OBS le réécrit en quittant).
- OBS lancé avec `--minimize-to-tray --disable-shutdown-check`, dossier de travail = dossier de `obs64.exe` (OBS l'exige).
- Scène : `RiotDroid Caméra` ; source : `Écran (RiotDroid)`, type d'entrée `monitor_capture`, réglages par défaut (écran principal).
- Webcam : la première ligne de `emulator -webcam-list` dont le périphérique contient `OBS Virtual Camera` (insensible à la casse) ; arguments émulateur `-camera-back <webcamN> -camera-front <webcamN>`.
- La caméra ne bloque jamais RiotDroid : toute erreur caméra = avertissement en français + lancement sans caméra.

## Review Focus

1. **OBS déjà ouvert par l'utilisateur** (souvent, s'il streame) : RiotDroid ne touche pas au fichier de config, tente la WebSocket avec son mot de passe, et sinon prévient « Ferme OBS puis relance RiotDroid pour activer la caméra. » ; à la fin, OBS reste ouvert et retrouve sa scène d'avant. Tests dans Task 4 et Task 5.
2. **OBS installé ailleurs ou absent** : avertissement qui cite `obs_path` de config.toml ; RiotDroid continue. Tests dans Task 3 et Task 6.
3. **Émulateur déjà démarré sans caméra** (réutilisé) : avertissement « La caméra sera active au prochain démarrage de l'émulateur (`riotdroid stop` puis relance). » Test dans Task 6.
4. **Bureau redirigé vers OneDrive ou chemin avec espaces/accents** : le raccourci va au Bureau réel ; les chemins passent en arguments PowerShell, jamais collés dans le script. Test dans Task 1.
5. **Fichier config.json d'OBS absent, vide ou invalide** : absent/vide → créé ; JSON invalide → laissé intact, avertissement, pas de caméra. Tests dans Task 4.

---

### Task 1: Raccourci du bureau et icône de l'exe

**Files:**
- Create: `assets/riotdroid.ico`, `tools/make_icon.py`, `src/shortcut.rs`
- Modify: `build.rs`, `Cargo.toml`, `src/lib.rs`, `src/main.rs` (sous-commande `shortcut`), `src/setup.rs` (raccourci en fin d'installation)
- Test: `tests/shortcut_test.rs`

**Interfaces:**
- Consumes: `CommandRunner`, `Output`, `FakeRunner`, `setup::run_setup_with`.
- Produces:
  - `pub const SHORTCUT_NAME: &str = "RiotDroid.lnk";`
  - `pub const SHORTCUT_SCRIPT: &str` : script PowerShell qui lit `$args[0]` (exe) et crée `RiotDroid.lnk` dans `[Environment]::GetFolderPath('Desktop')` avec `TargetPath = $args[0]`, `WorkingDirectory = Split-Path $args[0]`, `IconLocation = "$($args[0]),0"`, `Description = "RiotDroid — Riot Mobile sur le PC"`, puis écrit le chemin du `.lnk` sur stdout.
  - `pub fn create_shortcut(r: &dyn CommandRunner, exe: &Path) -> anyhow::Result<PathBuf>` : lance `powershell -NoProfile -ExecutionPolicy Bypass -Command <SHORTCUT_SCRIPT> <exe>` (exe = un argument séparé) ; renvoie le chemin lu sur stdout (trim) ; code ≠ 0 → erreur « Impossible de créer le raccourci sur le bureau : <stderr> ».
  - `main` : `riotdroid shortcut` → `create_shortcut(&SystemRunner, &current_exe()?)` puis « Raccourci créé : <chemin> », code 1 en cas d'erreur.
  - `run_setup` : après la création de l'appareil virtuel, crée le raccourci ; un échec n'arrête pas `setup` (avertissement « Raccourci non créé : … »). Le raccourci passe par un nouveau paramètre de `run_setup_with` : `shortcut: &dyn Fn(&dyn CommandRunner) -> anyhow::Result<PathBuf>`.
  - `build.rs` : si `CARGO_CFG_TARGET_OS == "windows"`, `embed_resource::compile("assets/riotdroid.rc", embed_resource::NONE)` avec `assets/riotdroid.rc` = `1 ICON "riotdroid.ico"` ; rien sur les autres cibles.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn exe_path_is_a_separate_argument() {
    // FakeRunner, exe "C:\\Users\\Jean Élise\\OneDrive\\Bureau dev\\riotdroid.exe"
    // → le dernier argument de l'appel powershell est exactement ce chemin ; aucun argument ne contient le chemin ET le script
}
#[test] fn script_uses_real_desktop_folder() { assert!(SHORTCUT_SCRIPT.contains("GetFolderPath('Desktop')")); assert!(SHORTCUT_SCRIPT.contains("$args[0]")); }
#[test] fn returns_lnk_path_from_stdout() { /* stdout "C:\\Users\\x\\Desktop\\RiotDroid.lnk\r\n" → Ok(ce chemin) */ }
#[test] fn powershell_failure_is_french_error() { /* status 1, stderr "Accès refusé" → Err contenant "raccourci" et "Accès refusé" */ }
#[test] fn setup_creates_shortcut_and_survives_its_failure() { /* run_setup_with sur une install complète : shortcut appelé une fois ; shortcut Err → setup Ok */ }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test shortcut_test`
Expected: FAIL (module absent)

- [ ] **Step 3: Draw the icon, then implement `src/shortcut.rs`, `build.rs`, the `shortcut` subcommand and the setup hook**

`tools/make_icon.py` (Pillow) dessine une icône originale (ex. un téléphone arrondi blanc sur un carré dégradé bleu nuit → turquoise, avec un éclair stylisé), et l'enregistre en `assets/riotdroid.ico` aux tailles 16/32/48/256. Lancer le script une fois et committer l'`.ico`.

- [ ] **Step 4: Run tests and build**

Run: `cargo test` puis `cargo clippy --all-targets -- -D warnings` puis `cargo build --release`
Expected: PASS, aucun avertissement

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "Raccourci : raccourci RiotDroid sur le bureau et icône de l'exe"
```

---

### Task 2: Options caméra de la config et avertissements du diagnostic

**Files:**
- Modify: `src/config.rs`, `src/doctor.rs`, `src/main.rs` (affichage des avertissements)
- Test: `tests/config_test.rs`, `tests/doctor_test.rs`

**Interfaces:**
- Produces:
  - `Config` gagne `camera`, `obs_path`, `obs_port`, `camera_webcam` (valeurs des Global Constraints).
  - `Check` gagne la variante `Warn { what: String, fix: String }` ; `doctor` l'affiche avec `⚠` ; elle ne change ni le code de sortie (2 seulement pour `Fail`) ni l'arrêt de `setup` (seulement sur `Fail`).
  - `run_doctor` : si `cfg.camera` et `!cfg.obs_path.is_file()` → `Warn { what: "OBS Studio introuvable (caméra de Riot Mobile)", fix: "Installe OBS Studio (https://obsproject.com) ou indique son chemin dans `obs_path` de config.toml. Sans OBS, la caméra reste noire ; mets `camera = false` pour ne plus voir ce message." }` ; `camera = false` → aucune ligne.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn camera_defaults() { let c = Config::default(); assert!(c.camera); assert_eq!(c.obs_port, 4455); assert!(c.obs_path.ends_with("obs64.exe")); assert_eq!(c.camera_webcam, None); }
#[test] fn camera_webcam_is_never_read_from_file() { /* "camera_webcam = \"webcam0\"" → None */ }
#[test] fn missing_obs_is_a_warning_not_a_failure() { /* camera true, obs_path inexistant → un Warn, aucun Fail ajouté */ }
#[test] fn camera_off_means_no_obs_line() {}
#[test] fn warning_does_not_stop_setup() { /* doctor factice qui renvoie un Warn → run_setup_with continue */ }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test config_test --test doctor_test --test setup_test`
Expected: FAIL

- [ ] **Step 3: Implement the config fields, `Check::Warn` and the OBS check**

Mettre à jour chaque `match` sur `Check` existant (doctor, setup, main).

- [ ] **Step 4: Run tests**

Run: `cargo test` puis `cargo clippy --all-targets -- -D warnings`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "Caméra : options de configuration et avertissement OBS dans le diagnostic"
```

---

### Task 3: Webcam de l'émulateur

**Files:**
- Create: `src/camera.rs`
- Modify: `src/emulator.rs` (`emulator_args`), `src/lib.rs`
- Test: `tests/camera_test.rs`, `tests/emulator_test.rs`

**Interfaces:**
- Consumes: `CommandRunner`, `SdkPaths`, `setup::sdk_env`.
- Produces:
  - `pub fn parse_webcam_list(stdout: &str) -> Vec<(String, String)>` : (nom, périphérique) depuis les lignes `Camera 'webcam0' is connected to device 'OBS Virtual Camera' on channel 0 using pixel format 'BGR4'` ; lignes \r\n tolérées, autres lignes ignorées.
  - `pub fn find_obs_webcam(list: &[(String, String)]) -> Option<String>` (première correspondance, insensible à la casse).
  - `pub fn detect_obs_webcam(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<Option<String>>` : `emulator -webcam-list` avec `sdk_env`.
  - `emulator_args` : si `cfg.camera_webcam == Some(w)`, ajoute `-camera-back w -camera-front w` ; sinon rien (comportement v1).

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn parses_webcam_lines() {
    let out = "List of web cameras connected to the computer:\r\n Camera 'webcam0' is connected to device 'Integrated Camera' on channel 0 using pixel format 'YUYV'\r\n Camera 'webcam1' is connected to device 'OBS Virtual Camera' on channel 1 using pixel format 'BGR4'\r\n";
    assert_eq!(parse_webcam_list(out), vec![("webcam0".into(),"Integrated Camera".into()),("webcam1".into(),"OBS Virtual Camera".into())]);
}
#[test] fn finds_obs_case_insensitive() { /* "obs virtual camera" → Some("webcam1") ; aucune → None */ }
#[test] fn empty_list_gives_nothing() { assert!(parse_webcam_list("List of web cameras connected to the computer:\n").is_empty()); }
#[test] fn args_include_camera_only_when_set() { /* camera_webcam None → pas de "-camera-back" ; Some("webcam1") → "-camera-back","webcam1","-camera-front","webcam1" */ }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test camera_test --test emulator_test`
Expected: FAIL

- [ ] **Step 3: Implement `src/camera.rs` and the `emulator_args` change**

- [ ] **Step 4: Run tests**

Run: `cargo test`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "Caméra : webcam OBS trouvée et passée à l'émulateur"
```

---

### Task 4: Configuration WebSocket d'OBS

**Files:**
- Create: `src/obs_config.rs`
- Modify: `Cargo.toml` (`serde_json`, `rand`), `src/lib.rs`
- Test: `tests/obs_config_test.rs`

**Interfaces:**
- Consumes: `CommandRunner`, `Config`.
- Produces:
  - `pub fn websocket_config_path() -> Option<PathBuf>` : `BaseDirs::config_dir()` + `obs-studio/plugin_config/obs-websocket/config.json` (`config_dir` = `%APPDATA%` sous Windows).
  - `pub fn load_or_create_password(path: &Path) -> anyhow::Result<String>` : lit le fichier (trim) s'il existe et n'est pas vide ; sinon génère 24 caractères `[A-Za-z0-9]`, crée les dossiers et l'écrit.
  - `pub fn password_path(cfg: &Config) -> PathBuf` : `cfg.sdk_dir.parent()` + `obs-password` (repli : `cfg.sdk_dir` + `obs-password`).
  - `pub enum WsConfig { AlreadyOk, Written, Invalid(String) }`
  - `pub fn merge_websocket_config(existing: Option<&str>, port: u16, password: &str) -> Result<(String, bool), String>` : texte JSON à écrire et vrai s'il diffère ; `None` ou texte vide → objet neuf ; JSON invalide ou pas un objet → `Err(message)`. Les quatre clés des Global Constraints sont fixées, les autres gardées.
  - `pub fn ensure_websocket_config(path: &Path, port: u16, password: &str) -> WsConfig` : applique la fusion et écrit seulement si besoin (dossiers créés).
  - `pub fn obs_running(r: &dyn CommandRunner) -> bool` : `tasklist /FI "IMAGENAME eq obs64.exe" /NH` (chaque morceau un argument : `/FI`, `IMAGENAME eq obs64.exe`, `/NH`) et stdout contient `obs64.exe` (insensible à la casse) ; erreur → `false`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn fresh_config_has_the_four_keys() { /* merge(None, 4455, "pw") → JSON avec server_enabled true, server_port 4455, auth_required true, server_password "pw" ; changed == true */ }
#[test] fn other_keys_are_kept() { /* {"alerts_enabled":true,"first_load":false} → gardées */ }
#[test] fn same_config_is_not_rewritten() { /* merge du résultat précédent → changed == false */ }
#[test] fn invalid_json_is_left_alone() { /* "{oops" → Err ; ensure_websocket_config → Invalid et fichier inchangé */ }
#[test] fn empty_file_is_recreated() {}
#[test] fn password_is_generated_once_and_reused() { /* 24 alphanumériques ; deuxième appel → même valeur */ }
#[test] fn obs_running_detection() { /* stdout "obs64.exe   1234 Console ..." → true ; "INFO: Aucune tâche..." → false ; runner Err → false */ }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test obs_config_test`
Expected: FAIL

- [ ] **Step 3: Implement `src/obs_config.rs`**

- [ ] **Step 4: Run tests**

Run: `cargo test`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "Caméra : activation du serveur WebSocket d'OBS"
```

---

### Task 5: Pilotage d'OBS (scène et caméra virtuelle)

**Files:**
- Create: `src/obs.rs`
- Modify: `Cargo.toml` (`obws = "0.15"`), `src/lib.rs`
- Test: `tests/obs_test.rs`

**Interfaces:**
- Produces:
  - `pub const SCENE: &str = "RiotDroid Caméra";` `pub const SCREEN_INPUT: &str = "Écran (RiotDroid)";`
  - `pub trait ObsApi { fn scene_names(&mut self) -> anyhow::Result<Vec<String>>; fn current_scene(&mut self) -> anyhow::Result<String>; fn create_screen_scene(&mut self, scene: &str, input: &str) -> anyhow::Result<()>; fn set_scene(&mut self, scene: &str) -> anyhow::Result<()>; fn start_virtual_cam(&mut self) -> anyhow::Result<()>; fn stop_virtual_cam(&mut self) -> anyhow::Result<()>; }`
  - `pub struct CameraSession { pub previous_scene: Option<String> }`
  - `pub fn prepare(api: &mut dyn ObsApi) -> anyhow::Result<CameraSession>` : note la scène courante (si ≠ `SCENE`), crée `SCENE` (scène + entrée `monitor_capture` nommée `SCREEN_INPUT`, réglages par défaut) seulement si absente, l'affiche, démarre la caméra virtuelle (une caméra déjà démarrée n'est pas une erreur : l'implémentation réelle ignore le code « output already running »).
  - `pub fn release(api: &mut dyn ObsApi, session: &CameraSession)` : arrête la caméra virtuelle puis remet `previous_scene` ; erreurs affichées (avertissement), jamais remontées.
  - `pub struct ObwsApi` : implémentation réelle sur `obws::Client`, avec son propre runtime tokio (`block_on`), `pub fn connect(port: u16, password: &str, timeout: Duration) -> anyhow::Result<ObwsApi>` qui réessaie toutes les 500 ms jusqu'à `timeout` (OBS met quelques secondes à ouvrir sa WebSocket).
  - `pub fn launch_obs(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<Child>` : `spawn` de `obs_path` avec `--minimize-to-tray --disable-shutdown-check`. Le dossier de travail doit être celui de l'exe : ajouter à `CommandRunner` `fn spawn_in(&self, program: &Path, args: &[&OsStr], env: &[(&str, &OsStr)], cwd: &Path) -> anyhow::Result<Child>` (SystemRunner : `current_dir`, sorties nulles, `CREATE_NO_WINDOW` non mis — OBS a sa propre fenêtre ; FakeRunner : enregistre l'appel et `cwd`, renvoie Err comme `spawn`).

- [ ] **Step 1: Write the failing tests** (avec un `FakeObs` qui enregistre les appels)

```rust
#[test] fn creates_scene_when_missing_and_starts_cam() { /* scènes ["Jeu"], courante "Jeu" → appels: create_screen_scene(SCENE, SCREEN_INPUT), set_scene(SCENE), start_virtual_cam ; previous_scene == Some("Jeu") */ }
#[test] fn existing_scene_is_not_recreated() {}
#[test] fn already_on_our_scene_keeps_no_previous() { /* courante == SCENE → previous_scene None */ }
#[test] fn release_restores_previous_scene() { /* stop_virtual_cam puis set_scene("Jeu") */ }
#[test] fn release_never_fails() { /* stop_virtual_cam Err → set_scene quand même appelé, pas de panique */ }
#[test] fn prepare_error_is_returned() { /* start_virtual_cam Err → Err */ }
#[test] fn obs_is_launched_in_its_folder() { /* FakeRunner.spawn_in : cwd == obs_path.parent(), args == ["--minimize-to-tray","--disable-shutdown-check"] */ }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test obs_test`
Expected: FAIL

- [ ] **Step 3: Implement `src/obs.rs` and `CommandRunner::spawn_in`**

`ObwsApi` : lire l'API d'`obws` 0.15 dans les sources du registre cargo (`~/.cargo/registry/src/*/obws-0.15*`) ; scènes = `client.scenes()`, entrée = `client.inputs().create(...)` de type `monitor_capture` dans `SCENE`, caméra = `client.virtual_cam()`. Aucun test réseau.

- [ ] **Step 4: Run tests and build**

Run: `cargo test` puis `cargo clippy --all-targets -- -D warnings`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "Caméra : scène de capture d'écran et caméra virtuelle d'OBS"
```

---

### Task 6: Caméra dans le lancement complet, README

**Files:**
- Modify: `src/camera.rs`, `src/flow.rs`, `src/main.rs`, `README.md`
- Test: `tests/main_flow_test.rs`, `tests/camera_test.rs`

**Interfaces:**
- Consumes: Tasks 2–5.
- Produces:
  - `pub struct ActiveCamera { pub webcam: String, release: Option<Box<dyn FnOnce()>> }`, `ActiveCamera::new(webcam: String, release: Box<dyn FnOnce()>) -> Self` ; `Drop` appelle `release` une seule fois.
  - `pub fn prepare_camera(r: &dyn CommandRunner, cfg: &Config) -> Option<ActiveCamera>` (réel) : `camera = false` → `None` silencieux. Sinon, dans l'ordre : `obs_path` absent → avertissement (texte `fix` de Task 2) ; mot de passe ; si OBS ne tourne pas : `ensure_websocket_config` (`Invalid` → avertissement « Configuration WebSocket d'OBS illisible (<chemin>) : caméra désactivée. ») puis `launch_obs` ; `ObwsApi::connect(cfg.obs_port, pw, 20 s)` (échec et OBS déjà ouvert au départ → « Ferme OBS puis relance RiotDroid pour activer la caméra. » ; sinon « OBS ne répond pas : caméra désactivée. ») ; `obs::prepare` ; `detect_obs_webcam` (`None` → « Webcam « OBS Virtual Camera » introuvable : lance une fois la caméra virtuelle depuis OBS puis relance RiotDroid. »). Tout échec : avertissement, ressources déjà prises relâchées, `None`. Succès : « Caméra : l'écran du PC est la caméra de Riot Mobile. » et un `ActiveCamera` dont `release` fait `obs::release` puis, si RiotDroid a lancé OBS, tue ce processus.
  - `pub type CameraFn<'a> = dyn Fn(&dyn CommandRunner, &Config) -> Option<ActiveCamera> + 'a;`
  - `run_all_with` gagne le paramètre `camera: &CameraFn<'_>` (après `start`) ; `run_all` passe `camera::prepare_camera`. Ordre : setup si besoin → caméra → `start` avec une copie de `cfg` où `camera_webcam = Some(webcam)` → launch → fenêtre. La caméra est relâchée après l'arrêt de l'émulateur (déclarer son garde avant celui de l'émulateur). Si la caméra est active et que `start` a réutilisé un émulateur (`Ok(None)`) : avertissement « La caméra sera active au prochain démarrage de l'émulateur (`riotdroid stop` puis relance). »
  - README : section « Caméra = écran du PC » (installer OBS, rien à régler, `camera = false`, `obs_path`, OBS déjà ouvert → le fermer d'abord, la première fois Windows peut demander d'autoriser OBS) et section « Raccourci du bureau » (`riotdroid shortcut`, créé aussi par `setup`).

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn webcam_reaches_emulator_start() { /* camera factice → Some(ActiveCamera "webcam1") ; start factice reçoit cfg.camera_webcam == Some("webcam1") */ }
#[test] fn no_camera_starts_like_v1() { /* camera → None ; start reçoit camera_webcam None ; tout le reste inchangé */ }
#[test] fn camera_released_after_emulator_stop() { /* ordre enregistré : ..., "emu kill", "release" */ }
#[test] fn camera_released_on_window_error() {}
#[test] fn reused_emulator_with_camera_is_reported() { /* start → Ok(None) avec caméra active → pas d'erreur ; message vérifié via une fonction pure `reuse_warning(camera_active: bool, started: bool) -> Option<&'static str>` */ }
#[test] fn active_camera_releases_once() { /* drop → release appelé exactement une fois */ }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test main_flow_test --test camera_test`
Expected: FAIL

- [ ] **Step 3: Implement `ActiveCamera`, `prepare_camera`, the flow change and the README sections**

- [ ] **Step 4: Run all checks**

Run: `cargo test` puis `cargo clippy --all-targets -- -D warnings` puis `cargo build --release`
Expected: PASS, aucun avertissement

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "Caméra : écran du PC partagé avec Riot Mobile au lancement"
```

---

## À vérifier au premier essai sous Windows (pas automatisable ici)
- Le raccourci apparaît sur le bureau avec l'icône et lance RiotDroid.
- `emulator -webcam-list` liste bien « OBS Virtual Camera » et le scan du QR code fonctionne (image pas en miroir, QR assez grand dans l'image ; sinon prochaine itération : capture de la seule fenêtre du client Riot).
- OBS se ferme sans fenêtre « arrêt inattendu » au prochain lancement.
