//! La porte des essais (`tests/dll.rs`), posée à la place de la vraie dans un dossier temporaire : elle écrit à côté
//! d'elle la ligne de commande brute qu'elle a reçue, et n'ouvre rien.

use std::{env, fs};

use windows::Win32::System::Environment::GetCommandLineW;

fn main() {
    // SAFETY: la chaîne de Windows, terminée par 0, vit autant que le processus.
    let ligne = unsafe { GetCommandLineW().as_wide().to_vec() };
    let octets: Vec<u8> = ligne.into_iter().flat_map(u16::to_le_bytes).collect();
    let ici = env::current_exe().unwrap();
    let ecrite = ici.with_file_name("ligne.neuve");
    fs::write(&ecrite, octets).unwrap();
    fs::rename(ecrite, ici.with_file_name("ligne")).unwrap();
}
