//! Raccourcis RiotDroid sur le bureau Windows, créés par PowerShell (`WScript.Shell`) :
//! `RiotDroid.lnk` (menu des comptes) et `RiotDroid - <nom>.lnk` (un par compte).

use crate::accounts::validate_name;
use crate::runner::CommandRunner;
use anyhow::{anyhow, bail};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub const EXE_ENV: &str = "RIOTDROID_EXE";
/// Variable d'environnement qui porte le nom du compte au script PowerShell.
pub const ACCOUNT_ENV: &str = "RIOTDROID_ACCOUNT";

/// La fenêtre des comptes, posée à côté de `riotdroid.exe`.
pub const WINDOW_PROGRAM: &str = "riotdroidw.exe";

pub const SHORTCUT_NAME: &str = "RiotDroid.lnk";

/// Script PowerShell du raccourci du menu : le chemin de l'exe arrive par la variable
/// d'environnement `RIOTDROID_EXE` (avec `-Command`, les arguments qui suivent seraient
/// concaténés au texte de la commande ; le chemin n'est donc jamais ni dans le script
/// ni dans argv). Écrit le chemin du `.lnk` sur stdout.
pub const SHORTCUT_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
$desktop = [Environment]::GetFolderPath('Desktop')
$lnk = Join-Path $desktop 'RiotDroid.lnk'
$shell = New-Object -ComObject WScript.Shell
$s = $shell.CreateShortcut($lnk)
$s.TargetPath = $env:RIOTDROID_EXE
$s.WorkingDirectory = Split-Path $env:RIOTDROID_EXE
$s.IconLocation = "$($env:RIOTDROID_EXE),0"
$s.Description = "RiotDroid — Riot Mobile sur le PC"
$s.Save()
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Write-Output $lnk"#;

/// Script du raccourci d'un compte : comme `SHORTCUT_SCRIPT`, le nom du compte
/// arrivant par `RIOTDROID_ACCOUNT` (jamais collé dans le script).
pub const ACCOUNT_SHORTCUT_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
$desktop = [Environment]::GetFolderPath('Desktop')
$lnk = Join-Path $desktop ('RiotDroid - ' + $env:RIOTDROID_ACCOUNT + '.lnk')
$shell = New-Object -ComObject WScript.Shell
$s = $shell.CreateShortcut($lnk)
$s.TargetPath = $env:RIOTDROID_EXE
$s.Arguments = '--compte "' + $env:RIOTDROID_ACCOUNT + '"'
$s.WorkingDirectory = Split-Path $env:RIOTDROID_EXE
$s.IconLocation = "$($env:RIOTDROID_EXE),0"
$s.Description = 'RiotDroid — ' + $env:RIOTDROID_ACCOUNT
$s.Save()
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Write-Output $lnk"#;

/// Script qui supprime le raccourci d'un compte (nom par `RIOTDROID_ACCOUNT`) ;
/// un raccourci déjà absent n'est pas une erreur.
pub const REMOVE_SHORTCUT_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
$desktop = [Environment]::GetFolderPath('Desktop')
$lnk = Join-Path $desktop ('RiotDroid - ' + $env:RIOTDROID_ACCOUNT + '.lnk')
if (Test-Path -LiteralPath $lnk) { Remove-Item -LiteralPath $lnk -Force }"#;

/// Script qui écrit les noms des comptes ayant un raccourci sur le bureau, un par
/// ligne (12 = longueur de « RiotDroid - »).
pub const LIST_SHORTCUTS_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
$desktop = [Environment]::GetFolderPath('Desktop')
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Get-ChildItem -LiteralPath $desktop -Filter 'RiotDroid - *.lnk' -File |
    Where-Object { $_.Extension -eq '.lnk' } |
    ForEach-Object { Write-Output $_.BaseName.Substring(12) }"#;

/// Script qui supprime le raccourci du menu ; déjà absent, pas une erreur.
pub const REMOVE_MENU_SHORTCUT_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
$desktop = [Environment]::GetFolderPath('Desktop')
$lnk = Join-Path $desktop 'RiotDroid.lnk'
if (Test-Path -LiteralPath $lnk) { Remove-Item -LiteralPath $lnk -Force }"#;

/// Nom du fichier du raccourci : `RiotDroid.lnk` ou `RiotDroid - <nom>.lnk`.
pub fn shortcut_name(account: Option<&str>) -> String {
    match account {
        None => SHORTCUT_NAME.to_string(),
        Some(name) => format!("RiotDroid - {name}.lnk"),
    }
}

pub(crate) fn powershell(
    r: &dyn CommandRunner,
    script: &str,
    env: &[(&str, &OsStr)],
) -> anyhow::Result<crate::runner::Output> {
    let args: [&OsStr; 5] = [
        OsStr::new("-NoProfile"),
        OsStr::new("-ExecutionPolicy"),
        OsStr::new("Bypass"),
        OsStr::new("-Command"),
        OsStr::new(script),
    ];
    r.run(Path::new("powershell"), &args, env)
}

pub(crate) fn detail(o: &crate::runner::Output) -> &str {
    if o.stderr.trim().is_empty() {
        o.stdout.trim()
    } else {
        o.stderr.trim()
    }
}

/// Le programme qu'un raccourci ouvre : `riotdroidw.exe`, sans terminal, s'il est
/// à côté de `exe` ; sinon `exe`.
pub fn window_program(exe: &Path) -> PathBuf {
    let window = exe.with_file_name(WINDOW_PROGRAM);
    if window.is_file() {
        window
    } else {
        exe.to_path_buf()
    }
}

/// Crée (ou remplace) le raccourci du menu (`account` = `None`) ou d'un compte
/// sur le bureau réel et renvoie son chemin. Il ouvre `window_program(exe)`.
pub fn create_shortcut(
    r: &dyn CommandRunner,
    exe: &Path,
    account: Option<&str>,
) -> anyhow::Result<PathBuf> {
    let exe = window_program(exe);
    let o = match account {
        None => powershell(r, SHORTCUT_SCRIPT, &[(EXE_ENV, exe.as_os_str())])?,
        Some(name) => {
            validate_name(name)?;
            powershell(
                r,
                ACCOUNT_SHORTCUT_SCRIPT,
                &[(EXE_ENV, exe.as_os_str()), (ACCOUNT_ENV, OsStr::new(name))],
            )?
        }
    };
    if o.status != 0 {
        bail!(
            "Impossible de créer le raccourci sur le bureau : {}",
            detail(&o)
        );
    }
    let path = o.stdout.trim();
    if path.is_empty() {
        return Err(anyhow!(
            "Impossible de créer le raccourci sur le bureau : PowerShell n'a renvoyé aucun chemin"
        ));
    }
    Ok(PathBuf::from(path))
}

/// Supprime `RiotDroid - <nom>.lnk` du bureau réel ; absent = Ok.
pub fn remove_shortcut(r: &dyn CommandRunner, account: &str) -> anyhow::Result<()> {
    validate_name(account)?;
    let o = powershell(
        r,
        REMOVE_SHORTCUT_SCRIPT,
        &[(ACCOUNT_ENV, OsStr::new(account))],
    )?;
    if o.status != 0 {
        bail!(
            "Impossible de supprimer le raccourci du bureau : {}",
            detail(&o)
        );
    }
    Ok(())
}

/// Noms des comptes qui ont un « RiotDroid - <nom>.lnk » sur le bureau réel.
pub fn account_shortcuts(r: &dyn CommandRunner) -> anyhow::Result<Vec<String>> {
    let o = powershell(r, LIST_SHORTCUTS_SCRIPT, &[])?;
    if o.status != 0 {
        bail!(
            "Impossible de lister les raccourcis du bureau : {}",
            detail(&o)
        );
    }
    Ok(o.stdout
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        // Un nom qui n'est pas un nom de compte n'est pas un raccourci de RiotDroid.
        .filter(|name| validate_name(name).is_ok())
        .map(str::to_string)
        .collect())
}

/// Supprime `RiotDroid.lnk` du bureau réel ; absent = Ok.
pub fn remove_menu_shortcut(r: &dyn CommandRunner) -> anyhow::Result<()> {
    let o = powershell(r, REMOVE_MENU_SHORTCUT_SCRIPT, &[])?;
    if o.status != 0 {
        bail!(
            "Impossible de supprimer le raccourci du bureau : {}",
            detail(&o)
        );
    }
    Ok(())
}
