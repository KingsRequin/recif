//! Le temps et la mémoire de la lecture d'un son, dans un processus à part, sur un fichier donné :
//! `$env:RECIF_SON = '<fichier>'; cargo test -j 1 -p recif-apercu --release --lib --
//! --ignored --exact son::tests::mesures::mesure_d_un_son --nocapture`.

use std::time::Instant;

use super::*;
use crate::com::ComDuFil;
use crate::image::tests::mesures::memoire;

#[test]
#[ignore = "mesure : un long son, donné par RECIF_SON"]
fn mesure_d_un_son() {
    let _com = ComDuFil::initialiser().unwrap();
    let chemin = PathBuf::from(std::env::var_os("RECIF_SON").expect("RECIF_SON"));
    println!("{} Mo", fs::metadata(&chemin).unwrap().len() >> 20);
    let (avant, _) = memoire();
    let debut = Instant::now();
    let vues = super::etiquettes(&chemin, 144, &jeton());
    println!(
        "étiquettes : {:?}, pochette {}, {avant} Mo avant, {:?} Mo après et au plus",
        debut.elapsed(),
        vues.pochette.is_some(),
        memoire()
    );
    let debut = Instant::now();
    let onde = onde(&chemin, &jeton()).map(|onde| onde.len());
    println!("onde {onde:?} : {:?}, {:?} Mo", debut.elapsed(), memoire());
}
