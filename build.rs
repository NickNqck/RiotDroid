// Origine du fichier proto/emulator_controller.proto : copie, sans modification, de
// https://github.com/aosp-mirror/platform_external_qemu (branche emu-master-dev),
// android/android-grpc/services/emulator-controller/proto/emulator_controller.proto
// (licence Apache 2.0, en-tête conservé). Seul le client gRPC est généré.

fn main() {
    // Icône et version des deux exe : seulement pour la cible Windows (aucun compilateur
    // de ressources n'est requis ailleurs).
    println!("cargo:rerun-if-changed=assets/riotdroid.rc");
    println!("cargo:rerun-if-changed=assets/riotdroidw.rc");
    println!("cargo:rerun-if-changed=assets/riotdroid.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // La version vient de Cargo.toml, pour que l'exe ne puisse pas en afficher une autre.
        let version = |nom: &str| std::env::var(nom).expect("version fournie par Cargo");
        // windres (cible gnu) repasse par un interpréteur de commandes, qui mange les
        // guillemets non protégés ; rc.exe (cible msvc) les reçoit tels quels.
        let guillemet = if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
            "\\\""
        } else {
            "\""
        };
        let versions = [
            format!("RD_MAJEUR={}", version("CARGO_PKG_VERSION_MAJOR")),
            format!("RD_MINEUR={}", version("CARGO_PKG_VERSION_MINOR")),
            format!("RD_CORRECTIF={}", version("CARGO_PKG_VERSION_PATCH")),
            format!(
                "RD_VERSION={guillemet}{}{guillemet}",
                version("CARGO_PKG_VERSION")
            ),
        ];
        for programme in ["riotdroid", "riotdroidw"] {
            let mut macros = versions.to_vec();
            macros.push(format!("RD_FICHIER={guillemet}{programme}.exe{guillemet}"));
            embed_resource::compile_for(format!("assets/{programme}.rc"), [programme], &macros)
                .manifest_optional()
                .expect("ressources de l'exe (icône et version)");
        }
    }
    let protoc = protoc_bin_vendored::protoc_bin_path().expect("protoc embarqué introuvable");
    std::env::set_var("PROTOC", protoc);
    let include = protoc_bin_vendored::include_path().expect("includes protobuf introuvables");
    println!("cargo:rerun-if-changed=proto/emulator_controller.proto");
    tonic_build::configure()
        .build_server(false)
        .compile_protos(
            &["proto/emulator_controller.proto"],
            &["proto", include.to_str().expect("chemin UTF-8")],
        )
        .expect("compilation du proto de l'émulateur");
}
