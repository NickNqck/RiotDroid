# RiotDroid Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Un exécutable Rust Windows `riotdroid.exe` qui installe et pilote un Android x86_64 virtualisé (émulateur Android officiel) et affiche Riot Mobile dans sa propre fenêtre, utilisable à la souris et au clavier.

**Architecture:** RiotDroid n'émule rien lui-même : il orchestre les outils du SDK Android (`sdkmanager`, `avdmanager`, `emulator`, `adb`) par des processus, lance l'émulateur sans fenêtre avec son API gRPC (`-grpc 8554`), reçoit le flux d'images de l'écran et renvoie touchers et touches par cette même API. Tout appel de processus passe par un trait `CommandRunner` pour que la logique (analyse des sorties, décisions) soit testée sans Windows ni SDK.

**Tech Stack:** Rust stable (édition 2021), `clap` 4, `anyhow`, `thiserror`, `serde` + `toml`, `directories`, `reqwest` 0.12 (blocking, rustls), `sha2`, `zip` 2, `tokio`, `tonic` 0.12 + `prost` 0.13 + `tonic-build` 0.12 + `protoc-bin-vendored`, `winit` 0.30, `softbuffer` 0.4.

**Spec:** `docs/superpowers/specs/2026-12-20-riotdroid-design.md`

## Global Constraints

- Plateforme : Windows 11 x86_64 uniquement (`#![cfg(windows)]` pour le code de fenêtre et de processus réels ; la logique pure compile et se teste partout).
- Nom du crate et du binaire : `riotdroid`. Dépôt GitHub privé `NickNqck/RiotDroid`.
- Package de l'appli : `com.riotgames.mobile.leagueconnect`.
- Dossier SDK : `%LOCALAPPDATA%\RiotDroid\sdk` (via `directories::ProjectDirs::from("fr", "nicknqck", "RiotDroid")`, `data_local_dir()` + `sdk`). Config : `config_dir()\config.toml`.
- Image système : `system-images;android-34;google_apis_playstore;x86_64`. Paquets : `platform-tools`, `emulator`, cette image.
- Appareil virtuel : nom `riotdroid`, profil `pixel_7`, `hw.ramSize=4096`, `disk.dataPartition.size=8G`, `hw.keyboard=yes`, `hw.gpu.enabled=yes`, `hw.gpu.mode=host`.
- Ports : console `5554` (série adb `emulator-5554`), gRPC `8554`.
- Démarrage d'Android : attente maximale 180 s (`sys.boot_completed` == `1`).
- Java ≥ 17 requis par `sdkmanager` (Java 21 présent sur le PC).
- Licences Google : **jamais acceptées automatiquement** ; `sdkmanager --licenses` est lancé avec stdin/stdout hérités pour que l'utilisateur réponde lui-même.
- Aucun contournement de détection d'émulateur ni de Play Integrity.
- Textes affichés à l'utilisateur en français. Commits en français, titre « Zone : description ». Jamais de lien de session Claude dans un commit. Aucun jeton personnel dans le dépôt ni le build.
- Arguments de processus toujours passés un par un (`Command::arg`), jamais une ligne de commande construite en chaîne.

## Review Focus

1. **Chemin avec espaces ou accents** (`%LOCALAPPDATA%` d'un autre compte, dossier SDK déplacé) : tout doit marcher ; test dans Task 1 (`runner_passes_path_with_spaces_as_single_arg`).
2. **Émulateur déjà lancé ou port 5554/8554 occupé** : RiotDroid réutilise l'émulateur `riotdroid` déjà démarré, et refuse avec un message clair si le port est pris par autre chose ; test dans Task 5.
3. **Virtualisation désactivée** (SVM coupé dans le BIOS, WHPX non activé) : message français avec la marche à suivre, code de sortie 2, aucun plantage ; tests dans Task 2.
4. **Téléchargement interrompu ou corrompu** : fichier partiel `.part` supprimé, empreinte SHA-256 vérifiée avant extraction, relance propre ; tests dans Task 3.
5. **Fenêtre redimensionnée, mise à l'échelle Windows 125/150 %** : un clic doit toucher le bon point Android, les clics dans les bandes noires sont ignorés ; tests dans Task 8.

---

### Task 1: Squelette, configuration et exécution de processus

**Files:**
- Create: `Cargo.toml`, `.gitignore`, `src/main.rs`, `src/lib.rs`, `src/config.rs`, `src/runner.rs`
- Test: `tests/config_test.rs`, `tests/runner_test.rs`

**Interfaces:**
- Produces:
  - `pub struct Config { pub sdk_dir: PathBuf, pub avd_name: String, pub package: String, pub console_port: u16, pub grpc_port: u16, pub boot_timeout_secs: u64 }` avec `impl Default` (valeurs des Global Constraints) et `Config::load_or_default(path: &Path) -> anyhow::Result<Config>` (fichier absent → défaut ; champs absents → défaut via `#[serde(default)]`).
  - `pub fn default_config_path() -> PathBuf`.
  - `pub struct Output { pub status: i32, pub stdout: String, pub stderr: String }`
  - `pub trait CommandRunner { fn run(&self, program: &Path, args: &[&OsStr], env: &[(&str, &OsStr)]) -> anyhow::Result<Output>; fn run_interactive(&self, program: &Path, args: &[&OsStr], env: &[(&str, &OsStr)]) -> anyhow::Result<i32>; fn spawn(&self, program: &Path, args: &[&OsStr], env: &[(&str, &OsStr)]) -> anyhow::Result<std::process::Child>; }`
  - `pub struct SystemRunner;` (impl réelle, `std::process::Command`, `CREATE_NO_WINDOW` sur Windows pour `run` et `spawn`).
  - `pub struct FakeRunner` (dans `src/runner.rs`, `pub` pour les tests) : réponses programmées par `fn expect(&self, program_suffix: &str, args_contains: &[&str], out: Output)`, et `fn calls(&self) -> Vec<(PathBuf, Vec<OsString>)>`.
  - `src/lib.rs` déclare tous les modules des tâches suivantes au fur et à mesure.

- [ ] **Step 1: Write the failing tests**

```rust
// tests/config_test.rs
#[test] fn default_values_match_spec() {
    let c = riotdroid::config::Config::default();
    assert_eq!(c.avd_name, "riotdroid");
    assert_eq!(c.package, "com.riotgames.mobile.leagueconnect");
    assert_eq!((c.console_port, c.grpc_port, c.boot_timeout_secs), (5554, 8554, 180));
    assert!(c.sdk_dir.ends_with("sdk"));
}
#[test] fn missing_file_gives_default() { /* chemin inexistant → Config::default() */ }
#[test] fn partial_file_keeps_other_defaults() { /* "grpc_port = 9000" → grpc 9000, console 5554 */ }

// tests/runner_test.rs
#[test] fn runner_passes_path_with_spaces_as_single_arg() {
    // FakeRunner : appel avec arg "C:\\Users\\Jean Élise\\sdk" → calls()[0].1[0] == cet OsString exact
}
#[cfg(windows)] #[test] fn system_runner_captures_stdout() {
    // SystemRunner.run("cmd", ["/C", "echo bonjour"]) → stdout.trim() == "bonjour", status 0
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test config_test --test runner_test`
Expected: FAIL (crate/modules absents)

- [ ] **Step 3: Implement `Config`, `CommandRunner`, `SystemRunner`, `FakeRunner`**

`main.rs` ne contient pour l'instant qu'un `clap` vide avec les sous-commandes `doctor`, `setup`, `start`, `stop`, `run` (défaut) qui affichent « pas encore implémenté ». `.gitignore` : `target/`, `config.toml`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git init && git add -A
git commit -m "Base : squelette du projet, configuration et exécution de processus"
gh repo create NickNqck/RiotDroid --private --source . --push
```

---

### Task 2: Diagnostic (`riotdroid doctor`)

**Files:**
- Create: `src/doctor.rs`
- Modify: `src/main.rs` (brancher `doctor`)
- Test: `tests/doctor_test.rs`

**Interfaces:**
- Consumes: `CommandRunner`, `Config`.
- Produces:
  - `pub enum Check { Ok(String), Fail { what: String, fix: String } }`
  - `pub fn parse_virtualization_firmware(stdout: &str) -> Option<bool>` (sortie de `powershell -NoProfile -Command "(Get-CimInstance Win32_Processor).VirtualizationFirmwareEnabled"` : `True`/`False`).
  - `pub fn parse_hypervisor_present(stdout: &str) -> Option<bool>` (sortie de `(Get-CimInstance Win32_ComputerSystem).HypervisorPresent`). Quand un hyperviseur tourne déjà, `VirtualizationFirmwareEnabled` vaut `False` même si SVM est actif : `HypervisorPresent == True` compte alors comme OK.
  - `pub fn parse_java_major(version_output: &str) -> Option<u32>` (lit `java -version` sur stderr : `openjdk version "21.0.5"` → 21, `java version "1.8.0_421"` → 8).
  - `pub fn run_doctor(r: &dyn CommandRunner, cfg: &Config) -> Vec<Check>` : SVM, hyperviseur Windows, Java ≥ 17, espace libre ≥ 15 Go sur le disque de `sdk_dir` (via `powershell (Get-PSDrive <lettre>).Free`).
  - `main` : affiche chaque ligne (`✔` / `✘` + `fix`), code de sortie `2` si un `Fail`.
- Textes `fix` exacts :
  - SVM : « Active « SVM Mode » dans le BIOS de ta carte MSI (touche Suppr au démarrage → OC → Advanced CPU Configuration → SVM Mode : Enabled), puis redémarre. »
  - Hyperviseur : « Lance en administrateur : `dism /online /enable-feature /featurename:HypervisorPlatform /all` puis redémarre. »
  - Java : « Installe Java 17 ou plus récent et ajoute-le au PATH (ou définis JAVA_HOME). »
  - Disque : « Libère au moins 15 Go sur le disque qui contient le SDK, ou change `sdk_dir` dans config.toml. »

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn java_versions() {
    assert_eq!(parse_java_major("openjdk version \"21.0.5\" 2024-10-15"), Some(21));
    assert_eq!(parse_java_major("java version \"1.8.0_421\""), Some(8));
    assert_eq!(parse_java_major("'java' n'est pas reconnu"), None);
}
#[test] fn virtualization_parsing() {
    assert_eq!(parse_virtualization_firmware("True\r\n"), Some(true));
    assert_eq!(parse_virtualization_firmware("False\r\n"), Some(false));
    assert_eq!(parse_virtualization_firmware(""), None);
}
#[test] fn svm_off_gives_bios_fix() {
    // FakeRunner : firmware False, HypervisorPresent False → un Fail dont fix contient "SVM Mode"
}
#[test] fn hypervisor_running_counts_as_virtualization_ok() {
    // firmware False, HypervisorPresent True → pas de Fail sur la virtualisation
}
#[test] fn java_8_only_fails() { /* java -version 1.8 → Fail Java */ }
#[test] fn java_missing_does_not_panic() { /* runner renvoie Err → Fail Java, pas de panique */ }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test doctor_test`
Expected: FAIL

- [ ] **Step 3: Implement `src/doctor.rs` and wire `doctor` in `main.rs`**

Java : chercher d'abord `%JAVA_HOME%\bin\java.exe`, sinon `java` du PATH. Une erreur de lancement d'un programme devient un `Fail`, jamais une panique.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --test doctor_test`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "Diagnostic : vérification de la virtualisation, de Java et du disque" && git push
```

---

### Task 3: Téléchargement et extraction des outils du SDK

**Files:**
- Create: `src/download.rs`, `src/sdk.rs`
- Test: `tests/download_test.rs`

**Interfaces:**
- Produces:
  - `pub const CMDLINE_TOOLS_URL: &str` et `pub const CMDLINE_TOOLS_SHA256: &str` : **URL et empreinte de l'archive Windows « Command line tools only » à relever sur https://developer.android.com/studio#command-line-tools-only au moment de l'implémentation** (ne pas inventer de numéro de build).
  - `pub fn download_verified(url: &str, dest: &Path, sha256_hex: &str, progress: &mut dyn FnMut(u64, Option<u64>)) -> anyhow::Result<()>` : écrit dans `dest` + `.part`, vérifie l'empreinte, renomme ; empreinte fausse → supprime `.part`, erreur « Téléchargement corrompu, relance `riotdroid setup` ». Un `.part` existant au départ est supprimé.
  - `pub fn verify_sha256(path: &Path, expected_hex: &str) -> anyhow::Result<bool>` (comparaison insensible à la casse).
  - `pub fn extract_cmdline_tools(zip_path: &Path, sdk_dir: &Path) -> anyhow::Result<()>` : l'archive contient un dossier racine `cmdline-tools/` ; son contenu doit finir dans `sdk_dir/cmdline-tools/latest/` (exigence de `sdkmanager`). Extraction dans un dossier temporaire puis renommage, pour ne jamais laisser un `latest/` à moitié écrit.
  - `pub struct SdkPaths { pub sdkmanager: PathBuf, pub avdmanager: PathBuf, pub emulator: PathBuf, pub adb: PathBuf }` avec `SdkPaths::new(sdk_dir: &Path)` : `cmdline-tools/latest/bin/sdkmanager.bat`, `.../avdmanager.bat`, `emulator/emulator.exe`, `platform-tools/adb.exe`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn sha256_ok_and_case_insensitive() { /* fichier "abc" ; empreinte connue de "abc" en majuscules → true */ }
#[test] fn bad_hash_removes_part_and_errors() {
    // serveur local (std::net::TcpListener sur 127.0.0.1:0, réponse HTTP 200 "abc")
    // download_verified(... mauvaise empreinte) → Err ; ni dest ni dest.part n'existent
}
#[test] fn stale_part_file_is_replaced() { /* dest.part préexistant "zzz" → après succès dest == "abc", pas de .part */ }
#[test] fn extract_moves_root_into_latest() {
    // zip construit en test : cmdline-tools/bin/sdkmanager.bat
    // → sdk/cmdline-tools/latest/bin/sdkmanager.bat existe
}
#[test] fn sdk_paths_layout() { /* SdkPaths::new("C:/x").adb.ends_with("platform-tools/adb.exe") */ }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test download_test`
Expected: FAIL

- [ ] **Step 3: Implement `src/download.rs` and `src/sdk.rs`**

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --test download_test`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "SDK : téléchargement vérifié et extraction des outils en ligne de commande" && git push
```

---

### Task 4: Paquets du SDK, licences et appareil virtuel (`riotdroid setup`)

**Files:**
- Create: `src/avd.rs`, `src/setup.rs`
- Modify: `src/main.rs` (brancher `setup`)
- Test: `tests/setup_test.rs`

**Interfaces:**
- Consumes: `CommandRunner`, `Config`, `SdkPaths`, `download_verified`, `extract_cmdline_tools`, `run_doctor`.
- Produces:
  - `pub const SYSTEM_IMAGE: &str = "system-images;android-34;google_apis_playstore;x86_64";`
  - `pub fn sdk_env(cfg: &Config) -> Vec<(&'static str, OsString)>` : `ANDROID_SDK_ROOT`, `ANDROID_HOME` = `sdk_dir` ; `ANDROID_AVD_HOME` = `sdk_dir/avd` (l'appareil reste dans le dossier RiotDroid).
  - `pub fn parse_installed_packages(sdkmanager_list: &str) -> Vec<String>` (section « Installed packages: » de `sdkmanager --list_installed`, première colonne).
  - `pub fn patch_config_ini(original: &str, overrides: &[(&str, &str)]) -> String` : remplace la valeur des clés existantes, ajoute les absentes à la fin, garde l'ordre et les autres lignes, sortie en `\n`.
  - `pub const AVD_OVERRIDES: [(&str, &str); 5]` : les cinq clés `hw.*` / `disk.*` des Global Constraints.
  - `pub fn run_setup(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<()>` dans l'ordre : doctor (arrêt si `Fail`) → outils absents ? Task 3 → `run_interactive(sdkmanager, ["--licenses"])` (l'utilisateur répond ; code ≠ 0 → erreur « Licences non acceptées, installation arrêtée ») → `sdkmanager platform-tools emulator <SYSTEM_IMAGE>` pour les seuls paquets manquants → si `sdk_dir/avd/riotdroid.avd` absent : `avdmanager create avd -n riotdroid -k <SYSTEM_IMAGE> -d pixel_7` avec stdin `no` (question « custom hardware profile ») → `patch_config_ini` sur `riotdroid.avd/config.ini`. Relancer `setup` sur une installation complète ne retélécharge et ne recrée rien.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn patch_replaces_and_appends() {
    let out = patch_config_ini("hw.ramSize=2048\r\nabi.type=x86_64\r\n", &[("hw.ramSize","4096"),("hw.keyboard","yes")]);
    assert_eq!(out, "hw.ramSize=4096\nabi.type=x86_64\nhw.keyboard=yes\n");
}
#[test] fn installed_packages_parsing() { /* extrait réel de --list_installed → ["emulator","platform-tools"] */ }
#[test] fn setup_never_auto_accepts_licenses() {
    // FakeRunner : aucun appel run() ne contient "--licenses" ; il passe par run_interactive
}
#[test] fn refused_licenses_stop_setup() { /* run_interactive renvoie 1 → Err, aucun appel "create avd" */ }
#[test] fn second_setup_is_noop() {
    // paquets tous installés + dossier riotdroid.avd présent → aucun appel sdkmanager d'installation ni avdmanager
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test setup_test`
Expected: FAIL

- [ ] **Step 3: Implement `src/avd.rs`, `src/setup.rs`, wire `setup`**

Pour le stdin `no` d'avdmanager, ajouter au trait `CommandRunner` une méthode `run_with_stdin(&self, program, args, env, stdin: &str) -> anyhow::Result<Output>` (et l'implémenter dans `SystemRunner` et `FakeRunner`).

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "Installation : paquets du SDK, licences et appareil virtuel riotdroid" && git push
```

---

### Task 5: Cycle de vie de l'émulateur (`start` / `stop`)

**Files:**
- Create: `src/emulator.rs`
- Modify: `src/main.rs` (brancher `start`, `stop`)
- Test: `tests/emulator_test.rs`

**Interfaces:**
- Consumes: `CommandRunner`, `Config`, `SdkPaths`, `sdk_env`.
- Produces:
  - `pub fn serial(cfg: &Config) -> String` → `"emulator-5554"`.
  - `pub fn emulator_args(cfg: &Config) -> Vec<OsString>` : `-avd riotdroid -port 5554 -grpc 8554 -no-window -no-boot-anim -gpu host -no-audio`.
  - `pub fn parse_adb_devices(stdout: &str) -> Vec<(String, String)>` (série, état) depuis `adb devices`.
  - `pub enum PortState { Free, OurEmulator, Other }` et `pub fn port_state(cfg: &Config, devices: &[(String,String)], tcp_in_use: bool) -> PortState` : port occupé + `emulator-5554` listé et `adb -s emulator-5554 emu avd name` renvoie `riotdroid` → `OurEmulator` ; occupé sinon → `Other`.
  - `pub fn start(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<Option<Child>>` : `OurEmulator` → `Ok(None)` (réutilise) ; `Other` → erreur « Le port 5554 ou 8554 est déjà utilisé par un autre programme (un autre émulateur ?). Ferme-le ou change les ports dans config.toml. » ; `Free` → `spawn` puis `wait_boot`.
  - `pub fn wait_boot(r: &dyn CommandRunner, cfg: &Config, child: Option<&mut Child>, sleep: &dyn Fn(Duration), now: &dyn Fn() -> Instant) -> anyhow::Result<()>` : `adb -s <série> wait-for-device` puis boucle `adb -s <série> shell getprop sys.boot_completed` toutes les 2 s jusqu'à `1` ; au-delà de `boot_timeout_secs` → erreur « Android n'a pas fini de démarrer en 180 s. Lance `riotdroid doctor`. ». Si le processus émulateur s'est terminé entre-temps, erreur immédiate avec la fin de son stderr.
  - `pub fn stop(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<()>` : `adb -s <série> emu kill` ; émulateur absent → `Ok(())`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn args_match_spec() { /* contient "-grpc","8554","-no-window","-port","5554","-avd","riotdroid" */ }
#[test] fn adb_devices_parsing() { /* "List of devices attached\nemulator-5554\tdevice\n" → [("emulator-5554","device")] */ }
#[test] fn running_riotdroid_is_reused() { /* FakeRunner + tcp_in_use → start() == Ok(None), aucun spawn */ }
#[test] fn foreign_port_user_gets_clear_error() { /* tcp_in_use, pas de emulator-5554 → Err contenant "déjà utilisé" */ }
#[test] fn boot_wait_times_out() { /* getprop renvoie toujours "" ; sleep factice qui avance une horloge → Err "180 s" */ }
#[test] fn boot_wait_succeeds() { /* "", "", "1" → Ok */ }
#[test] fn stop_without_emulator_is_ok() {}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test emulator_test`
Expected: FAIL

- [ ] **Step 3: Implement `src/emulator.rs`, wire `start`/`stop`**

`tcp_in_use` : `std::net::TcpListener::bind(("127.0.0.1", port))` échoue sur 5554 ou 8554. `child` sert à détecter un émulateur qui s'est arrêté (`try_wait`) ; `None` quand l'émulateur est réutilisé.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --test emulator_test`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "Émulateur : démarrage sans fenêtre, attente du démarrage d'Android et arrêt" && git push
```

---

### Task 6: Lancement de Riot Mobile

**Files:**
- Create: `src/app.rs`
- Test: `tests/app_test.rs`

**Interfaces:**
- Consumes: `CommandRunner`, `Config`, `serial`.
- Produces:
  - `pub fn is_installed(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<bool>` : `adb -s <série> shell pm list packages <package>` contient la ligne exacte `package:<package>` (pas un simple préfixe).
  - `pub enum Launched { App, PlayStore }`
  - `pub fn launch(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<Launched>` : installé → `adb shell monkey -p <package> -c android.intent.category.LAUNCHER 1` ; sinon → `adb shell am start -a android.intent.action.VIEW -d market://details?id=<package>` et message « Riot Mobile n'est pas encore installée : connecte-toi à Google dans la fenêtre puis installe-la depuis le Play Store. Elle s'ouvrira directement les fois suivantes. »

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn exact_package_match() { /* sortie "package:com.riotgames.mobile.leagueconnect.beta" → false */ }
#[test] fn installed_launches_app() { /* appel contient "monkey" et le package → Launched::App */ }
#[test] fn missing_opens_play_store() { /* appel contient "market://details?id=com.riotgames.mobile.leagueconnect" → Launched::PlayStore */ }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test app_test`
Expected: FAIL

- [ ] **Step 3: Implement `src/app.rs`**

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --test app_test`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "Appli : ouverture de Riot Mobile ou de sa page Play Store" && git push
```

---

### Task 7: Client gRPC de l'émulateur

**Files:**
- Create: `proto/emulator_controller.proto` (copie du fichier `<sdk>/emulator/lib/emulator_controller.proto` installé en Task 4, avec la licence Apache 2.0 d'origine en tête), `build.rs`, `src/grpc.rs`
- Modify: `Cargo.toml` (`[build-dependencies]` `tonic-build`, `protoc-bin-vendored`)
- Test: `tests/grpc_test.rs`

**Interfaces:**
- Consumes: `Config::grpc_port`.
- Produces (noms des messages et RPC tels que dans le `.proto` copié ; s'ils diffèrent, adapter ces enveloppes, pas le reste du programme) :
  - `pub struct Frame { pub width: u32, pub height: u32, pub rgba: Vec<u8> }`
  - `pub struct Emu { /* client tonic */ }`
  - `impl Emu { pub async fn connect(port: u16) -> anyhow::Result<Emu>; pub async fn frames(&mut self, max_width: u32) -> anyhow::Result<impl Stream<Item = anyhow::Result<Frame>>>; pub async fn touch(&mut self, x: i32, y: i32, pressed: bool) -> anyhow::Result<()>; pub async fn text(&mut self, s: &str) -> anyhow::Result<()>; pub async fn key(&mut self, key: &str) -> anyhow::Result<()>; }`
  - `frames` : RPC `streamScreenshot` au format `RGBA8888`, largeur demandée `max_width` (la hauteur suit les proportions). `touch` : RPC `sendTouch`, un `Touch` d'identifiant 0, `pressure` 1 si appuyé, 0 sinon. `text` : `sendKey` avec `text` rempli. `key` : `sendKey` type `keypress` avec un nom de touche W3C (`"Backspace"`, `"Enter"`, `"GoBack"` pour Échap → retour Android ; vérifier le nom exact accepté par la version installée).
  - `pub fn rgba_to_softbuffer(rgba: &[u8], out: &mut [u32])` : `0x00RRGGBB` par pixel.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn rgba_conversion() {
    let mut out = [0u32; 2];
    rgba_to_softbuffer(&[0x12,0x34,0x56,0xFF, 0,0,0xFF,0x80], &mut out);
    assert_eq!(out, [0x00123456, 0x000000FF]);
}
#[test] #[ignore = "nécessite l'émulateur riotdroid démarré"]
fn live_screenshot() { /* connect(8554), premier Frame : width > 0, rgba.len() == w*h*4 */ }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test grpc_test`
Expected: FAIL

- [ ] **Step 3: Implement `build.rs` (tonic-build client seul, `PROTOC` depuis `protoc_bin_vendored::protoc_bin_path()`) and `src/grpc.rs`**

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --test grpc_test` puis, émulateur lancé par `riotdroid start` : `cargo test --test grpc_test -- --ignored`
Expected: PASS (les deux)

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "gRPC : flux de l'écran, toucher et clavier de l'émulateur" && git push
```

---

### Task 8: Géométrie de la fenêtre et traduction des entrées

**Files:**
- Create: `src/input.rs`
- Test: `tests/input_test.rs`

**Interfaces:**
- Produces:
  - `pub struct Viewport { pub x: u32, pub y: u32, pub w: u32, pub h: u32 }` et `pub fn fit(window_w: u32, window_h: u32, frame_w: u32, frame_h: u32) -> Viewport` : plus grand rectangle centré aux proportions de l'image (bandes noires).
  - `pub fn to_device(vp: &Viewport, px: f64, py: f64, device_w: u32, device_h: u32) -> Option<(i32, i32)>` : coordonnées **physiques** de la fenêtre (winit) → pixels Android ; `None` hors du viewport.
  - `pub enum Action { Touch { x: i32, y: i32, pressed: bool }, Text(String), Key(&'static str) }`
  - `pub struct InputState` avec `fn on_mouse_button(&mut self, pressed: bool) -> Option<Action>`, `fn on_cursor(&mut self, px: f64, py: f64) -> Option<Action>` (toucher maintenu → `Touch` déplacé), `fn on_wheel(&mut self, lines: f32) -> Vec<Action>` (une ligne = glissement vertical de 120 px Android au point du curseur, en 4 étapes : appui, 2 déplacements, relâche), `fn on_text(&mut self, s: &str) -> Option<Action>`, `fn on_named_key(&mut self, key: NamedKey) -> Option<Action>` (Retour arrière → `"Backspace"`, Entrée → `"Enter"`, Échap → retour Android) et `fn set_layout(&mut self, vp: Viewport, device_w: u32, device_h: u32)`.
  - Un relâchement du bouton hors viewport envoie quand même `Touch { pressed: false }` au dernier point connu (pas de doigt « collé »).

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn fit_letterboxes_wide_window() {
    assert_eq!(fit(1920, 1080, 1080, 2400), Viewport { x: 717, y: 0, w: 486, h: 1080 });
}
#[test] fn hidpi_click_maps_to_device_center() {
    // fenêtre physique 1500x2000 (150 %), image 1080x2400 → clic au centre du viewport → Some((540, 1200))
}
#[test] fn click_in_black_bar_is_ignored() { /* x < vp.x → None, aucune Action */ }
#[test] fn release_outside_still_lifts_finger() {}
#[test] fn resize_updates_mapping() { /* set_layout avec nouveau viewport → même point fenêtre donne un autre point Android */ }
#[test] fn wheel_one_line_is_120px_swipe() { /* 4 actions, y final - y initial == -120 (ou +120 selon le signe) */ }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test input_test`
Expected: FAIL

- [ ] **Step 3: Implement `src/input.rs`**

`fit` arrondit vers le bas la taille et centre avec `(window - taille) / 2` en entiers.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --test input_test`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "Entrées : viewport à bandes noires et traduction souris et clavier" && git push
```

---

### Task 9: Fenêtre RiotDroid

**Files:**
- Create: `src/window.rs`
- Test: manuel (étape 4), la logique est déjà couverte par Task 7 et Task 8

**Interfaces:**
- Consumes: `Emu`, `Frame`, `rgba_to_softbuffer`, `fit`, `InputState`, `Action`.
- Produces: `pub fn run_window(cfg: &Config) -> anyhow::Result<()>` : bloque jusqu'à la fermeture de la fenêtre.

- [ ] **Step 1: Implement `run_window`**

`winit` 0.30 (`ApplicationHandler`) sur le thread principal, titre « RiotDroid — Riot Mobile », taille initiale 540×1200 logiques, redimensionnable. Un runtime `tokio` sur un thread à part détient `Emu` : il envoie les `Frame` au thread fenêtre par `EventLoopProxy::send_event` (seule la dernière image compte : remplacer, ne pas empiler) et reçoit les `Action` par un `tokio::sync::mpsc`. Dessin `softbuffer` : fond noir, image mise à l'échelle au plus proche dans le `Viewport`. Perte de connexion gRPC → titre « RiotDroid — connexion perdue, reconnexion… » et nouvel essai toutes les 2 s.

- [ ] **Step 2: Build**

Run: `cargo build --release`
Expected: compile sans avertissement (`cargo clippy -- -D warnings` propre)

- [ ] **Step 3: Brancher temporairement `run` = `start` + `launch` + `run_window` dans `main.rs`**

- [ ] **Step 4: Vérification manuelle sur le PC**

Run: `target\release\riotdroid.exe run`
Expected : la fenêtre montre Android ; un clic ouvre une appli ; la molette fait défiler ; la saisie de texte marche ; Échap revient en arrière ; fenêtre agrandie puis réduite à 150 % de mise à l'échelle : les clics tombent au bon endroit ; clic dans une bande noire sans effet.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "Fenêtre : affichage de l'écran Android et envoi des entrées" && git push
```

---

### Task 10: Commande principale, arrêt propre et documentation

**Files:**
- Modify: `src/main.rs`
- Create: `README.md`
- Test: `tests/main_flow_test.rs`

**Interfaces:**
- Consumes: tout ce qui précède.
- Produces: `pub fn run_all(r: &dyn CommandRunner, cfg: &Config, window: &dyn Fn(&Config) -> anyhow::Result<()>) -> anyhow::Result<()>` dans `src/lib.rs` : SDK ou appareil absent → `run_setup` ; `start` ; `launch` ; `window(cfg)` ; puis `stop` **même si la fenêtre a renvoyé une erreur**, mais seulement si RiotDroid a lui-même démarré l'émulateur (`start` a renvoyé `Some(child)`).

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn window_error_still_stops_emulator() { /* window renvoie Err → un appel "emu kill" a eu lieu, Err remonté */ }
#[test] fn reused_emulator_is_left_running() { /* start → None → aucun "emu kill" */ }
#[test] fn missing_avd_triggers_setup() { /* pas de riotdroid.avd → appels de setup avant le start */ }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --test main_flow_test`
Expected: FAIL

- [ ] **Step 3: Implement `run_all`; `main` : sans argument ou `run` → `run_all(&SystemRunner, &cfg, &run_window)` ; erreurs affichées en français, code 1. Ctrl+C → `stop` (crate `ctrlc`).**

`README.md` en français : prérequis (SVM, Plateforme d'hyperviseur Windows, Java 17+), `riotdroid doctor`, `riotdroid setup`, premier lancement (connexion Google, installation de Riot Mobile), commandes, emplacement du SDK (~10 Go), désinstallation (supprimer `%LOCALAPPDATA%\RiotDroid`).

- [ ] **Step 4: Run all tests and the full flow**

Run: `cargo test` puis `cargo clippy -- -D warnings` puis, sur le PC, `target\release\riotdroid.exe` (double-clic)
Expected: tests PASS, clippy propre ; Riot Mobile s'ouvre dans la fenêtre ; à la fermeture, `adb devices` ne liste plus `emulator-5554`.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "Lancement : commande principale, arrêt propre et README" && git push
```
