//! Les ressources de la porte : l'icône de Récif, que montre son entrée au clic droit, sa version, et le manifeste
//! de `recif.exe` (une boîte nette sur tout écran).

fn main() {
    let app = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../app");
    let manifeste = app.join("recif.exe.manifest");
    println!("cargo:rerun-if-changed={}", manifeste.display());
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
        manifeste.display()
    );

    // Les DLL liées ne viennent que de System32 : une DLL déposée à côté de l'exe ne s'y glisse pas.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");

    println!("cargo:rerun-if-changed={}", app.join("recif.ico").display());
    println!("cargo:rerun-if-changed=porte.rc");
    let version = ["MAJOR", "MINOR", "PATCH"].map(|n| {
        std::env::var(format!("CARGO_PKG_VERSION_{n}")).expect("cargo donne la version du paquet")
    });
    let macros = [
        format!("VERSION_MAJEURE={}", version[0]),
        format!("VERSION_MINEURE={}", version[1]),
        format!("VERSION_CORRECTIF={}", version[2]),
    ];
    embed_resource::compile("porte.rc", &macros)
        .manifest_optional()
        .expect("compilation de porte.rc");
}
