//! Installation et retrait de la webcam « RiotDroid Camera » : la DLL et son
//! assistant, intégrés à `riotdroid.exe`, sont copiés dans
//! `%ProgramFiles%\RiotDroid` par un RiotDroid relancé en administrateur.

use crate::runner::CommandRunner;
use anyhow::{anyhow, bail, Context};
use std::ffi::OsStr;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

pub const DLL_NAME: &str = "RiotDroidCam.dll";
pub const HELPER_NAME: &str = "riotdroid-camera.exe";

const DLL_BYTES: &[u8] = include_bytes!("../native/camera/bin/RiotDroidCam.dll");
const HELPER_BYTES: &[u8] = include_bytes!("../native/camera/bin/riotdroid-camera.exe");
const FILES: [(&str, &[u8]); 2] = [(DLL_NAME, DLL_BYTES), (HELPER_NAME, HELPER_BYTES)];

/// Actions de la partie administrateur (`riotdroid camera <action> --eleve`).
pub const ACTION_INSTALL: &str = "installer";
pub const ACTION_UNINSTALL: &str = "desinstaller";

const REFUSED: &str = "Installation refusée ou impossible.";
const REFUSED_UNINSTALL: &str = "Retrait refusé ou impossible.";
const IN_USE: &str =
    "La caméra est encore utilisée : ferme RiotDroid, puis relance `riotdroid camera desinstaller`.";

/// Fichiers connus du dossier d'échange (`%ProgramData%\RiotDroid\camera`).
const IMAGE: &str = "image.bin";
const MARKER: &str = "ne-pas-supprimer";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallState {
    Missing,
    Outdated,
    Ready,
}

/// Dossiers système demandés à Windows, jamais lus dans l'environnement : un
/// utilisateur peut y redéfinir `ProgramFiles` ou `SystemRoot`, que le processus
/// administrateur reprendrait.
#[cfg(windows)]
mod system_dirs {
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);

    // Valeurs de `knownfolders.h`.
    const PROGRAM_FILES: Guid = Guid(
        0x905e_63b6,
        0xc1bf,
        0x494e,
        [0xb2, 0x9c, 0x65, 0xb7, 0x32, 0xd3, 0xd2, 0x1a],
    );
    const PROGRAM_DATA: Guid = Guid(
        0x62ab_5d82,
        0xfdc1,
        0x4dc3,
        [0xa9, 0xdd, 0x07, 0x0d, 0x1d, 0x49, 0x5d, 0x97],
    );

    #[link(name = "shell32")]
    extern "system" {
        fn SHGetKnownFolderPath(
            id: *const Guid,
            flags: u32,
            token: *mut c_void,
            path: *mut *mut u16,
        ) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(memory: *mut c_void);
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
    }

    fn known_folder(id: &Guid) -> Option<PathBuf> {
        let mut path: *mut u16 = std::ptr::null_mut();
        // SÛRETÉ : `id` et `path` sont valides pendant l'appel ; un jeton nul
        // désigne l'utilisateur courant.
        let result = unsafe { SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut path) };
        let folder = (result >= 0 && !path.is_null()).then(|| {
            // SÛRETÉ : en cas de succès, `path` est une chaîne terminée par un zéro.
            let wide = unsafe {
                let mut len = 0;
                while *path.add(len) != 0 {
                    len += 1;
                }
                std::slice::from_raw_parts(path, len)
            };
            PathBuf::from(OsString::from_wide(wide))
        });
        // SÛRETÉ : à libérer après succès comme après échec ; nul est accepté.
        unsafe { CoTaskMemFree(path.cast()) };
        folder
    }

    pub fn program_files() -> Option<PathBuf> {
        known_folder(&PROGRAM_FILES)
    }

    pub fn program_data() -> Option<PathBuf> {
        known_folder(&PROGRAM_DATA)
    }

    pub fn system32() -> Option<PathBuf> {
        let mut buffer = [0u16; 260];
        // SÛRETÉ : la taille donnée est celle du tampon.
        let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
        // Jamais de repli sur une recherche par nom : on est peut-être administrateur.
        Some(if len > 0 && len < buffer.len() {
            PathBuf::from(OsString::from_wide(&buffer[..len]))
        } else {
            PathBuf::from(r"C:\Windows\System32")
        })
    }
}

#[cfg(not(windows))]
mod system_dirs {
    use std::path::PathBuf;

    pub fn program_files() -> Option<PathBuf> {
        None
    }

    pub fn program_data() -> Option<PathBuf> {
        None
    }

    pub fn system32() -> Option<PathBuf> {
        None
    }
}

/// `%ProgramFiles%\RiotDroid` ; `None` hors de Windows.
pub fn install_dir() -> Option<PathBuf> {
    system_dirs::program_files().map(|p| p.join("RiotDroid"))
}

/// `%ProgramData%` ; `None` hors de Windows.
pub fn program_data() -> Option<PathBuf> {
    system_dirs::program_data()
}

/// Dossier `System32`, demandé à Windows ; `None` hors de Windows.
pub(crate) fn system32() -> Option<PathBuf> {
    system_dirs::system32()
}

/// Chemin d'un outil de `System32`, pour ne pas lancer en administrateur un
/// programme de même nom trouvé ailleurs ; `name` seul hors de Windows.
pub(crate) fn system_program(system32: Option<PathBuf>, folder: &[&str], name: &str) -> PathBuf {
    match system32 {
        Some(mut path) => {
            path.extend(folder);
            path.push(format!("{name}.exe"));
            path
        }
        None => PathBuf::from(name),
    }
}

fn regsvr32(r: &dyn CommandRunner, options: &[&str], dll: &Path) -> anyhow::Result<()> {
    let program = system_program(system_dirs::system32(), &[], "regsvr32");
    let mut args: Vec<&OsStr> = options.iter().map(OsStr::new).collect();
    args.push(dll.as_os_str());
    let out = r.run(&program, &args, &[])?;
    if out.status != 0 {
        bail!("regsvr32 a échoué (code {}).", out.status);
    }
    Ok(())
}

/// État de l'installation, en comparant les fichiers aux octets intégrés. Sans
/// la DLL, la webcam n'est pas installée.
pub fn state(dir: &Path) -> InstallState {
    if !dir.join(DLL_NAME).exists() {
        return InstallState::Missing;
    }
    let same = |(name, bytes): &(&str, &[u8])| {
        std::fs::read(dir.join(name)).is_ok_and(|content| content == *bytes)
    };
    if FILES.iter().all(same) {
        InstallState::Ready
    } else {
        InstallState::Outdated
    }
}

/// Renomme `path` en « <nom>.old », « <nom>.2.old »… : permis même pour une DLL
/// chargée par Windows, qu'on ne peut ni écraser ni supprimer.
fn set_aside(path: &Path) -> anyhow::Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| anyhow!("Nom de fichier absent : {}", path.display()))?
        .to_string_lossy()
        .into_owned();
    for i in 1..100 {
        let old = path.with_file_name(if i == 1 {
            format!("{name}.old")
        } else {
            format!("{name}.{i}.old")
        });
        if old.exists() && std::fs::remove_file(&old).is_err() {
            continue;
        }
        std::fs::rename(path, &old)
            .with_context(|| format!("Impossible de renommer {}", path.display()))?;
        return Ok(old);
    }
    bail!("Trop d'anciens fichiers à côté de {}", path.display())
}

/// Écrit `bytes` en entier, ou retire le fichier : un fichier partiel ne se
/// laisserait ni enregistrer ni désenregistrer.
fn write_whole(
    path: &Path,
    bytes: &[u8],
    write: &dyn Fn(&Path, &[u8]) -> io::Result<()>,
) -> anyhow::Result<()> {
    let done = write(path, bytes);
    if done.is_err() {
        // L'erreur d'écriture compte plus que ce nettoyage.
        let _ = std::fs::remove_file(path);
    }
    done.with_context(|| format!("Impossible d'écrire {}", path.display()))
}

fn write_file(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    write_whole(path, bytes, &|p, b| std::fs::write(p, b))
}

/// Partie administrateur de l'installation : copie, dossier d'échange, puis
/// enregistrement de la DLL. En cas d'échec, la DLL est désenregistrée puis
/// retirée.
pub fn install_files(r: &dyn CommandRunner, dir: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)
        .with_context(|| format!("Impossible de créer {}", dir.display()))?;
    // La DLL en dernier : une copie interrompue ne laisse pas une DLL neuve non
    // enregistrée.
    for (name, bytes) in FILES.into_iter().rev() {
        let path = dir.join(name);
        if path.exists() {
            set_aside(&path)?;
        }
        write_file(&path, bytes)?;
    }
    let dll = dir.join(DLL_NAME);
    let done = prepare_folder(r, &dir.join(HELPER_NAME)).and_then(|()| {
        regsvr32(r, &["/s"], &dll).context("Enregistrement de la caméra impossible")
    });
    if done.is_err() {
        // L'erreur d'origine compte plus que ce nettoyage. La clé d'une
        // installation précédente ne doit pas survivre à la DLL.
        let _ = regsvr32(r, &["/s", "/u"], &dll);
        if std::fs::remove_file(&dll).is_err() {
            let _ = set_aside(&dll);
        }
    }
    done
}

/// Demande à l'assistant de créer le dossier d'échange et ses droits.
fn prepare_folder(r: &dyn CommandRunner, helper: &Path) -> anyhow::Result<()> {
    let out = r.run(helper, &[OsStr::new("--preparer-dossier")], &[])?;
    if out.status != 0 {
        let message = out.stdout.trim();
        bail!(
            "{} (code {})",
            message.strip_prefix("ERREUR ").unwrap_or(message),
            out.status
        );
    }
    Ok(())
}

/// Partie administrateur du retrait, avec le vrai `%ProgramData%`.
pub fn uninstall_files(r: &dyn CommandRunner, dir: &Path) -> anyhow::Result<()> {
    uninstall_files_with(r, dir, program_data().as_deref())
}

/// Comme `uninstall_files`, avec `%ProgramData%` fourni.
pub fn uninstall_files_with(
    r: &dyn CommandRunner,
    dir: &Path,
    program_data: Option<&Path>,
) -> anyhow::Result<()> {
    remove_all(
        r,
        dir,
        program_data,
        &|p| std::fs::remove_file(p),
        &delete_on_reboot,
    )
}

fn remove_all(
    r: &dyn CommandRunner,
    dir: &Path,
    program_data: Option<&Path>,
    remove: &dyn Fn(&Path) -> io::Result<()>,
    later: &dyn Fn(&Path),
) -> anyhow::Result<()> {
    // L'image d'abord : si la caméra est utilisée, rien d'autre n'est touché.
    let exchange = program_data.and_then(exchange_dir);
    if let Some(camera) = &exchange {
        remove_if_present(&camera.join(IMAGE)).context(IN_USE)?;
    }
    let dll = dir.join(DLL_NAME);
    // Même sans dossier (supprimé à la main), la clé peut rester.
    unregister(r, &dll, remove)?;
    for name in [DLL_NAME, HELPER_NAME] {
        let path = dir.join(name);
        if path.exists() && remove(&path).is_err() {
            // Le balayage des « .old » ci-dessous le programme au redémarrage.
            set_aside(&path)?;
        }
    }
    for old in old_files(dir) {
        if remove(&old).is_err() {
            later(&old);
        }
    }
    // Échoue tant qu'il reste un fichier : le dossier est alors gardé.
    if std::fs::remove_dir(dir).is_err() && pending_removal(dir) {
        later(dir);
    }
    if let (Some(camera), Some(data)) = (exchange, program_data) {
        // La marque en dernier : tant qu'elle est là, le dossier ne peut pas
        // être changé en lien.
        remove_if_present(&camera.join(MARKER))
            .with_context(|| format!("Impossible de vider {}", camera.display()))?;
        let _ = std::fs::remove_dir(&camera);
        let _ = std::fs::remove_dir(data.join("RiotDroid"));
    } else if let Some(data) = program_data {
        let root = data.join("RiotDroid");
        if is_real_dir(&root) {
            let _ = std::fs::remove_dir(&root);
        }
    }
    Ok(())
}

/// Désenregistre la webcam. Sans la DLL (supprimée à la main, ou mise à jour
/// ratée) la clé peut rester : la DLL intégrée est alors remise, avec son dossier
/// au besoin, le temps de le faire.
fn unregister(
    r: &dyn CommandRunner,
    dll: &Path,
    remove: &dyn Fn(&Path) -> io::Result<()>,
) -> anyhow::Result<()> {
    let restored = !dll.exists();
    let dir = dll.parent().filter(|d| !d.exists());
    if let Some(dir) = dir {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("Impossible de créer {}", dir.display()))?;
    }
    let done = if restored {
        write_file(dll, DLL_BYTES)
    } else {
        Ok(())
    }
    .and_then(|()| regsvr32(r, &["/s", "/u"], dll).context("Retrait de la caméra impossible"));
    if done.is_err() {
        if restored {
            let _ = remove(dll);
        }
        if let Some(dir) = dir {
            let _ = std::fs::remove_dir(dir);
        }
    }
    done
}

/// Vrai dossier, et non un lien ou une jonction (jamais suivis).
fn is_real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

/// Dossier d'échange, seulement si ni lui ni son parent ne sont des liens.
fn exchange_dir(program_data: &Path) -> Option<PathBuf> {
    let root = program_data.join("RiotDroid");
    let camera = root.join("camera");
    (is_real_dir(&root) && is_real_dir(&camera)).then_some(camera)
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Anciens fichiers (« <nom>.old », « <nom>.2.old »…) laissés dans `dir`.
fn old_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.ends_with(".old")
                && FILES
                    .iter()
                    .any(|(file, _)| name.starts_with(&format!("{file}.")))
        })
        .map(|entry| entry.path())
        .collect()
}

/// Vrai s'il reste d'anciens fichiers, encore chargés par Windows.
pub fn pending_removal(dir: &Path) -> bool {
    !old_files(dir).is_empty()
}

/// Demande à Windows de supprimer `path` au prochain démarrage (administrateur).
#[cfg(windows)]
fn delete_on_reboot(path: &Path) {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    const MOVEFILE_DELAY_UNTIL_REBOOT: u32 = 4;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SÛRETÉ : `wide` est terminé par un zéro et vit pendant tout l'appel.
    unsafe {
        MoveFileExW(wide.as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT);
    }
}

#[cfg(not(windows))]
fn delete_on_reboot(_path: &Path) {}

/// Relance `exe` en administrateur pour faire `action`. Le chemin passe par une
/// variable d'environnement, jamais dans le script.
pub fn elevate(r: &dyn CommandRunner, exe: &Path, action: &str) -> anyhow::Result<()> {
    if action != ACTION_INSTALL && action != ACTION_UNINSTALL {
        bail!("Action inconnue : {action}");
    }
    let script = format!(
        "$ErrorActionPreference='Stop'; $p = Start-Process -FilePath $env:RIOTDROID_EXE -ArgumentList 'camera','{action}','--eleve' -Verb RunAs -Wait -PassThru; exit $p.ExitCode"
    );
    let program = system_program(
        system_dirs::system32(),
        &["WindowsPowerShell", "v1.0"],
        "powershell",
    );
    let args = [
        OsStr::new("-NoProfile"),
        OsStr::new("-Command"),
        OsStr::new(&script),
    ];
    let out = r.run(&program, &args, &[("RIOTDROID_EXE", exe.as_os_str())])?;
    if out.status != 0 {
        bail!(
            "{}",
            if action == ACTION_INSTALL {
                REFUSED
            } else {
                REFUSED_UNINSTALL
            }
        );
    }
    Ok(())
}

/// Installe en administrateur, puis vérifie le résultat : PowerShell peut rendre
/// 0 quand la demande de droits est refusée.
pub fn request_install(r: &dyn CommandRunner, exe: &Path, dir: &Path) -> anyhow::Result<()> {
    elevate(r, exe, ACTION_INSTALL)?;
    if state(dir) != InstallState::Ready {
        bail!("{REFUSED}");
    }
    Ok(())
}

/// Retire en administrateur, puis vérifie qu'il ne reste ni DLL ni assistant.
pub fn request_uninstall(r: &dyn CommandRunner, exe: &Path, dir: &Path) -> anyhow::Result<()> {
    elevate(r, exe, ACTION_UNINSTALL)?;
    if dir.join(DLL_NAME).exists() || dir.join(HELPER_NAME).exists() {
        bail!("{REFUSED_UNINSTALL}");
    }
    Ok(())
}

/// Lignes à afficher après un retrait réussi.
pub fn uninstall_report(dir: &Path, program_data: Option<&Path>) -> Vec<String> {
    let kept = program_data
        .map(|data| data.join("RiotDroid"))
        .filter(|folder| folder.symlink_metadata().is_ok());
    let mut lines = vec![match kept {
        Some(folder) => format!(
            "Caméra RiotDroid retirée, mais le dossier « {} » a été gardé : il contient des fichiers que RiotDroid ne connaît pas.",
            folder.display()
        ),
        None => "Caméra RiotDroid retirée.".to_string(),
    }];
    if pending_removal(dir) {
        lines.push(
            "Des fichiers encore utilisés par Windows seront supprimés au prochain redémarrage."
                .to_string(),
        );
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::{FakeRunner, Output};

    #[test]
    fn loaded_dll_is_set_aside_instead_of_failing() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(tmp.path().join(DLL_NAME), DLL_BYTES).unwrap();
        std::fs::write(tmp.path().join(HELPER_NAME), HELPER_BYTES).unwrap();
        let r = FakeRunner::new();
        r.expect(
            "regsvr32",
            &[],
            Output {
                status: 0,
                stdout: String::new(),
                stderr: String::new(),
            },
        );
        // Comme Windows : la DLL chargée ne se supprime pas, sous aucun nom.
        let remove = |p: &Path| {
            if p.to_string_lossy().contains(DLL_NAME) {
                Err(io::Error::from(ErrorKind::PermissionDenied))
            } else {
                std::fs::remove_file(p)
            }
        };
        // Rien n'est vraiment programmé au redémarrage de la machine de test.
        let later = std::cell::RefCell::new(Vec::new());
        let note = |p: &Path| later.borrow_mut().push(p.to_path_buf());
        remove_all(&r, tmp.path(), None, &remove, &note).unwrap();
        assert_eq!(
            *later.borrow(),
            [
                tmp.path().join(format!("{DLL_NAME}.old")),
                tmp.path().to_path_buf()
            ]
        );
        assert!(!tmp.path().join(DLL_NAME).exists());
        assert!(!tmp.path().join(HELPER_NAME).exists());
        assert!(pending_removal(tmp.path()));
        assert_eq!(state(tmp.path()), InstallState::Missing);
    }

    #[test]
    fn partial_write_is_removed() {
        let tmp = tempfile::TempDir::new().unwrap();
        let path = tmp.path().join(DLL_NAME);
        // Disque plein : une partie est écrite, puis l'écriture échoue.
        let full_disk = |p: &Path, bytes: &[u8]| {
            std::fs::write(p, &bytes[..10])?;
            Err(io::Error::from(ErrorKind::StorageFull))
        };
        assert!(write_whole(&path, DLL_BYTES, &full_disk).is_err());
        assert!(!path.exists());
    }

    /// Lecture seule : vérifie les appels à Windows et les identifiants.
    #[cfg(windows)]
    #[test]
    fn windows_gives_the_system_folders() {
        assert!(install_dir().unwrap().ends_with("Program Files/RiotDroid"));
        assert!(program_data().unwrap().ends_with("ProgramData"));
        let regsvr32 = system_program(system_dirs::system32(), &[], "regsvr32");
        assert!(regsvr32.is_absolute() && regsvr32.is_file(), "{regsvr32:?}");
    }

    #[test]
    fn system_tools_come_from_system32() {
        assert_eq!(
            system_program(Some("System32".into()), &[], "regsvr32"),
            Path::new("System32").join("regsvr32.exe")
        );
        assert_eq!(
            system_program(None, &["WindowsPowerShell", "v1.0"], "powershell"),
            PathBuf::from("powershell")
        );
    }
}
