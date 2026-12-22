//! Licence du projet et licences des programmes tiers.

fn lire(nom: &str) -> String {
    let chemin = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(nom);
    std::fs::read_to_string(&chemin)
        .unwrap_or_else(|e| panic!("{nom} illisible : {e}"))
        .replace("\r\n", "\n")
}

#[test]
fn license_is_mit() {
    let licence = lire("LICENSE");
    assert!(licence.starts_with("MIT License"));
    assert!(licence.contains("Copyright (c) 2026 NickNqck"));
    assert!(lire("Cargo.toml").contains("\nlicense = \"MIT\"\n"));
}

#[test]
fn third_parties_are_listed() {
    let tiers = lire("LICENCES-TIERCES.txt");
    for nom in [
        "winit",
        "tokio",
        "tonic",
        "reqwest",
        "emulator_controller.proto",
        "mingw-w64",
        "egui",
        "SIL OPEN FONT LICENSE",
        "UBUNTU FONT LICENCE",
        "Emil Ernerfeldt",
        "// Copyright 2015 The Chromium Authors",
        "accesskit-0.25.2/src/lib.rs, lignes 6 à 9",
        "Philip Degarmo and other contributors",
        "egui 0.38.1 (LICENSE-MIT",
        "accesskit 0.25.2 (LICENSE-MIT",
        "liées à riotdroid.exe et riotdroidw.exe",
    ] {
        assert!(tiers.contains(nom), "{nom} absent");
    }
    assert!(tiers.contains("emulator_controller.proto (Apache-2.0)"));
}
