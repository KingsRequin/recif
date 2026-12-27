//! `install.ps1` lit dans `recif.exe` le nom de sa DLL de lecture, pour ne garder que celles qui servent (R3009, R3073).

use std::fs;
use std::path::Path;

#[test]
fn l_exe_compile_nomme_sa_dll() {
    let exe = fs::read(env!("CARGO_BIN_EXE_recif")).unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/lecteur-mpv.ps1");
    let script = fs::read_to_string(script).unwrap();
    let (_, suite) = script.split_once("$EmpreinteMpv = '").unwrap();
    let nom = format!("libmpv-{}.dll", suite[..12].to_lowercase());
    assert!(exe.windows(nom.len()).any(|n| n == nom.as_bytes()), "{nom}");
}
