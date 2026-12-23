# Raccourci au choix et désinstallation facile — plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Proposer le raccourci du bureau dans l'installateur (coché par défaut) et rendre la désinstallation accessible depuis le menu Démarrer et la fenêtre des comptes.

**Architecture:** NSIS crée et retire lui-même les raccourcis « RiotDroid » ; `riotdroid.exe installation apres|retrait` ne garde que les raccourcis des comptes et la commande `riotdroid`. La désinstallation depuis la fenêtre est une `Request` de plus : la file d'attente existante éteint Android, puis la fenêtre lance `Desinstaller.exe` et se ferme.

**Tech Stack:** NSIS 3.09 (MUI2, nsDialogs), Rust 1.97.0 (minimum 1.95), egui/eframe 0.38, Wine pour les essais.

**Spec:** `docs/superpowers/specs/2026-12-23-raccourci-et-desinstallation-design.md`

## Global Constraints

- Branche `dev`. Version inchangée : 1.0.0, pas encore publiée. Aucune étiquette.
- Textes en français, tutoiement, exactement : « Créer un raccourci sur le bureau », « Désinstaller RiotDroid », « Désinstaller RiotDroid… » (dans « Réglages »).
- Raccourcis : `$DESKTOP\RiotDroid.lnk`, `$SMPROGRAMS\RiotDroid\RiotDroid.lnk` (cible `riotdroidw.exe`), `$SMPROGRAMS\RiotDroid\Désinstaller RiotDroid.lnk` (cible `Desinstaller.exe`).
- L'installateur n'écrit rien dans les dossiers de données.
- Avant chaque commit : `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, la même commande avec `--target x86_64-pc-windows-gnu`, `cargo test --locked`. Avec `CARGO_PROFILE_DEV_DEBUG=0` (disque).
- Commits en français, « Zone : description », sans lien de session ; pousser sur `dev` après chacun.

## Review Focus

1. Case décochée, puis « Préparer Android » : le raccourci refusé ne revient pas (tâche 1, `installed_copy_leaves_the_desktop_alone`).
2. Case décochée : RiotDroid s'ouvre quand même depuis le menu Démarrer (tâche 1, essai Wine 1 et étape 7).
3. « Désinstaller » cliqué pendant qu'Android est prêt à l'avance : Android s'éteint d'abord (tâche 2, `uninstall_stops_android_first_then_closes`).
4. Désinstalleur qui ne se lance pas : la fenêtre reste, avec l'erreur (tâche 2, `uninstaller_that_does_not_start_keeps_the_window`).
5. Android jamais préparé ou liste des comptes illisible : on peut quand même désinstaller (tâche 2, `uninstall_needs_neither_android_nor_accounts`).

---

### Task 1: Raccourcis posés par l'installateur

**Files:**
- Modify: `installateur/riotdroid.nsi`, `installateur/essai-wine.sh`, `.github/workflows/publier.yml`, `src/installation.rs`, `src/shortcut.rs`, `src/setup.rs`, `README.md`
- Test: `tests/installation_test.rs`, `tests/shortcut_test.rs`, `tests/setup_test.rs`

**Interfaces — Produces:**
- `setup::desktop_shortcut(r: &dyn CommandRunner, exe: &Path) -> anyhow::Result<Option<PathBuf>>` : `Ok(None)` pour une copie installée (`installed_dir(exe).is_some()`), sinon `create_shortcut(r, exe, None)`.
- Le paramètre `shortcut` de `run_setup_with` devient `&dyn Fn(&dyn CommandRunner) -> anyhow::Result<Option<PathBuf>>` ; `Ok(None)` n'affiche rien.
- `after_install` et `before_uninstall*` gardent leur signature, sans le raccourci du menu. `remove_menu_shortcut` et `REMOVE_MENU_SHORTCUT_SCRIPT` sont supprimés.

- [ ] **Step 1: Tests Rust**
  - `setup_test.rs`, `installed_copy_leaves_the_desktop_alone` : avec `Desinstaller.exe` à côté de l'exe, `desktop_shortcut` rend `None` et `r.calls()` est vide ; sans lui, il rend le chemin écrit par PowerShell. Adapter `ok_shortcut` au nouveau type.
  - `installation_test.rs`, `after_install_repoints_existing_shortcuts_only` : `env_values(&r, SHORTCUT_SCRIPT, EXE_ENV)` est vide ; le reste ne change pas.
  - `after_install_tries_everything_after_a_failure` : faire échouer `ACCOUNT_SHORTCUT_SCRIPT` ; `PATH_SCRIPT` est quand même appelé avec `RIOTDROID_ADD` = `1`.
  - `uninstall_keeps_data_by_default` : retirer l'assertion sur `REMOVE_MENU_SHORTCUT_SCRIPT` ; retirer le script de `powershell_ok` et l'essai `remove_menu_shortcut_only_targets_the_menu`.
- [ ] **Step 2:** `cargo test --test setup_test --test installation_test --test shortcut_test` → échec de compilation (`desktop_shortcut`).
- [ ] **Step 3: Implémenter le côté Rust**, puis relancer la commande → PASS.
- [ ] **Step 4: Essais Wine** (`essai-wine.sh`). Bureau : `%USERPROFILE%\Desktop` ; menu : `%APPDATA%\Microsoft\Windows\Start Menu\Programs\RiotDroid`. Vérifier que ces deux dossiers sont dans `$tmp`.
  - Essai 1 : les trois `.lnk` existent ; `RiotDroid.lnk` contient `riotdroidw.exe` et « Désinstaller RiotDroid.lnk » contient `Desinstaller.exe` (chercher en ASCII et en UTF-16).
  - Essai 3 : les trois `.lnk` sont toujours là après la désinstallation refusée.
  - Essai 4 : plus aucun des trois, ni le dossier du menu, après chaque désinstallation.
  - Mettre à jour l'en-tête : seuls les raccourcis des comptes et la commande ne sont pas essayés.
- [ ] **Step 5:** `installateur/essai-wine.sh` → `ÉCHEC` sur le menu Démarrer (essai 1).
- [ ] **Step 6: Installateur** (`riotdroid.nsi`)
  - `Var Bureau`, mise à `1` au tout début de `.onInit`, avant le `Return` de Wine.
  - Page d'accueil : dans sa fonction `SHOW`, `${NSD_CreateCheckbox} 120u 178u 195u 10u "Créer un raccourci sur le bureau"` sur `$mui.WelcomePage`, fond `${MUI_BGCOLOR}`, état d'après `$Bureau` (un retour en arrière le garde). `MUI_PAGE_CUSTOMFUNCTION_LEAVE` relit la case.
  - Section d'installation, après les clés du registre, `SetOutPath "$INSTDIR"` : menu Démarrer toujours ; bureau créé si `$Bureau` vaut `1`, supprimé sinon. Un échec affiche l'avertissement existant sur les raccourcis, une seule fois, et n'arrête pas l'installation.
  - Désinstallation, après la suppression réussie de `riotdroid.exe` : supprimer les trois `.lnk`, puis `RMDir` du dossier du menu (sans `/r`).
- [ ] **Step 7: Vérifier.** `installateur/essai-wine.sh` → « Les 6 essais passent. » Puis, dans un préfixe jetable réglé sur Windows 11 (`winecfg -v win11`) et sous Xvfb, ouvrir l'installateur sans `/S` : sur une capture, la case est cochée, lisible et ne recouvre pas le texte. La décocher et installer : pas de raccourci sur le bureau, les deux du menu présents. Réinstaller case cochée, puis décochée : le raccourci apparaît, puis disparaît.
- [ ] **Step 8: Vrai Windows** (`publier.yml`) : `Verifier` contrôle aussi les deux `.lnk` du menu (`[Environment]::GetFolderPath('Programs')`) et leur cible ; après la désinstallation, le dossier du menu n'existe plus.
- [ ] **Step 9: README.** « Installation » (étape 3) : la case et le menu Démarrer. « Raccourcis du bureau » : l'installateur le propose, « Préparer Android » ne le crée que pour une copie compilée soi-même. « Désinstallation » : menu Démarrer, « Désinstaller RiotDroid », en premier ; les Paramètres de Windows ensuite.
- [ ] **Step 10: Commit** « Installateur : raccourci du bureau au choix, menu Démarrer », puis pousser.

### Task 2: Désinstaller depuis « Réglages »

**Files:**
- Modify: `src/launcher/model.rs`, `src/launcher/view.rs`, `src/launcher/jobs.rs`, `src/bin/riotdroidw.rs`, `README.md`
- Test: `tests/launcher_model_test.rs`, `tests/launcher_view_test.rs`, `tests/launcher_jobs_test.rs`, module d'essais de `riotdroidw.rs`

**Interfaces:**
- Consumes: `installation::{installed_dir, UNINSTALLER}`, `Job::start(program, request, file, work)`, la file `submit` / `must_wait` / `follow_queue`.
- Produces: `Request::Uninstall` ; `Event::Uninstall` ; `Model.installed: bool` (faux dans `Model::new`, posé par `App::new` avec `installed_dir(&paths.window).is_some()`) ; `Paths::uninstaller(&self) -> PathBuf` ; `App.closing: bool`.

- [ ] **Step 1: Tests du modèle** (`launcher_model_test.rs`)
  - Ajouter `Request::Uninstall` à `exclusive()` : les essais existants couvrent le compte ouvert et le travail en cours. Adapter `missing_android_allows_only_setup` et `unreadable_accounts_block_everything`, où il reste permis.
  - `uninstall_needs_neither_android_nor_accounts` : `handle(Event::Uninstall)` rend `Some(Effect::Run(Request::Uninstall))` avec `needs_setup: true`, puis avec `accounts: Err(..)`.
  - `busy_text` pour `Uninstall` : « Fermeture d'Android avant la désinstallation… ».
- [ ] **Step 2: Tests du dessin** (`launcher_view_test.rs`)
  - `uninstall_is_offered_only_to_an_installed_copy` : « Désinstaller RiotDroid… » absent de « Réglages » si `installed` est faux ; présent sinon, entier dans la fenêtre pour chaque taille de `SIZES`.
  - `uninstall_click_asks_the_window` : un clic donne `[Event::Uninstall]`.
  - `uninstall_is_greyed_while_an_account_is_open`.
- [ ] **Step 3: Tests de la fenêtre** (`riotdroidw.rs`, faux `Desinstaller.exe` écrit par `script`)
  - `uninstall_launches_the_uninstaller_and_closes` : le script est lancé sans argument, `run_until` rend vrai (fenêtre à fermer), `calls(&dir)` est vide.
  - `uninstall_stops_android_first_then_closes` : sur le modèle de `update_stops_android_first` ; le désinstalleur n'est pas lancé tant que la phase est `Ready`, et `prechauffe` n'est pas relancé ensuite.
  - `uninstaller_that_does_not_start_keeps_the_window` : fichier supprimé après `App::new` ; `run_until` rend faux et l'avis contient « Impossible de lancer ».
- [ ] **Step 4:** `cargo test --locked` → échec de compilation (`Request::Uninstall`).
- [ ] **Step 5: Implémenter**
  - `blocked` : l'ordre devient liste illisible (sauf `Uninstall`), travail en cours, Android absent (sauf `Setup` et `Uninstall`), Riot Mobile ouvert.
  - `jobs::launch(Uninstall)` : aucun argument, pas d'entrée, pas de console (cas ajouté à `launcher_jobs_test.rs`).
  - `App::start` : pour `Uninstall`, le programme est `paths.uninstaller()`, sans `RIOTDROID_TRAVAIL` et sans attendre le verrou, puisque ce n'est pas `riotdroid.exe`. Lancé : `closing = true`.
  - `App::tick` : rend vrai dès que `closing` est vrai, avant la pause `REFRESH`, et aussi juste après `follow_queue`, donc avant `follow_preload`.
  - `view::settings_menu` : sous les deux cases, un séparateur, puis le bouton passé par `gated`, si `model.installed`.
- [ ] **Step 6:** `cargo test --locked` → PASS ; les deux `clippy` et `cargo fmt --check` sans rien signaler.
- [ ] **Step 7: README.** « Réglages » : la nouvelle ligne. « Désinstallation » : troisième chemin, et ce que fait le clic.
- [ ] **Step 8: Commit** « Fenêtre des comptes : désinstaller RiotDroid », puis pousser. Attendre « Vérifier » vert sur GitHub (Windows, Linux, Wine).

### Livraison

- [ ] Construire `RiotDroid-Installateur.exe` depuis `dev` et le donner à NickNqck : aucune version n'est publiée, donc rien ne se met à jour tout seul. Ses comptes `Test` et `Test2` sont gardés.
- [ ] Lui faire vérifier sous Windows : la case, « RiotDroid » du bureau, le menu Démarrer, puis « Désinstaller RiotDroid… » avec la réponse « Non » et une réinstallation qui retrouve ses comptes.
- [ ] Relire `RiotDroid.lnk` sur son bureau : il vise `riotdroidw.exe`.
- [ ] Mettre à jour la fiche `Dev/RiotDroid/RiotDroid.md` du coffre Obsidian.
