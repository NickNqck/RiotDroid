//! Banc d'essai : recherche des applis inutiles, copie de l'appareil, reprise.

use riotdroid::bench::*;
use riotdroid::config::Config;
use std::cell::Cell;

fn names(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("com.example.app{i:02}")).collect()
}

#[test]
fn nothing_needed_takes_one_try() {
    let all = names(32);
    let calls = Cell::new(0);
    let kept = needed(&all, &mut |_| {
        calls.set(calls.get() + 1);
        Ok(true)
    })
    .unwrap();
    assert!(kept.is_empty());
    assert_eq!(calls.get(), 1);
}

#[test]
fn needed_apps_are_found() {
    let all = names(32);
    let a = all[3].clone();
    let b = all[27].clone();
    let calls = Cell::new(0);
    let kept = needed(&all, &mut |off| {
        calls.set(calls.get() + 1);
        Ok(!off.contains(&a) && !off.contains(&b))
    })
    .unwrap();
    assert_eq!(kept, vec![a, b]);
    assert!(calls.get() <= 25, "{} essais", calls.get());
}

#[test]
fn apps_that_replace_each_other_keep_one() {
    let all = vec!["com.example.a".to_string(), "com.example.b".to_string()];
    let kept = needed(&all, &mut |off| {
        Ok(!(off.contains(&all[0]) && off.contains(&all[1])))
    })
    .unwrap();
    assert_eq!(kept.len(), 1, "{kept:?}");
}

#[test]
fn protected_and_riot_are_never_candidates() {
    let pm = "package:android\npackage:com.android.systemui\npackage:com.android.chrome\n\
              package:com.android.chrome.extra\npackage:com.google.android.gms\n\
              package:com.riotgames.mobile.leagueconnect\npackage:com.example.game\n";
    assert_eq!(candidates(pm), vec!["com.example.game".to_string()]);
    assert!(protected("com.google.android.gms.update"));
    assert!(!protected("com.android.chromecast"));
}

/// Un appareil factice : `riotdroid.ini` et son dossier `avd/riotdroid.avd`.
fn fake_device(root: &std::path::Path) -> Config {
    let cfg = Config {
        sdk_dir: root.join("sdk"),
        ..Config::default()
    };
    let home = riotdroid::avd::avd_home(&cfg);
    let dir = riotdroid::avd::avd_dir(&cfg);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        home.join("riotdroid.ini"),
        format!(
            "avd.ini.encoding=UTF-8\npath={}\npath.rel=avd/riotdroid.avd\n",
            dir.display()
        ),
    )
    .unwrap();
    std::fs::write(dir.join("config.ini"), "AvdId=riotdroid\nhw.ramSize=4096\n").unwrap();
    std::fs::write(dir.join("userdata-qemu.img"), b"donnees").unwrap();
    cfg
}

fn real_files(cfg: &Config) -> Vec<(String, Vec<u8>)> {
    let home = riotdroid::avd::avd_home(cfg);
    let dir = riotdroid::avd::avd_dir(cfg);
    let mut out = Vec::new();
    for p in [
        home.join("riotdroid.ini"),
        dir.join("config.ini"),
        dir.join("userdata-qemu.img"),
    ] {
        out.push((p.display().to_string(), std::fs::read(&p).unwrap()));
    }
    out
}

#[test]
fn the_real_device_is_never_touched() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = fake_device(dir.path());
    let before = real_files(&cfg);
    let copy = copy_device(&cfg).unwrap();
    assert_eq!(copy.avd_name, "riotdroid-banc");
    assert_eq!(real_files(&cfg), before, "après la copie");
    // Une erreur en plein essai ne touche pas l'appareil d'origine.
    let all = names(4);
    let failed = needed(&all, &mut |_| anyhow::bail!("adb a coupé"));
    assert!(failed.is_err());
    assert_eq!(real_files(&cfg), before, "après une erreur");
    remove_copy(&cfg).unwrap();
    assert_eq!(real_files(&cfg), before, "après nettoyage");
}

#[test]
fn bench_refuses_while_riotdroid_is_open() {
    assert!(ensure_closed(true).is_err());
    assert!(ensure_closed(false).is_ok());
}

#[test]
fn progress_survives_an_interruption() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("banc.csv");
    let list = vec!["com.example.a".to_string(), "com.example.b".to_string()];
    let calls = Cell::new(0);
    let mut first = Journal::open(&path).unwrap();
    assert!(first
        .check(&list, &mut |_| {
            calls.set(calls.get() + 1);
            Ok(true)
        })
        .unwrap());
    // Nouvelle session après une interruption : le résultat est repris, pas refait.
    let mut again = Journal::open(&path).unwrap();
    assert!(again
        .check(&list, &mut |_| {
            calls.set(calls.get() + 1);
            Ok(false)
        })
        .unwrap());
    assert_eq!(calls.get(), 1);
}

#[test]
fn median_of_five() {
    assert_eq!(median(vec![50, 10, 40, 20, 30]), Some(30));
    assert_eq!(median(vec![]), None);
}

#[test]
fn app_state_is_read_from_the_log() {
    assert_eq!(app_ready("I/Foundation is now running"), Some(true));
    assert_eq!(
        app_ready("E/AndroidRuntime: FATAL EXCEPTION com.riotgames.mobile.leagueconnect"),
        Some(false)
    );
    assert_eq!(app_ready("rien d'utile"), None);
}
