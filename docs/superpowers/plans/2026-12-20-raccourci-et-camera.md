# RiotDroid : raccourci du bureau et caméra = écran — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ajouter à RiotDroid un raccourci « RiotDroid » sur le bureau Windows (avec icône) et faire de l'écran principal du PC la caméra de Riot Mobile, via OBS Virtual Camera piloté par RiotDroid.

**Architecture:** Le raccourci est créé par PowerShell (`WScript.Shell`) à travers le `CommandRunner` existant. L'icône est embarquée dans l'exe par `embed-resource` (cible Windows seulement). La caméra : RiotDroid écrit sa propre collection de scènes et son propre profil OBS, puis lance **sa propre instance** d'OBS (`--multi`) sur cette collection avec la caméra virtuelle démarrée. Ça marche que l'OBS de l'utilisateur soit ouvert ou non, sans WebSocket et sans toucher à ses scènes. À la fin, il ferme proprement cette instance et remet dans la config d'OBS la collection et le profil que l'utilisateur avait. L'émulateur démarre avec `-camera-back`/`-camera-front` sur la webcam « OBS Virtual Camera » trouvée par `emulator -webcam-list`.

**Tech Stack:** existant (Rust ≥ 1.88, `CommandRunner`) + `serde_json`, `embed-resource` 3 (build), Python/Pillow une seule fois pour dessiner l'icône.

**Spec:** `docs/superpowers/specs/2026-12-20-raccourci-et-camera-design.md` (complète `docs/superpowers/specs/2026-12-20-riotdroid-design.md`)

## Global Constraints

- Toutes les règles de la v1 restent : arguments un par un (`Command::arg`), textes utilisateur en français, commits « Zone : description » en français, aucun lien de session Claude, aucun jeton dans le dépôt.
- Raccourci : `RiotDroid.lnk` dans le dossier Bureau réel (`[Environment]::GetFolderPath('Desktop')`), cible = `std::env::current_exe()`, dossier de travail = dossier de l'exe, icône = `<exe>,0`.
- Icône : originale (aucun logo Riot, Android ni OBS), fichier `assets/riotdroid.ico` (16, 32, 48, 256 px).
- Config (`#[serde(default)]`) : `camera: bool` = `true`, `obs_path: PathBuf` = `C:\Program Files\obs-studio\bin\64bit\obs64.exe`. Champ d'exécution non lu du fichier : `#[serde(skip)] camera_webcam: Option<String>` = `None`.
- Dossier de config d'OBS : `BaseDirs::config_dir()` + `obs-studio` (`%APPDATA%\obs-studio` sous Windows).
- Fichiers RiotDroid dans ce dossier, réécrits à chaque lancement : collection `basic/scenes/RiotDroid.json` (nom « RiotDroid »), profil `basic/profiles/RiotDroid/basic.ini` (nom « RiotDroid »). Aucun autre fichier d'OBS n'est écrit, sauf la remise en place de l'étape de fin.
- Scène : `RiotDroid Caméra` ; source : `Écran (RiotDroid)`, type `monitor_capture`, réglages `{}` (écran principal), mise à l'échelle dans le canevas. Profil : canevas `1920×1080`, sortie `1280×720`, `30` i/s.
- Instance OBS lancée avec, chaque morceau un argument : `--multi --collection RiotDroid --profile RiotDroid --scene "RiotDroid Caméra" --startvirtualcam --minimize-to-tray --disable-missing-files-check --disable-updater`, dossier de travail = dossier de `obs64.exe` (OBS l'exige).
- Fermeture : `taskkill /PID <pid>` (sans `/F`, fermeture propre), attente 15 s, puis seulement `taskkill /F /PID <pid>`.
- Choix de l'utilisateur à remettre : clés `[Basic]` `SceneCollection`, `SceneCollectionFile`, `Profile`, `ProfileDir` de `user.ini` (OBS ≥ 31) et de `global.ini` (OBS plus ancien), dans les fichiers qui existent. Notées avant le lancement, remises après la fermeture de l'instance RiotDroid.
- Webcam : la première ligne de `emulator -webcam-list` dont le périphérique contient `OBS Virtual Camera` (insensible à la casse) ; arguments émulateur `-camera-back <webcamN> -camera-front <webcamN>`.
- La caméra ne bloque jamais RiotDroid : toute erreur caméra = avertissement en français + lancement sans caméra.

## Review Focus

1. **OBS de l'utilisateur déjà ouvert** (il streame, par exemple) : RiotDroid lance quand même sa propre instance, ne touche ni à ses scènes ni à son profil, et après la fermeture son OBS se rouvrira sur sa collection et son profil habituels. Tests dans Task 4 (remise des clés) et Task 5 (arguments `--multi`, collection et profil RiotDroid).
2. **OBS installé ailleurs ou absent** : avertissement qui cite `obs_path` de config.toml ; RiotDroid continue. Tests dans Task 2 et Task 6.
3. **Émulateur déjà démarré sans caméra** (réutilisé) : avertissement « La caméra sera active au prochain démarrage de l'émulateur (`riotdroid stop` puis relance). » Test dans Task 6.
4. **Bureau redirigé vers OneDrive ou chemin avec espaces/accents** : le raccourci va au Bureau réel ; les chemins passent en arguments PowerShell, jamais collés dans le script. Test dans Task 1.
5. **`user.ini`/`global.ini` absents, sans section `[Basic]`, ou en CRLF** : rien n'est inventé ni cassé ; seules les clés notées sont remises, les autres lignes gardées à l'identique. Tests dans Task 4.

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
  - `Config` gagne `camera`, `obs_path`, `camera_webcam` (valeurs des Global Constraints).
  - `Check` gagne la variante `Warn { what: String, fix: String }` ; `doctor` l'affiche avec `⚠` ; elle ne change ni le code de sortie (2 seulement pour `Fail`) ni l'arrêt de `setup` (seulement sur `Fail`).
  - `run_doctor` : si `cfg.camera` et `!cfg.obs_path.is_file()` → `Warn { what: "OBS Studio introuvable (caméra de Riot Mobile)", fix: "Installe OBS Studio (https://obsproject.com) ou indique son chemin dans `obs_path` de config.toml. Sans OBS, la caméra reste noire ; mets `camera = false` pour ne plus voir ce message." }` ; `camera = false` → aucune ligne.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn camera_defaults() { let c = Config::default(); assert!(c.camera); assert!(c.obs_path.ends_with("obs64.exe")); assert_eq!(c.camera_webcam, None); }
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

### Task 4: Fichiers OBS de RiotDroid et choix de l'utilisateur

**Files:**
- Create: `src/obs_files.rs`
- Modify: `Cargo.toml` (`serde_json`), `src/lib.rs`
- Test: `tests/obs_files_test.rs`

**Interfaces:**
- Produces:
  - `pub const COLLECTION: &str = "RiotDroid";` `pub const PROFILE: &str = "RiotDroid";` `pub const SCENE: &str = "RiotDroid Caméra";` `pub const SCREEN_INPUT: &str = "Écran (RiotDroid)";`
  - `pub fn obs_config_dir() -> Option<PathBuf>` (Global Constraints).
  - `pub fn collection_json() -> String` : collection OBS valide (format lu par `OBSBasic::LoadData`, voir `OBSBasic_SceneCollections.cpp` fourni par le contrôleur) : `name` = `COLLECTION`, `current_scene` = `current_program_scene` = `SCENE`, `scene_order` = `[{"name": SCENE}]`, `sources` = l'entrée `monitor_capture` nommée `SCREEN_INPUT` (réglages `{}`) et la scène `SCENE` (id `scene`) dont `settings.items` contient un élément visible pour `SCREEN_INPUT` avec `bounds_type` 2 (mise à l'échelle) et `bounds` 1920×1080, `groups` = `[]`, `transitions` = `[]`, pas de clé `virtual-camera` (absente, OBS prend la vue programme) — le contrôleur fournit le fichier source d'OBS pour vérifier les noms de clés ; en cas d'écart, suivre le source et le dire dans le rapport.
  - `pub fn profile_ini() -> String` : `[General]` `Name=RiotDroid` ; `[Video]` `BaseCX=1920` `BaseCY=1080` `OutputCX=1280` `OutputCY=720` `FPSType=0` `FPSCommon=30` ; fins de ligne `\r\n`.
  - `pub fn write_riotdroid_files(obs_dir: &Path) -> anyhow::Result<()>` : crée les dossiers et écrit les deux fichiers.
  - `pub struct UserChoice { pub file: PathBuf, pub values: Vec<(String, Option<String>)> }` (clé, valeur ; `None` = clé absente).
  - `pub fn read_basic_keys(ini: &str, keys: &[&str]) -> Vec<(String, Option<String>)>` et `pub fn restore_basic_keys(ini: &str, values: &[(String, Option<String>)]) -> String` : n'agit que dans la section `[Basic]` ; une valeur `Some` remplace ou ajoute la clé, `None` supprime la clé ajoutée entre-temps ; toutes les autres lignes, l'ordre et le style de fin de ligne (CRLF ou LF) sont gardés ; pas de section `[Basic]` et rien à remettre → texte identique.
  - `pub const BASIC_KEYS: [&str; 4] = ["SceneCollection", "SceneCollectionFile", "Profile", "ProfileDir"];`
  - `pub fn snapshot_user_choice(obs_dir: &Path) -> Vec<UserChoice>` (pour `user.ini` et `global.ini` qui existent) et `pub fn restore_user_choice(choices: &[UserChoice])` (avertissement en cas d'erreur d'écriture, jamais d'erreur remontée).

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn collection_is_valid_json_with_our_scene() { /* serde_json parse ; name == "RiotDroid" ; current_program_scene == SCENE ; une source id "monitor_capture" nommée SCREEN_INPUT ; une source id "scene" nommée SCENE dont items[0].name == SCREEN_INPUT */ }
#[test] fn profile_has_video_settings() { /* contient "OutputCX=1280\r\n", "OutputCY=720", "FPSCommon=30", "Name=RiotDroid" */ }
#[test] fn files_land_in_basic_folders() { /* dossier temp avec accent → basic/scenes/RiotDroid.json et basic/profiles/RiotDroid/basic.ini existent */ }
#[test] fn restore_puts_back_user_collection() {
    let before = "[General]\r\nX=1\r\n[Basic]\r\nProfile=Stream\r\nSceneCollection=Mes scènes\r\n";
    let saved = read_basic_keys(before, &BASIC_KEYS);
    let after_obs = "[General]\r\nX=1\r\n[Basic]\r\nProfile=RiotDroid\r\nSceneCollection=RiotDroid\r\nProfileDir=RiotDroid\r\n";
    assert_eq!(restore_basic_keys(after_obs, &saved), before);
}
#[test] fn lf_files_stay_lf() {}
#[test] fn no_basic_section_is_untouched() {}
#[test] fn snapshot_skips_missing_files() { /* seul global.ini existe → un seul UserChoice */ }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test obs_files_test`
Expected: FAIL

- [ ] **Step 3: Implement `src/obs_files.rs`**

- [ ] **Step 4: Run tests**

Run: `cargo test` puis `cargo clippy --all-targets -- -D warnings`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "Caméra : collection et profil OBS de RiotDroid, choix de l'utilisateur préservé"
```

---

### Task 5: Instance OBS de RiotDroid

**Files:**
- Create: `src/obs.rs`
- Modify: `src/runner.rs` (`spawn_in`), `src/lib.rs`
- Test: `tests/obs_test.rs`

**Interfaces:**
- Consumes: `CommandRunner`, `Config`, Task 4.
- Produces:
  - `CommandRunner` gagne `fn spawn_in(&self, program: &Path, args: &[&OsStr], env: &[(&str, &OsStr)], cwd: &Path) -> anyhow::Result<Child>` : `SystemRunner` → `current_dir(cwd)`, sorties nulles, **sans** `CREATE_NO_WINDOW` (OBS a sa fenêtre) ; `FakeRunner` → enregistre l'appel et `cwd` (accesseur `spawn_in_cwds()`), renvoie Err comme `spawn`.
  - `pub fn obs_args() -> Vec<OsString>` : exactement la liste des Global Constraints, dans cet ordre.
  - `pub struct ObsInstance { child: Child, choices: Vec<UserChoice> }`
  - `pub fn launch(r: &dyn CommandRunner, cfg: &Config, obs_dir: &Path, monitor_id: Option<&str>) -> anyhow::Result<ObsInstance>` : `snapshot_user_choice` → `write_riotdroid_files(obs_dir, monitor_id)` → `spawn_in(obs_path, obs_args(), [], obs_path.parent())`. `monitor_id` vient de `primary_monitor_id`, appelé par l'appelant (Task 6), pas par `launch`.
  - `pub fn close_args(pid: u32, force: bool) -> Vec<OsString>` : `["/PID", "<pid>"]`, ou `["/F", "/PID", "<pid>"]` si `force`.
  - `pub fn close(r: &dyn CommandRunner, mut inst: ObsInstance, wait: Duration)` : `taskkill` doux, attente de la fin du processus jusqu'à `wait` (`try_wait` toutes les 200 ms), sinon `taskkill` forcé puis `kill`/`wait` ; puis `restore_user_choice`. Jamais d'erreur remontée. L'appelant passe 15 s.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn args_isolate_riotdroid_instance() { /* obs_args() == ["--multi","--collection","RiotDroid","--profile","RiotDroid","--scene","RiotDroid Caméra","--startvirtualcam","--minimize-to-tray","--disable-missing-files-check","--disable-updater"] */ }
#[test] fn obs_is_launched_in_its_folder_after_writing_files() { /* FakeRunner ; obs_dir temp → fichiers RiotDroid écrits avant l'appel spawn_in ; cwd == obs_path.parent() */ }
#[test] fn close_args_soft_then_force() { /* close_args(42,false) == ["/PID","42"] ; close_args(42,true) == ["/F","/PID","42"] */ }
#[cfg(unix)] #[test] fn close_restores_user_choice_and_reaps_child() {
    // vraie instance factice : Child = `sleep 30` ; FakeRunner répond à taskkill sans effet ;
    // wait 300 ms → taskkill forcé appelé, enfant terminé, user.ini temp remis à son contenu d'avant
}
#[cfg(unix)] #[test] fn soft_close_that_works_skips_force() { /* Child = `sleep 0.1` → pas d'appel "/F" */ }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test obs_test`
Expected: FAIL

- [ ] **Step 3: Implement `src/obs.rs` and `spawn_in`**

- [ ] **Step 4: Run tests**

Run: `cargo test` puis `cargo clippy --all-targets -- -D warnings`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "Caméra : instance OBS séparée avec caméra virtuelle et fermeture propre"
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
  - `pub fn prepare_camera(r: &dyn CommandRunner, cfg: &Config) -> Option<ActiveCamera>` (réel) : `camera = false` → `None` silencieux. Sinon, dans l'ordre : `obs_path` absent → avertissement (texte `fix` de Task 2) ; `obs_config_dir()` absent → avertissement ; `obs::launch` (échec → « OBS n'a pas pu être lancé : <erreur>. Caméra désactivée. ») ; `detect_obs_webcam` (`None` → « Webcam « OBS Virtual Camera » introuvable : ouvre OBS une fois et clique sur « Démarrer la caméra virtuelle », puis relance RiotDroid. », et `obs::close` de l'instance). Succès : « Caméra : l'écran du PC est la caméra de Riot Mobile. » et un `ActiveCamera` dont `release` appelle `obs::close(r, inst, 15 s)`. Aucun échec n'arrête RiotDroid.
  - `pub type CameraFn<'a> = dyn Fn(&dyn CommandRunner, &Config) -> Option<ActiveCamera> + 'a;`
  - `run_all_with` gagne le paramètre `camera: &CameraFn<'_>` (après `start`) ; `run_all` passe `camera::prepare_camera`. Ordre : setup si besoin → caméra → `start` avec une copie de `cfg` où `camera_webcam = Some(webcam)` → launch → fenêtre. La caméra est relâchée après l'arrêt de l'émulateur (déclarer son garde avant celui de l'émulateur). Si la caméra est active et que `start` a réutilisé un émulateur (`Ok(None)`) : avertissement « La caméra sera active au prochain démarrage de l'émulateur (`riotdroid stop` puis relance). »
  - README : section « Caméra = écran du PC » (installer OBS, rien à régler, `camera = false`, `obs_path` ; ton OBS peut rester ouvert : RiotDroid lance une instance à part avec sa collection « RiotDroid » ; seule limite : si ton OBS a déjà démarré sa propre caméra virtuelle, Riot Mobile verra son image — arrête-la pendant le scan) et section « Raccourci du bureau » (`riotdroid shortcut`, créé aussi par `setup`).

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
- L'instance RiotDroid d'OBS se ferme seule à la fermeture de RiotDroid, avec ou sans ton OBS ouvert, et ton OBS se rouvre ensuite sur ta collection et ton profil, sans fenêtre « arrêt inattendu ».
