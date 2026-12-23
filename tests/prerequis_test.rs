use riotdroid::config::Config;
use riotdroid::doctor::{PS_FIRMWARE, PS_HYPERVISOR};
use riotdroid::prerequis::*;
use riotdroid::runner::{FakeRunner, Output};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use tempfile::TempDir;

fn out(status: i32, stdout: &str) -> Output {
    Output {
        status,
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

fn cfg_in(dir: &std::path::Path) -> Config {
    Config {
        sdk_dir: dir.join("sdk"),
        ..Config::default()
    }
}

fn windows(r: &FakeRunner, firmware: &str, hypervisor: &str) {
    r.expect("powershell", &[PS_FIRMWARE], out(0, firmware));
    r.expect("powershell", &[PS_HYPERVISOR], out(0, hypervisor));
}

/// Réponse de la commande d'activation (le seul autre appel à PowerShell).
fn dism(r: &FakeRunner, code: i32) {
    r.expect("powershell", &["-Command"], out(code, ""));
}

fn dism_runs(r: &FakeRunner) -> usize {
    r.run_envs()
        .iter()
        .filter(|env| env.iter().any(|(k, _)| k == "RIOTDROID_DISM"))
        .count()
}

fn no_fetch(_: &Config) -> anyhow::Result<()> {
    panic!("Java ne doit pas être téléchargé");
}

fn never(q: &str) -> bool {
    panic!("aucune question attendue : {q}")
}

#[test]
fn java_is_fetched_only_when_missing() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    let r = FakeRunner::new();
    windows(&r, "True", "True");
    assert_eq!(
        prepare(&r, &cfg, true, &never, &no_fetch).unwrap(),
        Ready::Continue
    );
    let fetched = Cell::new(0);
    let fetch = |_: &Config| {
        fetched.set(fetched.get() + 1);
        Ok(())
    };
    assert_eq!(
        prepare(&r, &cfg, false, &never, &fetch).unwrap(),
        Ready::Continue
    );
    assert_eq!(fetched.get(), 1);
    let broken = |_: &Config| anyhow::bail!("réseau coupé");
    assert!(prepare(&r, &cfg, false, &never, &broken).is_err());
}

#[test]
fn hypervisor_is_enabled_with_consent() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    let r = FakeRunner::new();
    windows(&r, "True\r\n", "False\r\n");
    dism(&r, 3010);
    let asked = RefCell::new(Vec::new());
    let yes = |q: &str| {
        asked.borrow_mut().push(q.to_string());
        true
    };
    assert_eq!(
        prepare(&r, &cfg, true, &yes, &no_fetch).unwrap(),
        Ready::Reboot
    );
    assert_eq!(
        *asked.borrow(),
        ["La « Plateforme d'hyperviseur Windows » est nécessaire et désactivée. L'activer ? Windows demandera les droits administrateur. (o/N)"]
    );
    assert_eq!(dism_runs(&r), 1);
}

#[test]
fn installed_emulator_judges_the_hypervisor() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    let emulator = riotdroid::sdk::SdkPaths::new(&cfg.sdk_dir).emulator;
    std::fs::create_dir_all(emulator.parent().unwrap()).unwrap();
    std::fs::write(&emulator, "").unwrap();
    // Hyperviseur présent, mais WHPX inutilisable : la question est posée.
    let r = FakeRunner::new();
    r.expect(
        "emulator.exe",
        &["-accel-check"],
        out(1, "WHPX is not installed"),
    );
    windows(&r, "False", "True");
    dism(&r, 3010);
    assert_eq!(
        prepare(&r, &cfg, true, &|_| true, &no_fetch).unwrap(),
        Ready::Reboot
    );
    // WHPX utilisable : aucune question, même si Windows ne dit rien.
    let r = FakeRunner::new();
    r.expect("emulator.exe", &["-accel-check"], out(0, "usable"));
    windows(&r, "True", "False");
    assert_eq!(
        prepare(&r, &cfg, true, &never, &no_fetch).unwrap(),
        Ready::Continue
    );
}

#[test]
fn hypervisor_refusal_continues() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    let r = FakeRunner::new();
    windows(&r, "True", "False");
    dism(&r, 3010);
    assert_eq!(
        prepare(&r, &cfg, true, &|_| false, &no_fetch).unwrap(),
        Ready::Continue
    );
    assert_eq!(dism_runs(&r), 0);
}

#[test]
fn bios_off_does_not_offer_hypervisor() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    for (firmware, hypervisor) in [("False", "False"), ("", "False"), ("True", "")] {
        let r = FakeRunner::new();
        windows(&r, firmware, hypervisor);
        assert_eq!(
            prepare(&r, &cfg, true, &never, &no_fetch).unwrap(),
            Ready::Continue
        );
        assert_eq!(dism_runs(&r), 0);
    }
}

#[test]
fn dism_codes() {
    let run = |code: i32| {
        let r = FakeRunner::new();
        dism(&r, code);
        let result = enable_hypervisor(&r);
        (r, result)
    };
    assert_eq!(run(0).1.unwrap(), Ready::Continue);
    assert_eq!(run(3010).1.unwrap(), Ready::Reboot);
    assert_eq!(
        run(1223).1.unwrap_err().to_string(),
        "Activation refusée : relance RiotDroid et accepte la demande de Windows."
    );
    assert!(run(50).1.unwrap_err().to_string().contains("50"));
    // Le chemin de dism passe par l'environnement, pas par le script.
    let (r, _) = run(0);
    let (_, args) = r.calls().remove(0);
    let script = args.last().unwrap().to_string_lossy().into_owned();
    for part in [
        "$env:RIOTDROID_DISM",
        "-Verb RunAs -Wait -PassThru",
        "'/online','/enable-feature','/featurename:HypervisorPlatform','/all','/norestart'",
    ] {
        assert!(script.contains(part), "{script}");
    }
    assert!(r.run_envs()[0].iter().any(|(k, v)| k == "RIOTDROID_DISM"
        && std::path::Path::new(v).file_stem() == Some("dism".as_ref())));
}

#[test]
fn pick_folder_cases() {
    use riotdroid::prerequis::pick_folder;
    let pick = |status: i32, stdout: &str| {
        let r = FakeRunner::new();
        r.expect("powershell", &["-Command"], out(status, stdout));
        pick_folder(&r)
    };
    assert_eq!(
        pick(0, "D:\\Android\r\n").unwrap(),
        Some(PathBuf::from("D:\\Android"))
    );
    assert_eq!(pick(0, "\r\n").unwrap(), None);
    assert!(pick(1, "").is_err());
}

#[test]
fn pick_app_cases() {
    let pick = |status: i32, stdout: &str| {
        let r = FakeRunner::new();
        r.expect("powershell", &["-Command"], out(status, stdout));
        pick_app(&r)
    };
    assert_eq!(
        pick(0, "C:\\Users\\Zoé\\Téléchargements\\Riot Mobile.xapk\r\n").unwrap(),
        Some(PathBuf::from(
            "C:\\Users\\Zoé\\Téléchargements\\Riot Mobile.xapk"
        ))
    );
    assert_eq!(pick(0, "").unwrap(), None);
    assert_eq!(pick(0, "\r\n").unwrap(), None);
    assert!(pick(1, "").is_err());
}
