use riotdroid::obs_files::*;

#[test]
fn collection_is_valid_json_with_our_scene() {
    let v: serde_json::Value = serde_json::from_str(&collection_json()).unwrap();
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
    write_riotdroid_files(&obs).unwrap();
    let json = obs.join("basic").join("scenes").join("RiotDroid.json");
    let ini = obs
        .join("basic")
        .join("profiles")
        .join("RiotDroid")
        .join("basic.ini");
    assert_eq!(std::fs::read_to_string(json).unwrap(), collection_json());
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
    let global = tmp.path().join("global.ini");
    std::fs::write(&global, "[Basic]\r\nProfile=Stream\r\n").unwrap();
    let choices = snapshot_user_choice(tmp.path());
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].file, global);
    assert!(choices[0]
        .values
        .contains(&("Profile".to_string(), Some("Stream".to_string()))));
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
