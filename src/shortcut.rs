//! Raccourci « RiotDroid » sur le bureau Windows, créé par PowerShell (`WScript.Shell`).

use crate::runner::CommandRunner;
use anyhow::{anyhow, bail};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub const EXE_ENV: &str = "RIOTDROID_EXE";

pub const SHORTCUT_NAME: &str = "RiotDroid.lnk";

/// Script PowerShell : le chemin de l'exe arrive par la variable d'environnement
/// `RIOTDROID_EXE` (avec `-Command`, les arguments qui suivent seraient concaténés au
/// texte de la commande ; le chemin n'est donc jamais ni dans le script ni dans argv). Écrit le chemin du `.lnk` sur stdout.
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

/// Crée (ou remplace) `RiotDroid.lnk` sur le bureau réel et renvoie son chemin.
pub fn create_shortcut(r: &dyn CommandRunner, exe: &Path) -> anyhow::Result<PathBuf> {
    let args: [&OsStr; 5] = [
        OsStr::new("-NoProfile"),
        OsStr::new("-ExecutionPolicy"),
        OsStr::new("Bypass"),
        OsStr::new("-Command"),
        OsStr::new(SHORTCUT_SCRIPT),
    ];
    let o = r.run(
        Path::new("powershell"),
        &args,
        &[(EXE_ENV, exe.as_os_str())],
    )?;
    if o.status != 0 {
        let detail = if o.stderr.trim().is_empty() {
            o.stdout.trim()
        } else {
            o.stderr.trim()
        };
        bail!("Impossible de créer le raccourci sur le bureau : {detail}");
    }
    let path = o.stdout.trim();
    if path.is_empty() {
        return Err(anyhow!(
            "Impossible de créer le raccourci sur le bureau : PowerShell n'a renvoyé aucun chemin"
        ));
    }
    Ok(PathBuf::from(path))
}
