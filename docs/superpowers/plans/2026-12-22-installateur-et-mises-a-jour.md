# Installateur et mises à jour Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Un `.exe` qui installe RiotDroid et tout ce qu'il lui faut, et des mises à jour proposées au lancement qui gardent les comptes.

**Architecture:** L'installateur NSIS pose un seul fichier et appelle `riotdroid.exe`, qui porte toute la logique (testée en Rust). La mise à jour télécharge le nouvel exe à côté de l'ancien, l'essaie, puis échange les noms. GitHub Actions construit et publie à chaque étiquette `vX.Y.Z`.

**Tech Stack:** Rust ≥ 1.88, NSIS 3.09 (`amd64-unicode`), PowerShell 5.1, GitHub Actions, Wine pour les essais. Aucune nouvelle dépendance Rust.

**Spec:** `docs/superpowers/specs/2026-12-22-installateur-et-mises-a-jour-design.md`

## Global Constraints

- `cargo test --locked`, `cargo clippy --all-targets --locked -- -D warnings` (Linux et `x86_64-pc-windows-gnu`) et `cargo fmt --check` propres à chaque commit.
- Textes et commentaires en français, tutoiement. Aucun lien de session Claude dans les commits. Ne jamais committer `spikes/`. Aucun jeton personnel dans les builds : `GITHUB_TOKEN` seulement.
- Programme : `%LOCALAPPDATA%\Programs\RiotDroid`. Une installation ou une mise à jour n'écrit jamais dans `%LOCALAPPDATA%\RiotDroid`, ni ne modifie `comptes.toml` ou `config.toml`.
- Adresse : `https://github.com/NickNqck/RiotDroid/releases`. Fichiers publiés : `RiotDroid-Installateur.exe`, `riotdroid.exe`, `version.toml`.
- Chemins et noms passés à PowerShell par variables d'environnement, jamais dans le script (comme `shortcut.rs`).
- Licence MIT, `Copyright (c) 2026 NickNqck`. Toute nouvelle dépendance doit avoir une licence de la liste de `tools/licences.py`.
- Aucun test ne touche Internet, `%APPDATA%`, le vrai registre Windows ni un émulateur. Serveur local comme dans `tests/download_test.rs`.

## Review Focus

1. Pas de réseau, ou réseau d'hôtel qui répond une page HTML à la place de `version.toml` : démarrage normal en 3 s au plus. → Tâche 6, `fetch_rejects_*`
2. Coupure ou Ctrl+C pendant le téléchargement : l'ancien exe est intact, le lancement suivant recommence. → Tâche 6, `apply_survives_leftovers`
3. Deux raccourcis lancés en même temps, « oui » aux deux : une seule mise à jour. → Tâche 6, `only_one_update_at_a_time`
4. Installateur lancé pendant que RiotDroid est ouvert : il demande de le fermer, sans rien abîmer. → Tâche 5, essai Wine 3
5. Java 8 dans `JAVA_HOME` : le Java de RiotDroid est pris, celui du PC n'est pas touché. → Tâche 2, `private_java_is_used_when_path_is_too_old`

---

### Task 1: Ne jamais effacer les comptes sans accord

**Files:**
- Modify: `src/avd.rs`, `src/setup.rs`, `src/doctor.rs` (texte `FIX_SVM`), `tests/setup_test.rs`
- Create: `tests/fixtures/comptes-1.0.0.toml`, `tests/compat_test.rs`

**Interfaces:**
- Produces: `avd::has_user_data(cfg: &Config) -> bool` : un fichier dont le nom commence par `userdata-qemu.img` existe dans `avd_dir(cfg)`.

- [ ] **Step 1: Écrire les tests**

```rust
// setup_test.rs — appareil incomplet (sans riotdroid.ini) mais avec userdata-qemu.img.qcow2
#[test] fn broken_device_with_data_is_kept_when_refused()   // confirm → false : Err(KEPT), aucun appel à avdmanager, fichier toujours là
#[test] fn broken_device_with_data_is_recreated_when_accepted()  // confirm reçoit RECREATE, avdmanager appelé
#[test] fn broken_device_without_data_is_recreated_silently()    // confirm jamais appelé
// compat_test.rs
#[test] fn accounts_file_of_1_0_0_stays_readable()
    // Registry::load(fixture) : [("Test", 10), ("Élise Main", 11), ("smurf_2-b", 12)] ; save puis load : identique
```

- [ ] **Step 2: Vérifier l'échec** — `cargo test --test setup_test --test compat_test`.
- [ ] **Step 3: Implémenter.** La fixture est écrite par `Registry::save` du code actuel, puis figée : première ligne `# Ne jamais modifier : contrat de compatibilité.` Textes :
  - `RECREATE` : `L'appareil Android est incomplet, mais il contient encore les données de tes comptes. Le recréer les effacera toutes. Continuer ? (o/N)`
  - `KEPT` : `Appareil Android gardé tel quel, avec les données de tes comptes. Il manque un de ses fichiers de réglages : ne relance pas l'installation sans avoir sauvegardé le dossier « <avd_home> ».`
  - `FIX_SVM` : `Active la virtualisation dans le BIOS de ton PC (« SVM Mode » sur AMD, « Intel VT-x » sur Intel), puis redémarre.`
- [ ] **Step 4: Vérifier** — tests verts, suite complète, clippy, fmt.
- [ ] **Step 5: Commit** — `Comptes : Android n'est plus recréé sans accord s'il contient des données`

---

### Task 2: Java, hyperviseur et Riot Mobile installés par `setup`

**Files:**
- Create: `src/java.rs`, `src/prerequis.rs`, `tests/java_test.rs`, `tests/prerequis_test.rs`
- Modify: `src/lib.rs`, `src/doctor.rs`, `src/setup.rs`, `src/main.rs`, `tests/doctor_test.rs`, `tests/setup_test.rs`

**Interfaces:**
- Produces:

```rust
// java.rs
pub const JAVA_URL: &str = "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jre_x64_windows_hotspot_21.0.13.1_2.zip";
pub const JAVA_SHA256: &str = "e15ee1e54a5a3b38027a09cedfa87bc3348d7dd3ce50866dd3d9671d7fffc6c1";
pub fn private_home(cfg: &Config) -> PathBuf;                       // <parent de sdk_dir>/java
pub fn unpack(zip: &Path, home: &Path) -> anyhow::Result<()>;       // retire le premier dossier de l'archive
pub fn install(cfg: &Config) -> anyhow::Result<()>;                 // download_verified puis unpack, archive supprimée
// doctor.rs : le Java privé est le dernier candidat, après JAVA_HOME et le PATH
pub fn find_java_home(r: &dyn CommandRunner, java_home_env: Option<PathBuf>, private: &Path) -> Option<PathBuf>;
// prerequis.rs
#[derive(Debug, PartialEq)] pub enum Ready { Continue, Reboot }
pub fn prepare(r: &dyn CommandRunner, cfg: &Config, java_found: bool, confirm: &dyn Fn(&str) -> bool,
               fetch_java: &dyn Fn(&Config) -> anyhow::Result<()>) -> anyhow::Result<Ready>;
pub fn enable_hypervisor(r: &dyn CommandRunner) -> anyhow::Result<Ready>;
pub fn pick_app(r: &dyn CommandRunner) -> anyhow::Result<Option<PathBuf>>;   // fenêtre Windows ; annulée → None
```

- [ ] **Step 1: Écrire les tests**

```rust
// java_test.rs
#[test] fn unpack_strips_the_top_folder()          // jdk-x-jre/bin/java.exe → <home>/bin/java.exe ; ancien contenu remplacé
#[test] fn unpack_rejects_paths_outside()          // "../x" : Err, <home> d'avant intact
#[test] fn interrupted_unpack_leaves_no_half_java()  // archive tronquée : Err, <home> absent
// doctor_test.rs
#[test] fn private_java_is_used_when_path_is_too_old()  // JAVA_HOME = Java 8, PATH = Java 8, privé = 21 → privé ; PATH = 21 → PATH
// prerequis_test.rs
#[test] fn java_is_fetched_only_when_missing()     // sans question
#[test] fn hypervisor_is_enabled_with_consent()    // HypervisorPresent False, confirm oui, dism 3010 → Reboot
#[test] fn hypervisor_refusal_continues()          // confirm non → Continue, dism jamais lancé (le diagnostic explique ensuite)
#[test] fn bios_off_does_not_offer_hypervisor()    // firmware False et HypervisorPresent False → aucune question
#[test] fn dism_codes()                            // 0 → Continue ; 3010 → Reboot ; autre → Err
#[test] fn pick_app_cases()                        // chemin accentué ; sortie vide → None
// setup_test.rs
#[test] fn app_is_offered_only_for_a_new_device()
```

- [ ] **Step 2: Vérifier l'échec**, puis **Step 3: Implémenter.**
  - `unpack` extrait dans `<home>.nouveau`, puis renomme. `install` affiche la progression comme `fetch_tools_real` (fonction d'affichage partagée).
  - `prepare` est appelé au début de `run_setup`, avant le diagnostic. Si l'émulateur est déjà installé, l'hyperviseur est jugé par `accel_usable`, comme dans `doctor`.
  - `enable_hypervisor` : PowerShell `Start-Process` sur `System32\dism.exe` (dossier demandé à Windows, voir `camera_install::system_program`, rendu `pub(crate)`), `-Verb RunAs -Wait -PassThru`, arguments `/online /enable-feature /featurename:HypervisorPlatform /all /norestart`. Refus : `Activation refusée : relance RiotDroid et accepte la demande de Windows.`
  - Question : `La « Plateforme d'hyperviseur Windows » est nécessaire et désactivée. L'activer ? Windows demandera les droits administrateur. (o/N)`
  - `Reboot` : `setup` s'arrête avec le code 0 et `Redémarre Windows, puis ouvre RiotDroid : l'installation reprendra.` RiotDroid ne redémarre jamais le PC.
  - `run_setup_with` reçoit deux fonctions en plus : `fix_accel` (à la place de l'arrêt après l'installation des paquets quand l'accélération manque : même question, même suite) et `offer_app`, appelée à la fin si l'appareil vient d'être créé.
  - `offer_app` : `Choisis le fichier Riot Mobile (.apk, .xapk ou .apkm) dans la fenêtre qui s'ouvre.`, `pick_app` (`System.Windows.Forms.OpenFileDialog`, sortie UTF-8), puis `emulator::with_running` et `apk::install`. Annulé ou raté : `⚠` avec la commande `riotdroid install <fichier>`, `setup` réussit quand même.
  - `riotdroid setup --attendre` (option cachée) attend Entrée à la fin, erreur ou non.
- [ ] **Step 4: Vérifier** — tests verts, suite complète, clippy, fmt.
- [ ] **Step 5: Commit** — `Installation : Java, hyperviseur et Riot Mobile pris en charge par setup`

---

### Task 3: Commandes appelées par l'installateur

**Files:**
- Create: `src/installation.rs`, `tests/installation_test.rs`
- Modify: `src/lib.rs`, `src/main.rs`, `src/shortcut.rs`, `tests/shortcut_test.rs`

**Interfaces:**
- Produces:

```rust
// shortcut.rs
pub fn account_shortcuts(r: &dyn CommandRunner) -> anyhow::Result<Vec<String>>;  // noms des « RiotDroid - <nom>.lnk » du bureau
pub fn remove_menu_shortcut(r: &dyn CommandRunner) -> anyhow::Result<()>;
// installation.rs
pub const UNINSTALLER: &str = "Desinstaller.exe";
pub fn installed_dir(exe: &Path) -> Option<PathBuf>;     // dossier de l'exe s'il contient UNINSTALLER
pub enum After { Done, OtherCopy(PathBuf) }
pub fn after_install(r: &dyn CommandRunner, exe: &Path, reg: &Registry, home: Option<&Path>) -> anyhow::Result<After>;
pub struct DataDirs { pub local: PathBuf, pub roaming: PathBuf }     // ...\RiotDroid
pub fn before_uninstall(r: &dyn CommandRunner, cfg: &Config, exe: &Path, reg: &Registry, erase: Option<&DataDirs>) -> Vec<String>;  // avertissements
```

Commandes cachées : `riotdroid installation apres` (codes : 0 fait, 1 échec partiel, 3 autre copie trouvée) et `riotdroid installation retrait [--donnees]` (0 ou 1).

- [ ] **Step 1: Écrire les tests**

```rust
#[test] fn installed_dir_needs_the_uninstaller()
#[test] fn after_install_repoints_existing_shortcuts_only()
    // comptes Test, Test2 ; bureau : "RiotDroid - Test.lnk" et "RiotDroid - Inconnu.lnk" → menu et Test recréés, rien pour Test2 ni Inconnu
#[test] fn after_install_adds_the_command()         // script du PATH lancé, dossier transmis par RIOTDROID_DIR
#[test] fn after_install_reports_a_cargo_copy()     // <home>/.cargo/bin/riotdroid.exe → OtherCopy, fichier laissé
#[test] fn uninstall_keeps_data_by_default()        // erase None : les deux dossiers restent
#[test] fn uninstall_erases_only_the_two_folders()  // erase Some : les deux partent ; un sdk_dir ailleurs reste, avertissement avec son chemin
#[test] fn uninstall_continues_after_a_failure()    // caméra refusée → avertissement, raccourcis et PATH retirés quand même
```

- [ ] **Step 2: Vérifier l'échec**, puis **Step 3: Implémenter.** Un registre illisible compte comme vide pour `apres` (avec code 1), sans jamais y toucher. Script du PATH, qui garde les `%VARIABLES%` et prévient Windows :

```powershell
$ErrorActionPreference = 'Stop'
$k = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
$old = [string]$k.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
$parts = @($old.Split(';') | Where-Object { $_ -and $_.TrimEnd('\') -ne $env:RIOTDROID_DIR.TrimEnd('\') })
if ($env:RIOTDROID_ADD -eq '1') { $parts = @($env:RIOTDROID_DIR) + $parts }
$k.SetValue('Path', ($parts -join ';'), 'ExpandString')
[Environment]::SetEnvironmentVariable('RIOTDROID_SIGNAL', $null, 'User')
```

  `before_uninstall`, dans l'ordre : arrêt de l'émulateur, retrait de la caméra si installée, raccourcis (menu et tous les comptes), PATH, données.
- [ ] **Step 4: Vérifier** — tests verts, suite complète, clippy, fmt.
- [ ] **Step 5: Commit** — `Installation : raccourcis, commande riotdroid et désinstallation`

---

### Task 4: Licence MIT et programmes prêts à être signés

**Files:**
- Create: `LICENSE`, `LICENCES-TIERCES.txt`, `tools/licences.py`, `tests/licence_test.rs`
- Modify: `Cargo.toml` (`license = "MIT"`), `assets/riotdroid.rc`, `build.rs`, `README.md`

**Interfaces:**
- Produces: `python3 tools/licences.py` écrit `LICENCES-TIERCES.txt` ; avec `--verifier`, il sort en erreur si le fichier n'est pas à jour.

- [ ] **Step 1: Écrire les tests**

```rust
#[test] fn license_is_mit()            // LICENSE commence par "MIT License" et contient "Copyright (c) 2026 NickNqck" ; Cargo.toml : license = "MIT"
#[test] fn third_parties_are_listed()  // LICENCES-TIERCES.txt nomme winit, tokio, tonic, reqwest, l'emulator_controller.proto (Apache-2.0) et mingw-w64
```

- [ ] **Step 2: Vérifier l'échec** — `cargo test --test licence_test`.
- [ ] **Step 3: Implémenter.**
  - `LICENSE` : texte MIT officiel, en anglais, mot pour mot.
  - `tools/licences.py` : `cargo metadata --locked --filter-platform x86_64-pc-windows-msvc`, dépendances normales seulement ; pour chaque paquet, nom, version, licence et ses fichiers `LICENSE*`, `COPYING*`, `NOTICE*`, les textes identiques écrits une fois. Ordre alphabétique, sortie sans date ni chemin local. Il s'arrête si une licence sort de cette liste : MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, 0BSD, BSL-1.0, Unicode-3.0, Unlicense, MPL-2.0, CDLA-Permissive-2.0. À la main dans le script : le proto de l'émulateur, mingw-w64 et GCC (exception d'exécution), liés à la webcam.
  - `riotdroid.rc` : bloc `VERSIONINFO` avec `ProductName` = `RiotDroid`, `CompanyName` = `NickNqck`, `LegalCopyright`, `FileVersion` et `ProductVersion` tirés de `CARGO_PKG_VERSION` par `build.rs` (macros d'`embed_resource`), pour ne jamais différer de `Cargo.toml`.
  - README, section « Licence » : MIT, renvoi aux deux fichiers. Riot Mobile, Android et Java gardent leurs propres licences et ne sont pas fournis avec RiotDroid.
- [ ] **Step 4: Vérifier** — tests verts, `tools/licences.py --verifier`, version lisible dans l'exe croisé (`x86_64-w64-mingw32-objdump -p` ou Wine), suite complète, clippy, fmt.
- [ ] **Step 5: Commit** — `Licence : MIT, licences des dépendances et version dans riotdroid.exe`

---

### Task 5: L'installateur

**Files:**
- Create: `installateur/riotdroid.nsi`, `installateur/construire.sh`, `installateur/essai-wine.sh`, `.cargo/config.toml`
- Modify: `Cargo.toml`, `Cargo.lock` (version `1.0.0`), `.gitignore` (`installateur/sortie/`)

**Interfaces:**
- Consumes: `installation apres`, `installation retrait [--donnees]`, `setup --attendre`.
- Produces: `installateur/construire.sh <riotdroid.exe> <version> <dossier de sortie>` écrit `RiotDroid-Installateur.exe`, `riotdroid.exe` et `version.toml` :

```toml
version = "1.0.0"
sha256 = "<empreinte de riotdroid.exe, 64 caractères hexadécimaux>"
taille = 12345678
```

- [ ] **Step 1: Écrire `essai-wine.sh`** (préfixe Wine jetable, `env -i` comme `/tmp/rsrc/winerun`, exe croisé `x86_64-pc-windows-gnu`). Il échoue si :
  1. après `/S`, il manque `riotdroid.exe`, `Desinstaller.exe`, ou `DisplayVersion` = `1.0.0` dans `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\RiotDroid` ;
  2. une réinstallation par-dessus change `comptes.toml`, `config.toml` ou un fichier témoin de `%LOCALAPPDATA%\RiotDroid` ;
  3. avec `riotdroid.exe` ouvert, `/S` ne rend pas le code 2 ou change l'exe ;
  4. `Desinstaller.exe /S` laisse le programme ou la clé, ou efface une donnée.
- [ ] **Step 2: Vérifier l'échec** — `installateur/essai-wine.sh` : `riotdroid.nsi` absent.
- [ ] **Step 3: Écrire l'installateur.**
  - `.cargo/config.toml` : `[target.x86_64-pc-windows-msvc]`, `rustflags = ["-C", "target-feature=+crt-static"]` (sinon il manque `vcruntime140.dll` sur un PC neuf).
  - NSIS : `Unicode true`, `Target amd64-unicode`, `RequestExecutionLevel user`, MUI2 en français, icône `assets/riotdroid.ico`, `InstallDir "$LOCALAPPDATA\Programs\RiotDroid"`, sans page de choix du dossier. Refus si Windows < 11 (`AtLeastBuild 22000`, sauf sous Wine en `/S`) ou pas x64.
  - Avant la copie : ouverture de l'exe existant en écriture (`FileOpen … a`) ; échec → `RiotDroid est ouvert. Ferme-le, puis clique sur Réessayer.` (Réessayer, Annuler), et en `/S` code 2.
  - Après la copie : `installation apres`, sans fenêtre. Code 3 → `Une autre copie de RiotDroid existe (installée avec cargo). Pour éviter les mélanges, lance « cargo uninstall riotdroid ».` Code 1 → `RiotDroid est installé, mais un raccourci ou la commande « riotdroid » n'a pas pu être créé.` Aucun message en `/S`.
  - Dernière page : case cochée `Préparer Android maintenant (environ 10 Go)` → `riotdroid.exe setup --attendre`.
  - Fichiers posés à côté de l'exe : `LICENSE.txt` et `LICENCES-TIERCES.txt`, retirés à la désinstallation. Pas de page « accepter la licence » : MIT ne la demande pas. L'installateur porte aussi ses informations de version (`VIProductVersion`, `VIAddVersionKey`), identiques à celles de l'exe.
  - Clé de désinstallation : `DisplayName`, `DisplayVersion`, `Publisher` = `NickNqck`, `DisplayIcon`, `InstallLocation`, `UninstallString`, `QuietUninstallString`, `EstimatedSize`, `NoModify`, `NoRepair`.
  - Désinstallation : même contrôle « ouvert » ; `Effacer aussi Android et tous tes comptes Riot enregistrés dans RiotDroid ? C'est définitif.` (Oui, Non ; Non par défaut et en `/S`) ; `installation retrait` ; suppression des fichiers nommés (`riotdroid.exe`, `riotdroid.ancien.exe`, `riotdroid.nouveau.exe`, `Desinstaller.exe`), jamais `RMDir /r`.
- [ ] **Step 4: Vérifier** — `installateur/essai-wine.sh` : les 4 essais passent ; `makensis` sans avertissement.
- [ ] **Step 5: Commit** — `Installateur : RiotDroid-Installateur.exe`

---

### Task 6: Chercher, vérifier et poser une mise à jour

**Files:**
- Create: `src/update.rs`, `tests/update_test.rs`
- Modify: `src/lib.rs`, `src/instance.rs`, `src/config.rs` (`maj: bool`, `true` par défaut), `tests/config_test.rs`

**Interfaces:**
- Consumes: `download::download_verified`, `accounts::Registry`, `installation::installed_dir`.
- Produces:

```rust
// instance.rs
pub fn is_open(path: &Path) -> bool;                       // le verrou d'instance est tenu
// update.rs
pub const RELEASES: &str = "https://github.com/NickNqck/RiotDroid/releases";
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)] pub struct Version(pub u32, pub u32, pub u32);  // FromStr strict « x.y.z », Display
pub fn current() -> Version;                               // CARGO_PKG_VERSION
#[derive(Debug, PartialEq)] pub struct Latest { pub version: Version, pub sha256: String, pub size: u64 }
pub fn fetch_latest(base: &str, timeout: Duration) -> anyhow::Result<Latest>;     // <base>/latest/download/version.toml
#[derive(Debug, PartialEq)] pub enum Offer { Nothing, Ask, Remind }
pub fn offer(current: Version, latest: Version, skipped: Option<Version>) -> Offer;
pub fn skipped(config_dir: &Path) -> Option<Version>;      // maj.toml : ignoree = "1.1.0"
pub fn skip(config_dir: &Path, v: Version) -> anyhow::Result<()>;
pub fn apply(r: &dyn CommandRunner, base: &str, exe: &Path, config_dir: &Path, latest: &Latest) -> anyhow::Result<()>;
pub fn clean_old(exe: &Path);                              // supprime riotdroid.ancien.exe, sans erreur s'il sert encore
```

- [ ] **Step 1: Écrire les tests** (serveur local, dossiers temporaires, `FakeRunner` pour le nouvel exe)

```rust
#[test] fn version_parsing()                 // "1.10.0" > "1.9.9" ; refusés : "1.0", "v1.0.0", "1.0.0-beta", "1.0.0/../x"
#[test] fn fetch_reads_the_latest()
#[test] fn fetch_rejects_html_page()         // aussi : 404, empreinte de 63 caractères, taille > 100 Mo, réponse > 4 Ko
#[test] fn fetch_rejects_slow_server()       // serveur muet : Err en moins de 4 s avec un délai de 3 s
#[test] fn offer_cases()                     // plus récente → Ask ; ignorée → Remind ; plus récente que l'ignorée → Ask ; égale ou plus ancienne → Nothing
#[test] fn apply_swaps_after_checks()        // exe = nouveau contenu, riotdroid.ancien.exe = ancien ; adresse demandée : /download/v1.1.0/riotdroid.exe
#[test] fn apply_backs_up_accounts()         // sauvegardes/1.0.0/{comptes,config}.toml identiques ; originaux inchangés (octets)
#[test] fn apply_refuses_bad_hash()          // exe inchangé, riotdroid.nouveau.exe absent
#[test] fn apply_refuses_wrong_version()     // le nouvel exe répond "riotdroid 1.0.9"
#[test] fn apply_refuses_when_accounts_differ()  // il liste "Test" au lieu de "Test", "Élise" ; ou code ≠ 0 ; ou ne démarre pas
#[test] fn apply_rolls_back_failed_swap()    // second renommage impossible : l'ancien exe retrouve son nom
#[test] fn apply_survives_leftovers()        // .nouveau.exe, .nouveau.exe.part et .ancien.exe d'un essai coupé : réussit
#[test] fn only_one_update_at_a_time()       // maj.lock tenu → Err("Une mise à jour est déjà en cours.")
#[test] fn config_without_maj_is_enabled()
```

- [ ] **Step 2: Vérifier l'échec**, puis **Step 3: Implémenter `apply`**, dans cet ordre : verrou `maj.lock` (`lock` d'`instance.rs`, rendu `pub(crate)`) ; sauvegarde ; téléchargement de `<base>/download/v<version>/riotdroid.exe` vers `riotdroid.nouveau.exe` ; essai du nouvel exe : `--version` = `riotdroid <version>`, `comptes` = noms du registre actuel (`Aucun compte.` s'il est vide) ; `riotdroid.exe` → `riotdroid.ancien.exe`, puis `riotdroid.nouveau.exe` → `riotdroid.exe` ; `DisplayVersion` par `reg add` (échec : avertissement). Toute erreur avant l'échange supprime `riotdroid.nouveau.exe`.
- [ ] **Step 4: Vérifier** — tests verts, suite complète, clippy, fmt.
- [ ] **Step 5: Commit** — `Mise à jour : recherche, essai et remplacement de riotdroid.exe`

---

### Task 7: Proposer la mise à jour au lancement

**Files:**
- Modify: `src/main.rs`, `src/update.rs`, `tests/update_test.rs`, `installateur/essai-wine.sh`

**Interfaces:**
- Consumes: tout ce que produit la tâche 6, `camera_install::{state, request_install}`.
- Produces:

```rust
#[derive(Debug, PartialEq)] pub enum Outcome { Continue, Relaunch }
pub fn at_launch(current: Version, fetch: &dyn Fn() -> anyhow::Result<Latest>, config_dir: &Path,
                 ask: &dyn Fn(&str) -> bool, apply: &dyn Fn(&Latest) -> anyhow::Result<()>, say: &dyn Fn(&str)) -> Outcome;
```

Commande visible : `riotdroid maj`, « Cherche et installe une mise à jour ».

- [ ] **Step 1: Écrire les tests**

```rust
#[test] fn launch_offline_says_nothing()     // fetch Err → Continue, say jamais appelé
#[test] fn launch_accepts()                  // question exacte de la spec ; apply appelé → Relaunch
#[test] fn launch_refuses_once()             // non → Continue, version ignorée ; lancement suivant : aucune question, une ligne avec `riotdroid maj`
#[test] fn launch_failed_update_continues()  // apply Err → Continue, "⚠ Mise à jour impossible : <cause>. RiotDroid 1.0.0 continue."
```

- [ ] **Step 2: Vérifier l'échec**, puis **Step 3: Brancher dans `main.rs`**, au tout début de `run`, avant le menu :
  - Recherche seulement si `cfg.maj`, copie installée (`installed_dir`), entrée standard = terminal, aucun RiotDroid ouvert (`is_open`) et `RIOTDROID_MAJ` absente. `clean_old` à chaque lancement.
  - Question (O/n) : Entrée ou `o` = oui ; fin de l'entrée = non.
  - `Relaunch` : même exe, mêmes arguments, `RIOTDROID_MAJ=1`, même terminal. Le parent ignore Ctrl+C, attend, rend le code de l'enfant et n'affiche pas « Appuie sur Entrée ».
  - `riotdroid maj` : ignore `maj.toml` et `cfg.maj`. Textes : `RiotDroid est à jour (1.0.0).` ; `Ferme RiotDroid, puis relance « riotdroid maj ».` ; hors installation : `Cette copie n'a pas été posée par l'installateur : elle ne se met pas à jour toute seule.` Une erreur réseau est affichée, code 1.
  - Caméra `Outdated`, activée, dans un terminal et sans RiotDroid ouvert : `La caméra RiotDroid a changé. La mettre à jour ? Windows demandera les droits administrateur. (O/n)`, puis `request_install`. Refus ou échec : comportement actuel.
- [ ] **Step 4: Ajouter l'essai Wine 5** : `RELEASES` remplaçable par `RIOTDROID_RELEASES` dans les builds de debug seulement (`cfg!(debug_assertions)`). Installer une 1.0.0 de debug, servir une 1.1.0 en local, lancer `riotdroid maj` : `--version` rend `1.1.0`, `comptes.toml` inchangé, `DisplayVersion` = `1.1.0`.
- [ ] **Step 5: Vérifier** — tests verts, 5 essais Wine, suite complète, clippy, fmt.
- [ ] **Step 6: Commit** — `Mise à jour : proposée au lancement, commande riotdroid maj`

---

### Task 8: Publication et documentation

**Files:**
- Create: `.github/workflows/verifier.yml`, `.github/workflows/publier.yml`
- Modify: `README.md`

**Interfaces:**
- Consumes: `installateur/construire.sh`, `installateur/essai-wine.sh`.

- [ ] **Step 1: `verifier.yml`** — à chaque poussée sur `dev` et `main` : tests sur `windows-latest` ; tests, clippy, fmt et `tools/licences.py --verifier` sur `ubuntu-24.04`. Sur `ubuntu-24.04` aussi : `native/camera/build.sh` relancé avec mingw-w64, puis `git diff --exit-code native/camera/bin` : les binaires de la webcam fournis viennent bien des sources (vérifié à la main le 22/12/2026 : mêmes octets). `permissions: contents: read`, actions `actions/*` seulement.
- [ ] **Step 2: `publier.yml`** — sur les étiquettes `v*.*.*`, travaux enchaînés :
  1. `windows-latest` : l'étiquette doit être `v` + version de `Cargo.toml`, sinon échec ; tests ; `cargo build --release --locked`.
  2. `ubuntu-24.04` : même contrôle de la webcam et des licences que `verifier.yml`, `apt-get install nsis`, `construire.sh`.
  3. `windows-latest` : installation `/S`, `riotdroid.exe --version`, réinstallation, désinstallation `/S`, sur un vrai Windows ; aucune DLL `vcruntime` requise (`dumpbin /dependents`).
  4. `ubuntu-24.04`, seul à avoir `contents: write` : `gh release create --draft` avec les trois fichiers, puis `gh release edit --draft=false --latest`. Une version n'est donc visible que complète.
- [ ] **Step 3: README.** Installation par l'installateur en premier (avec l'avertissement Windows), compilation reléguée en fin de page, mises à jour, `maj = false`, désinstallation, passage depuis `cargo install`, publication d'une version (changer `Cargo.toml`, étiqueter, pousser). Mention : `RiotDroid n'est pas affilié à Riot Games et n'est ni approuvé ni soutenu par Riot Games.`
- [ ] **Step 4: Vérifier** — fichiers YAML lus sans erreur ; pousser `dev` et lire le résultat de `verifier.yml`. Un test qui échoue sous Windows seulement est corrigé ici.
- [ ] **Step 5: Commit** — `Publication : vérification et versions sur GitHub`

---

## Après les tâches (avec NickNqck)

1. **NickNqck** rend le dépôt public et choisit `dev` comme branche par défaut (`main` ne contient que d'anciens documents). Pas avant sa relecture : l'historique devient visible.
2. Avec son accord : étiquette `v1.0.0`, puis vérification des trois fichiers publiés.
3. **Signature gratuite (SignPath Foundation)**, après la 1.0.0, car un projet déjà publié est exigé. NickNqck dépose la demande (compte et double authentification à lui) ; textes préparés à ce moment-là : présentation, « Code signing policy », vie privée. Acceptation non garantie. Si elle vient, un petit plan à part ajoutera l'étape de signature : signer `riotdroid.exe` et l'installateur **avant** de calculer l'empreinte de `version.toml`, et laisser la webcam intégrée telle quelle, sinon Windows redemanderait les droits administrateur à chaque mise à jour.

## À vérifier sous Windows (pas automatisable ici)

1. Sur son PC : installateur par-dessus l'existant, `Test` et `Test2` toujours connectés, raccourcis valides, message sur la copie de `cargo`.
2. Une `v1.0.1` d'essai : question au lancement, mise à jour, ouverture du compte dans le même terminal, `Test` et `Test2` toujours connectés.
3. « Non », puis `riotdroid maj`.
4. Installateur lancé pendant que RiotDroid est ouvert.
5. Sur un PC sans Java ni hyperviseur, si possible : installation complète, redémarrage compris.
6. Désinstallation sans effacer, puis réinstallation : les comptes reviennent.
