# Webcam RiotDroid Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Riot Mobile voit, comme caméra, la zone de l'écran autour de la souris, délimitée par un cadre visible, sans OBS.

**Architecture:** Une DLL C++ (webcam Media Foundation, chargée par le service caméra de Windows) lit des images dans un fichier partagé en mémoire. Un assistant C++ lancé par RiotDroid crée la webcam, capture la zone et affiche le cadre. Le Rust installe, lance et arrête ces deux pièces, intégrées à `riotdroid.exe`.

**Tech Stack:** Rust ≥ 1.88 (aucune nouvelle dépendance), C++17, mingw-w64 (`x86_64-w64-mingw32-g++`, liaison statique), Media Foundation, GDI.

**Spec:** `docs/superpowers/specs/2026-12-22-webcam-riotdroid-design.md`

**Point de départ de la DLL :** branche `spike/webcam-virtuelle`, dossier `spikes/vcam` (`git show spike/webcam-virtuelle:spikes/vcam/vcam_source.cpp`). Résultats du test : `docs/superpowers/plans/2026-12-22-test-webcam-virtuelle.md` sur la même branche.

## Global Constraints

- Code Rust testable sous Linux ; `cargo test`, `cargo clippy --all-targets -- -D warnings` et `cargo fmt --check` propres à chaque commit.
- C++ compilé avec `-Wall -Wextra`, sans avertissement ; aucune DLL mingw requise à l'exécution.
- `cargo install --path .` suffit à l'utilisateur : binaires C++ dans le dépôt, intégrés par `include_bytes!`.
- Nom de la webcam : `RiotDroid Camera`. CLSID : `{B4E0C6D2-7A15-4C39-8E5B-61F2A9D3C784}` (différent de celui du test).
- Zone : `camera_zone`, 400 par défaut, 200 à 1000, pixels réels. Cadre : 3 pixels, vert `#00C853`, hors de la zone.
- Image : NV12, 1280 × 720 (zone en 720 × 720) et 640 × 480 (zone en 480 × 480), 30 images/s au plus, reste en noir.
- Installation dans `%ProgramFiles%\RiotDroid\` ; fichier d'échange `%ProgramData%\RiotDroid\camera\image.bin`.
- L'écran n'est capturé et le cadre affiché que si une application utilise la webcam.
- Un échec de la caméra n'empêche jamais RiotDroid de s'ouvrir : avertissement `⚠` et suite sans caméra.
- Textes et commentaires en français, tutoiement. Chemins et noms passés à PowerShell par variable d'environnement, jamais collés dans un script.
- Aucun lien de session Claude dans les commits.

## Review Focus

1. Souris au bord d'un écran, ou écran secondaire à gauche (coordonnées négatives) : zone entière, sur le bon écran. → Tâche 2, `zone_*`
2. Plusieurs webcams et nom suffixé « (Caméra virtuelle Windows) » mal encodé : la bonne est choisie. → Tâche 1, `finds_riotdroid_among_others`
3. Assistant qui se ferme ou ne répond pas au lancement : avertissement en 10 s au plus, RiotDroid s'ouvre. → Tâche 5, `wait_ready_*`
4. Mise à jour alors que l'ancienne DLL est chargée par Windows : elle est remplacée quand même. → Tâche 4, `install_replaces_existing_files`
5. Fichier d'échange absent, tronqué ou incohérent : image noire, jamais de plantage du service caméra. → Tâche 2, `lecture_*`

---

### Task 1: Retrait d'OBS et lecture du vrai format de webcam

**Files:**
- Delete: `src/obs.rs`, `src/obs_files.rs`, `tests/obs_test.rs`, `tests/obs_files_test.rs`
- Modify: `src/camera.rs`, `src/config.rs`, `src/doctor.rs`, `src/lib.rs`, `src/runner.rs`, `src/flow.rs`, `src/main.rs` (commentaires), `tests/camera_test.rs`, `tests/config_test.rs`, `tests/doctor_test.rs`, et les tests qui implémentent `spawn_in`

**Interfaces:**
- Produces: `camera::parse_webcam_list(&str) -> Vec<(String, String)>` (label `webcamN`, nom) ; `camera::find_riotdroid_webcam(&[(String, String)]) -> Option<String>` ; `camera::detect_webcam(&dyn CommandRunner, &Config) -> anyhow::Result<Option<String>>` ; `Config.camera_zone: u32`. `ActiveCamera`, `register_active_camera` et `release_active_camera` ne changent pas.

- [ ] **Step 1: Écrire les tests (remplacent ceux d'OBS)**

```rust
const WINDOWS_LIST: &str = "List of web cameras connected to the computer:\n\
 Camera 'DroidCam Source 3' can be specified by label as 'webcam0' or by id as '\\\\?\\root#media' and will use pixel format 'BGR3'\r\n\
 Camera 'RiotDroid Camera (Cam\u{251c}\u{ae}ra virtuelle Windows)' can be specified by label as 'webcam1' or by id as '\\\\?\\swd#vcam' and will use pixel format 'NV12'\r\n";

#[test]
fn finds_riotdroid_among_others() {
    let list = parse_webcam_list(WINDOWS_LIST);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0], ("webcam0".into(), "DroidCam Source 3".into()));
    assert_eq!(find_riotdroid_webcam(&list), Some("webcam1".into()));
}

#[test]
fn reads_old_format_too() {
    let list = parse_webcam_list(" Camera 'webcam2' is connected to device 'RiotDroid Camera' on channel 0 using pixel format 'NV12'\n");
    assert_eq!(find_riotdroid_webcam(&list), Some("webcam2".into()));
}

#[test]
fn test_camera_and_obs_are_not_ours() {
    let list = vec![
        ("webcam0".to_string(), "RiotDroid Test Camera".to_string()),
        ("webcam1".to_string(), "OBS Virtual Camera".to_string()),
    ];
    assert_eq!(find_riotdroid_webcam(&list), None);
}

// tests/config_test.rs
#[test]
fn old_obs_path_is_ignored_and_zone_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "obs_path = 'D:\\obs64.exe'\n").unwrap();
    let c = Config::load_or_default(&path).unwrap();
    assert!(c.camera);
    assert_eq!(c.camera_zone, 400);
}
```

- [ ] **Step 2: Vérifier l'échec** — `cargo test --test camera_test --test config_test` ; attendu : erreurs de compilation (`find_riotdroid_webcam`, `camera_zone`).
- [ ] **Step 3: Implémenter.** Correspondance : nom commençant par `RiotDroid Camera`. Retirer `obs_path`, `FIX_OBS`, le contrôle OBS de `doctor` et ses trois tests, et `spawn_in` de `CommandRunner`, `SystemRunner`, `FakeRunner`. En attendant la tâche 5, `prepare_camera` affiche `⚠ Caméra pas encore disponible.` et renvoie `None` si `cfg.camera`.
- [ ] **Step 4: Vérifier** — `cargo test` vert ; `grep -rniw obs src tests` ne renvoie que le test de l'ancien `obs_path`.
- [ ] **Step 5: Commit** — `Caméra : retrait d'OBS, lecture du vrai format de -webcam-list`

---

### Task 2: Zone, image et échange (C++ portable, testé sous Linux)

**Files:**
- Create: `native/camera/zone.h`, `native/camera/image.h`, `native/camera/partage.h`, `native/camera/tests/tests.cpp`, `native/camera/tests/run.sh`

**Interfaces (en-têtes sans `windows.h`) :**

```cpp
// zone.h
struct Rect { int x, y, l, h; };
constexpr int kBord = 3;
Rect zone_pour(int souris_x, int souris_y, Rect ecran, int cote);  // zone + cadre entiers dans l'écran
Rect cadre_de(Rect zone);                                          // zone agrandie de kBord

// image.h — NV12 plage limitée BT.601 (noir : Y=16, UV=128)
void bgra_vers_nv12(const uint8_t* bgra, int pas, int cote_src, uint8_t* dst, int cote_dst);  // bilinéaire
void composer(const uint8_t* carre, int cote, uint8_t* dst, int pas, int l, int h);  // centré, reste noir ; carre null = tout noir

// partage.h
constexpr uint32_t kMagie = 0x31434452;  // "RDC1"
constexpr uint32_t kVersion = 1;
constexpr int kCoteMax = 720;
constexpr size_t kTailleImage = kCoteMax * kCoteMax * 3 / 2;
struct Entete {
    uint32_t magie, version;
    std::atomic<uint32_t> sequence;      // impaire pendant une écriture
    std::atomic<uint32_t> cote;          // côté de l'image présente
    std::atomic<uint64_t> image_ms;      // date de l'image (assistant)
    std::atomic<uint64_t> demande_ms;    // dernière demande d'image (DLL)
    std::atomic<uint32_t> cote_demande;  // 720 ou 480 (DLL)
    uint32_t reserve[7];
};  // 64 octets, puis kTailleImage octets
constexpr size_t kTailleFichier = sizeof(Entete) + kTailleImage;
void initialiser(void* base);
void ecrire_image(void* base, const uint8_t* nv12, int cote, uint64_t maintenant_ms);
bool lire_image(const void* base, size_t taille, int cote_voulu, uint64_t maintenant_ms, uint8_t* dst);
void demander(void* base, int cote, uint64_t maintenant_ms);
bool demande_active(const void* base, uint64_t maintenant_ms);  // demande de moins de 1000 ms
```

- [ ] **Step 1: Écrire `tests.cpp`** (macro `VERIFIE(cond)` : affiche fichier et ligne, code de sortie 1)

```cpp
void zone_au_centre()   { Rect z = zone_pour(960, 540, {0,0,1920,1080}, 400);     VERIFIE(z.x==760 && z.y==340 && z.l==400 && z.h==400); }
void zone_coin()        { Rect z = zone_pour(0, 0, {0,0,1920,1080}, 400);         VERIFIE(z.x==3 && z.y==3 && z.l==400); }
void zone_bord_droit()  { Rect z = zone_pour(1919, 1079, {0,0,1920,1080}, 400);   VERIFIE(z.x+z.l==1917 && z.y+z.h==1077); }
void zone_ecran_gauche(){ Rect z = zone_pour(-2559, 10, {-2560,0,2560,1440}, 400);VERIFIE(z.x==-2557 && z.y==3); }
void zone_trop_grande() { Rect z = zone_pour(400, 300, {0,0,800,600}, 1000);      VERIFIE(z.l==594 && z.h==594 && z.x==103 && z.y==3); }

void image_blanche()    { /* 4x4 blanc -> 8x8 */ VERIFIE(tous(y,235) && tous(uv,128)); }
void image_motif()      { /* moitié gauche noire, droite blanche, 400 -> 720 */ VERIFIE(y(0,0)==16 && y(719,0)==235 && y(300,360)==16 && y(420,360)==235); }
void composer_centre()  { /* carré blanc 720 dans 1280x720, pas 1344 */ VERIFIE(Y(279,0)==16 && Y(280,0)==235 && Y(999,719)==235 && Y(1000,0)==16); }
void composer_vide()    { /* carre null, 640x480 */ VERIFIE(tous(Y,16) && tous(UV,128)); }

void lecture_normale()   { /* écrite à 1000, lue à 1500, côté 720 */ VERIFIE(lire_image(...)==true && memcmp(dst, src, kTailleImage)==0); }
void lecture_perimee()   { /* écrite à 1000, lue à 3001 */ VERIFIE(!lire_image(...)); }
void lecture_autre_cote(){ /* image en 720, demandée en 480 */ VERIFIE(!lire_image(...)); }
void lecture_corrompue() { /* magie, version, taille trop courte, cote=100000, sequence impaire */ VERIFIE(!lire_image(...)) /* pour chacun */; }
void demande_delai()     { /* demander à 1000 */ VERIFIE(demande_active(b,1999) && !demande_active(b,2001)); }
```

- [ ] **Step 2: Écrire `run.sh`** : `g++ -std=c++17 -Wall -Wextra -Werror -fsanitize=address,undefined tests.cpp -o "$(mktemp)"` puis exécution ; code non nul à l'échec. Vérifier l'échec de compilation.
- [ ] **Step 3: Implémenter les trois en-têtes** (fonctions `inline`). `lire_image` copie `cote` et `sequence` dans des variables locales, vérifie taille, magie, version et `cote == cote_voulu <= kCoteMax`, copie l'image, puis relit `sequence` ; trois essais au plus. Le fichier est modifiable par l'utilisateur et lu par un service : ne jamais relire une valeur déjà vérifiée. `zone_pour` réduit `cote` à `min(l, h) - 2 * kBord` si l'écran est plus petit.
- [ ] **Step 4: Vérifier** — `native/camera/tests/run.sh` : tous les tests passent, aucun rapport des analyseurs.
- [ ] **Step 5: Commit** — `Caméra : zone autour de la souris, image NV12 et échange en mémoire`

---

### Task 3: DLL de la webcam et assistant Windows

**Files:**
- Create: `native/camera/webcam.cpp`, `native/camera/webcam.def`, `native/camera/mf_manquant.h`, `native/camera/assistant.cpp`, `native/camera/build.sh`, `native/camera/bin/RiotDroidCam.dll`, `native/camera/bin/riotdroid-camera.exe`, `native/camera/bin/SOURCES.sha256`, `tests/native_test.rs`, `.gitattributes` (`native/camera/bin/* binary`)

**Interfaces:**
- Consumes: les en-têtes de la tâche 2.
- Produces: `riotdroid-camera.exe --zone <200..1000>` : écrit `PRET` ou `ERREUR <texte>` (UTF-8, une ligne) sur sa sortie standard, tourne tant que son entrée standard est ouverte, sort avec 0 ; `riotdroid-camera.exe --preparer-dossier` (administrateur) : crée le dossier d'échange et ses droits, sort avec 0 ou 1.

- [ ] **Step 1: Écrire le test des binaires** (`tests/native_test.rs`)

```rust
#[test]
fn binaries_match_sources() {
    // SOURCES.sha256 : « <sha256>  <fichier> » pour chaque .h/.cpp/.def de native/camera,
    // calculé sans les \r (Git peut les ajouter sous Windows).
    assert_eq!(expected_hashes(), actual_hashes(), "relance native/camera/build.sh");
}

#[test]
fn binaries_are_windows_x64() {
    for f in ["RiotDroidCam.dll", "riotdroid-camera.exe"] {
        let b = std::fs::read(bin(f)).unwrap();
        let pe = u32::from_le_bytes(b[0x3c..0x40].try_into().unwrap()) as usize;
        assert_eq!((&b[..2], &b[pe..pe + 4]), (&b"MZ"[..], &b"PE\0\0"[..]));
        assert_eq!(&b[pe + 4..pe + 6], &[0x64, 0x86]);
    }
}
```

- [ ] **Step 2: Vérifier l'échec** — `cargo test --test native_test` : fichiers absents.
- [ ] **Step 3: Écrire `webcam.cpp`** à partir de la source du test, avec ces différences :
  - Deux types : NV12 1280 × 720 (par défaut) et 640 × 480.
  - `RequestSample` met le jeton en file ; un fil par flux livre une image toutes les 33 ms au plus. `Stop`, `SetStreamState(0)` et `Shutdown` vident la file ; `Shutdown` termine le fil sans tenir le verrou.
  - À chaque livraison : ouvre `image.bin` si besoin (partage lecture, écriture, suppression ; mappe `kTailleFichier` après contrôle de la taille), `demander(cote)`, `lire_image`, puis `composer` dans un tampon `MFCreate2DMediaBuffer`. Lecture refusée → noir, et réouverture du fichier à la livraison suivante.
  - Le flux garde une référence sur la source, libérée dans `Shutdown` (le test gardait un pointeur nu).
  - Pas de journal sur disque.
- [ ] **Step 4: Écrire `assistant.cpp`.**
  - `SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)` avant tout.
  - Crée `image.bin` avec `FILE_FLAG_DELETE_ON_CLOSE`, `FILE_ATTRIBUTE_TEMPORARY` et des droits limités au propriétaire, à `BA`, `SY` et `LS` ; remet l'image à zéro avant de fermer.
  - Crée la webcam avec `MFCreateVirtualCamera` (chargé par `GetProcAddress`, type 0, durée 0, accès 0) et `Start`, puis `PRET`. Fonction absente → `ERREUR Windows 11 est nécessaire pour la caméra.` ; autre échec → `ERREUR Webcam impossible à créer (0x…).`
  - Toutes les 33 ms, si `demande_active` : `GetCursorPos`, `MonitorFromPoint`, `zone_pour`, déplacement du cadre, `BitBlt(SRCCOPY)` de la zone, `bgra_vers_nv12` vers `cote_demande`, `ecrire_image`. Sinon : cadre caché, aucune capture.
  - Cadre : fenêtre `WS_POPUP` avec `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`, découpée en anneau par `SetWindowRgn`, et `WDA_EXCLUDEFROMCAPTURE` (sinon l'ancienne position du cadre peut apparaître dans l'image quand la souris bouge vite).
  - Un fil lit l'entrée standard ; fin de fichier → arrêt : cadre détruit, webcam retirée (`Remove`, `Shutdown`), fichier vidé.
  - `--preparer-dossier` : dossier avec le SDDL `D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1301bf;;;LS)(A;;0x1201bf;;;BU)(A;OICIIO;FA;;;CO)`.
- [ ] **Step 5: Écrire `build.sh`** : mêmes options que `spikes/vcam/build.sh` avec `-Wall -Wextra -Werror -s`, écrit `bin/` et `SOURCES.sha256`.
- [ ] **Step 6: Vérifier** — `native/camera/build.sh` sans avertissement ; `x86_64-w64-mingw32-objdump -p` : 4 exports `Dll*`, et aucune dépendance à `libstdc++`, `libgcc` ou `libwinpthread` ; `cargo test --test native_test` vert.
- [ ] **Step 7: Commit** — `Caméra : webcam RiotDroid et assistant de capture avec cadre`

---

### Task 4: Installation de la webcam

**Files:**
- Create: `src/camera_install.rs`, `tests/camera_install_test.rs`
- Modify: `src/lib.rs`, `src/main.rs`, `src/doctor.rs`, `src/setup.rs`, `tests/doctor_test.rs`, `tests/setup_test.rs`

**Interfaces:**
- Consumes: binaires de la tâche 3 (`include_bytes!("../native/camera/bin/…")`).
- Produces:

```rust
pub const DLL_NAME: &str = "RiotDroidCam.dll";
pub const HELPER_NAME: &str = "riotdroid-camera.exe";
pub enum InstallState { Missing, Outdated, Ready }
pub fn install_dir() -> Option<PathBuf>;                       // %ProgramFiles%\RiotDroid
pub fn state(dir: &Path) -> InstallState;                      // compare aux octets intégrés
pub fn install_files(r: &dyn CommandRunner, dir: &Path) -> anyhow::Result<()>;    // partie administrateur
pub fn uninstall_files(r: &dyn CommandRunner, dir: &Path) -> anyhow::Result<()>;  // partie administrateur
pub fn elevate(r: &dyn CommandRunner, exe: &Path, action: &str) -> anyhow::Result<()>;
```

- [ ] **Step 1: Écrire les tests**

```rust
#[test] fn state_missing_outdated_ready()          // dossier vide ; un fichier différent ; les deux identiques
#[test] fn install_writes_then_prepares_then_registers()
    // appels : riotdroid-camera.exe ["--preparer-dossier"], puis regsvr32 ["/s", <dir>/RiotDroidCam.dll] ; état Ready
#[test] fn install_replaces_existing_files()
    // anciens fichiers présents : renommés en « <nom>.old » (un .old existant est d'abord supprimé si possible,
    // sinon « <nom>.2.old », etc.), nouveaux octets en place, état Ready
#[test] fn failed_registration_removes_the_dll()   // regsvr32 → 5 : Err, état Missing
#[test] fn uninstall_unregisters_then_deletes()    // regsvr32 ["/s", "/u", dll] avant la suppression
#[test] fn uninstall_when_missing_is_ok()          // aucun appel, Ok
#[test] fn elevate_passes_path_by_env()
    // powershell reçoit RIOTDROID_EXE dans l'environnement ; aucun argument ne contient le chemin
    // « C:\Users\Zoé Test\riotdroid.exe » ; code 1 → Err("Installation refusée ou impossible.")
#[test] fn doctor_reports_missing_and_outdated_camera()  // Check::Warn, fix « riotdroid camera installer » ; rien si camera = false
#[test] fn setup_offers_camera_once()              // réponse non : aucun appel ; échec : ⚠ et setup réussit
```

- [ ] **Step 2: Vérifier l'échec** — `cargo test --test camera_install_test` : module absent.
- [ ] **Step 3: Implémenter.** Le renommage permet de remplacer une DLL chargée par Windows, qu'on ne peut pas écraser. `elevate` : `powershell -NoProfile -Command "$p = Start-Process -FilePath $env:RIOTDROID_EXE -ArgumentList 'camera','<action>','--eleve' -Verb RunAs -Wait -PassThru; exit $p.ExitCode"`, où `<action>` vaut `installer` ou `desinstaller` (constantes). `doctor` et `setup` reçoivent l'état et l'action par paramètre dans leurs variantes `_with`. Question de `setup` : `Installer la caméra RiotDroid (scan des QR codes) ? Windows demandera les droits administrateur. [o/N]`.
- [ ] **Step 4: Ajouter `riotdroid camera installer` et `riotdroid camera desinstaller`** dans `main.rs`, avec l'option cachée `--eleve` qui exécute la partie administrateur. Messages : `Caméra RiotDroid installée.` / `Caméra RiotDroid retirée.`
- [ ] **Step 5: Vérifier** — `cargo test`, clippy et fmt propres.
- [ ] **Step 6: Commit** — `Caméra : installation et retrait de la webcam RiotDroid`

---

### Task 5: Caméra au lancement de RiotDroid

**Files:**
- Modify: `src/camera.rs`, `src/runner.rs`, `src/emulator.rs`, `src/flow.rs`, `src/main.rs` (commentaires), `tests/camera_test.rs`, `tests/emulator_test.rs`, `tests/runner_test.rs`

**Interfaces:**
- Consumes: `camera_install::{state, install_dir, InstallState, HELPER_NAME}`, `camera::detect_webcam`.
- Produces: `CommandRunner::spawn_piped(&self, program: &Path, args: &[&OsStr]) -> anyhow::Result<Child>` (entrée et sortie redirigées, sans console) ; `camera::wait_ready(out: impl Read + Send + 'static, timeout: Duration) -> Result<(), String>` ; `camera::helper_args(cfg: &Config) -> Vec<OsString>` ; `camera::close_helper(child: Child, wait: Duration)`.

- [ ] **Step 1: Écrire les tests**

```rust
#[test] fn wait_ready_accepts_pret()          // "PRET\r\n" → Ok
#[test] fn wait_ready_gives_helper_error()    // "ERREUR Windows 11 est nécessaire pour la caméra.\n" → Err(ce texte sans « ERREUR »)
#[test] fn wait_ready_when_helper_dies()      // flux vide → Err("L'assistant de la caméra s'est arrêté.")
#[test] fn wait_ready_times_out()             // lecteur bloqué, 100 ms → Err("L'assistant de la caméra ne répond pas."), en moins de 2 s
#[test] fn zone_is_clamped()                  // 400 → "400" ; 50 → "200" ; 5000 → "1000", après "--zone"
#[test] fn missing_install_gives_no_camera()  // aucun processus lancé, None
#[cfg(unix)]
#[test] fn close_helper_closes_stdin_first()  // `cat` s'arrête seul en moins de 1 s ; `sleep 60` est tué après l'attente
// tests/emulator_test.rs
#[test] fn no_snapshot_only_with_camera()     // "-no-snapshot" présent si camera_webcam est défini, absent sinon
```

- [ ] **Step 2: Vérifier l'échec** — `cargo test --test camera_test --test emulator_test`.
- [ ] **Step 3: Implémenter.** Ordre de `prepare_camera` : `camera = false` → `None` ; état de l'installation ; lancement de l'assistant ; `register_active_camera` aussitôt ; `wait_ready` (10 s) ; `detect_webcam`, relancée toutes les 500 ms pendant 5 s au plus. Fermeture : `close_helper` avec 3 s d'attente. La fermeture passe toujours par `release_active_camera`, comme aujourd'hui. Avertissements :
  - absente : `Caméra non installée : lance « riotdroid camera installer » pour scanner les QR codes.`
  - ancienne : `Caméra à mettre à jour : relance « riotdroid camera installer ».`
  - introuvable : `La webcam RiotDroid n'apparaît pas dans l'émulateur. Relance « riotdroid camera installer ».`
  - succès (sans ⚠) : `Caméra : pose la souris sur le QR code, le cadre vert montre ce que voit Riot Mobile.`
- [ ] **Step 4: Vérifier** — `cargo test`, clippy et fmt propres.
- [ ] **Step 5: Commit** — `Caméra : la zone autour de la souris devient la caméra de Riot Mobile`

---

### Task 6: Documentation

**Files:**
- Modify: `README.md`

- [ ] **Step 1: Réécrire la section « Caméra = écran du PC »** : installation, utilisation en 3 étapes, `camera_zone`, `camera = false`, vie privée (pas de cadre, pas de capture ; toute application du PC peut ouvrir la webcam pendant que RiotDroid tourne), Windows 11 obligatoire, démarrage plus long. Ajouter les deux commandes au tableau et `riotdroid camera desinstaller` à la désinstallation, avant la suppression de `riotdroid.exe`.
- [ ] **Step 2: Expliquer le nettoyage d'OBS** : dans OBS, supprimer la collection de scènes et le profil « RiotDroid ». Retirer le reste des mentions d'OBS.
- [ ] **Step 3: Vérifier** — `grep -n -i obs README.md` ne renvoie que ce nettoyage ; chaque commande citée existe (`cargo run -- <commande> --help`).
- [ ] **Step 4: Commit** — `README : caméra RiotDroid sans OBS`

---

## À vérifier au premier essai sous Windows (pas automatisable ici)

1. `riotdroid camera installer` : une seule demande de droits, puis `riotdroid doctor` sans avertissement caméra.
2. Appareil photo d'Android : zone autour de la souris, cadre exact, clics possibles à travers le cadre.
3. **Riot Mobile scanne un vrai QR code du client Riot.** Si son aperçu coupe la zone, réduire la part de l'image occupée.
4. Chaque écran, chaque mise à l'échelle, bords et coins.
5. Cadre et webcam disparus après : fermeture de la caméra, de la fenêtre, Ctrl+C, fermeture de la console.
6. Même essai avec OBS et sa caméra virtuelle démarrés.
7. `riotdroid camera installer` relancé juste après un scan (DLL encore chargée).
