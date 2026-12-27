//! Les ressources de `recif.exe` : son manifeste (DPI par écran `PerMonitorV2`, contrôles
//! communs v6), son icône (ressource 1, dessinée par `outils/icone`, reprise par les
//! fenêtres) et sa version, celle du paquet. L'interface Slint est compilée par son propre
//! paquet, `recif-ui`.

fn main() {
    let manifeste = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("recif.exe.manifest");
    println!("cargo:rerun-if-changed={}", manifeste.display());
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
        manifeste.display()
    );

    // Les DLL liées ne viennent que de System32 : une DLL déposée à côté de l'exe ne s'y glisse pas.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");

    // La carte de l'éditeur de liens, sur demande (`scripts/compiler.ps1 -Carte`).
    println!("cargo:rerun-if-env-changed=RECIF_CARTE");
    if let Ok(carte) = std::env::var("RECIF_CARTE") {
        println!("cargo:rustc-link-arg-bins=/MAP:{carte}");
    }

    println!("cargo:rerun-if-changed=recif.ico");
    println!("cargo:rerun-if-changed=recif.rc");
    let version = ["MAJOR", "MINOR", "PATCH"].map(|n| {
        std::env::var(format!("CARGO_PKG_VERSION_{n}")).expect("cargo donne la version du paquet")
    });
    // De quel commit il vient, et s'il est compilé pour se publier : scripts/compiler.ps1 le dit, publication.ps1 le lit.
    for variable in ["RECIF_COMMIT", "RECIF_PUBLIE"] {
        println!("cargo:rerun-if-env-changed={variable}");
    }
    let publiee = std::env::var_os("RECIF_PUBLIE").is_some();
    let mut fabrication = String::from(if publiee { "publiee" } else { "locale" });
    if let Ok(commit) = std::env::var("RECIF_COMMIT") {
        assert!(
            commit.len() == 40 && commit.bytes().all(|o| o.is_ascii_hexdigit()),
            "RECIF_COMMIT n'est pas un commit"
        );
        fabrication = format!("{fabrication}_{commit}");
    }
    let macros = [
        format!("FABRICATION={fabrication}"),
        format!("VERSION_MAJEURE={}", version[0]),
        format!("VERSION_MINEURE={}", version[1]),
        format!("VERSION_CORRECTIF={}", version[2]),
    ];
    embed_resource::compile("recif.rc", &macros)
        .manifest_optional()
        .expect("compilation de recif.rc");
}
