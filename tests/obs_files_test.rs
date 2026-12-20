use riotdroid::obs_files::*;
use riotdroid::runner::{FakeRunner, Output};

fn out(status: i32, stdout: &str) -> Output {
    Output {
        status,
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

#[test]
fn collection_is_valid_json_with_our_scene() {
    let v: serde_json::Value = serde_json::from_str(&collection_json(None)).unwrap();
    assert_eq!(v["name"], COLLECTION);
    assert_eq!(v["current_scene"], SCENE);
    assert_eq!(v["current_program_scene"], SCENE);
    assert_eq!(v["scene_order"][0]["name"], SCENE);
    assert!(v.get("virtual-camera").is_none());
    let sources = v["sources"].as_array().unwrap();
    let screen = sources
        .iter()
        .find(|s| s["id"] == "monitor_capture")
        .unwrap();
    assert_eq!(screen["name"], SCREEN_INPUT);
    assert_eq!(screen["settings"], serde_json::json!({}));
    let scene = sources.iter().find(|s| s["id"] == "scene").unwrap();
    assert_eq!(scene["name"], SCENE);
    let item = &scene["settings"]["items"][0];
    assert_eq!(item["name"], SCREEN_INPUT);
    assert_eq!(item["visible"], true);
    assert_eq!(item["bounds_type"], 2);
    assert_eq!(item["bounds"]["x"], 1920.0);
    assert_eq!(item["bounds"]["y"], 1080.0);
}

#[test]
fn profile_has_video_settings() {
    let p = profile_ini();
    for needle in [
        "[General]\r\n",
        "Name=RiotDroid\r\n",
        "[Video]\r\n",
        "BaseCX=1920\r\n",
        "BaseCY=1080\r\n",
        "OutputCX=1280\r\n",
        "OutputCY=720\r\n",
        "FPSType=0\r\n",
        "FPSCommon=30\r\n",
    ] {
        assert!(p.contains(needle), "{needle:?} absent de {p:?}");
    }
    assert!(!p.replace("\r\n", "").contains('\n'));
}

#[test]
fn files_land_in_basic_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let obs = tmp.path().join("Données é").join("obs-studio");
    write_riotdroid_files(&obs, Some("\\\\.\\DISPLAY1")).unwrap();
    let json = obs.join("basic").join("scenes").join("RiotDroid.json");
    let ini = obs
        .join("basic")
        .join("profiles")
        .join("RiotDroid")
        .join("basic.ini");
    assert_eq!(
        std::fs::read_to_string(json).unwrap(),
        collection_json(Some("\\\\.\\DISPLAY1"))
    );
    assert_eq!(std::fs::read_to_string(ini).unwrap(), profile_ini());
}

#[test]
fn restore_puts_back_user_collection() {
    let before = "[General]\r\nX=1\r\n[Basic]\r\nProfile=Stream\r\nSceneCollection=Mes scènes\r\n";
    let saved = read_basic_keys(before, &BASIC_KEYS);
    let after_obs = "[General]\r\nX=1\r\n[Basic]\r\nProfile=RiotDroid\r\nSceneCollection=RiotDroid\r\nProfileDir=RiotDroid\r\n";
    assert_eq!(restore_basic_keys(after_obs, &saved), before);
}

#[test]
fn read_reports_absent_keys() {
    let saved = read_basic_keys(
        "[Basic]\nProfile=Stream\n[Other]\nProfileDir=X\n",
        &BASIC_KEYS,
    );
    assert_eq!(
        saved,
        vec![
            ("SceneCollection".to_string(), None),
            ("SceneCollectionFile".to_string(), None),
            ("Profile".to_string(), Some("Stream".to_string())),
            ("ProfileDir".to_string(), None),
        ]
    );
}

#[test]
fn lf_files_stay_lf() {
    let before = "[Basic]\nProfile=Stream\nProfileDir=Stream\n[Video]\nProfile=keep\n";
    let saved = read_basic_keys(before, &BASIC_KEYS);
    let after_obs =
        "[Basic]\nProfile=RiotDroid\nSceneCollection=RiotDroid\n[Video]\nProfile=keep\n";
    let restored = restore_basic_keys(after_obs, &saved);
    assert!(!restored.contains('\r'));
    // ProfileDir manquait : ajouté à la fin de [Basic], avant [Video].
    assert_eq!(
        restored,
        "[Basic]\nProfile=Stream\nProfileDir=Stream\n[Video]\nProfile=keep\n"
    );
}

#[test]
fn no_basic_section_is_untouched() {
    let text = "[General]\r\nProfile=RiotDroid\r\nLast=1";
    let saved = vec![("Profile".to_string(), None)];
    assert_eq!(restore_basic_keys(text, &saved), text);
}

#[test]
fn snapshot_skips_missing_files() {
    let tmp = tempfile::tempdir().unwrap();
    let user = tmp.path().join("user.ini");
    std::fs::write(&user, "[Basic]\r\nProfile=Stream\r\n").unwrap();
    let choices = snapshot_user_choice(tmp.path());
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].file, user);
    assert!(choices[0]
        .values
        .contains(&("Profile".to_string(), Some("Stream".to_string()))));
}

#[test]
fn global_only_is_also_noted_for_future_user_ini() {
    let tmp = tempfile::tempdir().unwrap();
    let global = tmp.path().join("global.ini");
    let user = tmp.path().join("user.ini");
    let before = "[General]\r\nX=1\r\n[Basic]\r\nProfile=Stream\r\nSceneCollection=Mes scènes\r\n";
    std::fs::write(&global, before).unwrap();
    let choices = snapshot_user_choice(tmp.path());
    assert_eq!(choices.len(), 2);
    let for_user = choices.iter().find(|c| c.file == user).unwrap();
    let for_global = choices.iter().find(|c| c.file == global).unwrap();
    assert_eq!(for_user.values, for_global.values);
    assert!(for_user
        .values
        .contains(&("Profile".to_string(), Some("Stream".to_string()))));
    // OBS ≥ 31 copie global.ini vers user.ini, puis y note les choix RiotDroid.
    std::fs::write(
        &user,
        "[General]\r\nX=1\r\n[Basic]\r\nProfile=RiotDroid\r\nSceneCollection=RiotDroid\r\nProfileDir=RiotDroid\r\n",
    )
    .unwrap();
    restore_user_choice(&choices);
    assert_eq!(std::fs::read_to_string(&user).unwrap(), before);
    assert_eq!(std::fs::read_to_string(&global).unwrap(), before);
}

#[test]
fn old_obs_without_user_ini_is_fine() {
    let tmp = tempfile::tempdir().unwrap();
    let global = tmp.path().join("global.ini");
    let before = "[Basic]\r\nProfile=Stream\r\n";
    std::fs::write(&global, before).unwrap();
    let choices = snapshot_user_choice(tmp.path());
    std::fs::write(&global, "[Basic]\r\nProfile=RiotDroid\r\n").unwrap();
    restore_user_choice(&choices);
    assert_eq!(std::fs::read_to_string(&global).unwrap(), before);
    assert!(!tmp.path().join("user.ini").exists());
}

#[test]
fn primary_monitor_id_takes_first_line() {
    let r = FakeRunner::new();
    r.expect(
        "powershell",
        &[],
        out(0, "\r\n\\\\.\\DISPLAY1  \r\nautre\r\n"),
    );
    assert_eq!(primary_monitor_id(&r), Some("\\\\.\\DISPLAY1".to_string()));
    let args: Vec<String> = r.calls()[0]
        .1
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args,
        [
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            MONITOR_SCRIPT
        ]
    );
    assert!(MONITOR_SCRIPT.contains("PrimaryScreen.DeviceName"));
}

#[test]
fn primary_monitor_id_empty_stdout_is_none() {
    let r = FakeRunner::new();
    r.expect("powershell", &[], out(0, " \r\n"));
    assert_eq!(primary_monitor_id(&r), None);
}

#[test]
fn primary_monitor_id_failure_is_none() {
    let r = FakeRunner::new();
    r.expect("powershell", &[], out(1, "\\\\.\\DISPLAY1\r\n"));
    assert_eq!(primary_monitor_id(&r), None);
    let unprogrammed = FakeRunner::new();
    assert_eq!(primary_monitor_id(&unprogrammed), None);
}

#[test]
fn collection_sets_monitor_id_only_when_known() {
    let with: serde_json::Value =
        serde_json::from_str(&collection_json(Some("\\\\.\\DISPLAY1"))).unwrap();
    let screen = with["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "monitor_capture")
        .unwrap()
        .clone();
    assert_eq!(screen["settings"]["monitor_id"], "\\\\.\\DISPLAY1");
    assert!(!collection_json(None).contains("monitor_id"));
}

#[test]
fn restore_user_choice_rewrites_file() {
    let tmp = tempfile::tempdir().unwrap();
    let user = tmp.path().join("user.ini");
    let before = "[Basic]\r\nSceneCollection=Mes scènes\r\n";
    std::fs::write(&user, before).unwrap();
    let choices = snapshot_user_choice(tmp.path());
    std::fs::write(
        &user,
        "[Basic]\r\nSceneCollection=RiotDroid\r\nProfile=RiotDroid\r\n",
    )
    .unwrap();
    restore_user_choice(&choices);
    assert_eq!(std::fs::read_to_string(&user).unwrap(), before);
}

#[test]
fn fresh_obs_without_config_gets_defaults_back() {
    let tmp = tempfile::tempdir().unwrap();
    let user = tmp.path().join("user.ini");
    let choices = snapshot_user_choice(tmp.path());
    assert_eq!(
        choices,
        vec![UserChoice {
            file: user.clone(),
            values: BASIC_KEYS.iter().map(|k| (k.to_string(), None)).collect(),
        }]
    );
    write_riotdroid_files(tmp.path(), None).unwrap();
    let scenes = tmp.path().join("basic/scenes/RiotDroid.json");
    let profile = tmp.path().join("basic/profiles/RiotDroid/basic.ini");
    let scenes_before = std::fs::read_to_string(&scenes).unwrap();
    let profile_before = std::fs::read_to_string(&profile).unwrap();
    // OBS ≥ 31 crée user.ini et y note les choix RiotDroid.
    std::fs::write(
        &user,
        "[General]\r\nX=1\r\n[Basic]\r\nSceneCollection=RiotDroid\r\nSceneCollectionFile=RiotDroid\r\nProfile=RiotDroid\r\nProfileDir=RiotDroid\r\nAutre=1\r\n",
    )
    .unwrap();
    restore_user_choice(&choices);
    let after = std::fs::read_to_string(&user).unwrap();
    assert_eq!(after, "[General]\r\nX=1\r\n[Basic]\r\nAutre=1\r\n");
    for key in BASIC_KEYS {
        assert!(!after.contains(&format!("{key}=")));
    }
    assert!(!tmp.path().join("global.ini").exists());
    assert_eq!(std::fs::read_to_string(&scenes).unwrap(), scenes_before);
    assert_eq!(std::fs::read_to_string(&profile).unwrap(), profile_before);
}

#[test]
fn fresh_obs_restore_without_user_ini_is_silent() {
    let tmp = tempfile::tempdir().unwrap();
    let choices = snapshot_user_choice(tmp.path());
    restore_user_choice(&choices);
    assert!(!tmp.path().join("user.ini").exists());
}
