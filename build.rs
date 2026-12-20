// Origine du fichier proto/emulator_controller.proto : copie, sans modification, de
// https://github.com/aosp-mirror/platform_external_qemu (branche emu-master-dev),
// android/android-grpc/services/emulator-controller/proto/emulator_controller.proto
// (licence Apache 2.0, en-tête conservé). Seul le client gRPC est généré.

fn main() {
    // Icône de l'exe : seulement pour la cible Windows (aucun compilateur de
    // ressources n'est requis ailleurs).
    println!("cargo:rerun-if-changed=assets/riotdroid.rc");
    println!("cargo:rerun-if-changed=assets/riotdroid.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/riotdroid.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("ressource d'icône");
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
