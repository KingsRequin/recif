//! Les mesures d'une vraie archive (temps, mémoire au plus haut), à la main et en release :
//! `RECIF_ARCHIVE=chemin cargo test -p recif-apercu --release -- --ignored mesurer_une_archive --nocapture`.

use std::time::Instant;

use super::*;
use crate::image::tests::mesures::memoire;

#[test]
#[ignore = "mesure à la main, sur l'archive de RECIF_ARCHIVE"]
fn mesurer_une_archive() {
    let chemin = PathBuf::from(std::env::var_os("RECIF_ARCHIVE").expect("RECIF_ARCHIVE"));
    let avant = memoire().1;
    let debut = Instant::now();
    let lue = lister(&chemin, &jeton());
    let duree = debut.elapsed();
    let bilan = lue.map(|l| (l.entrees.len(), l.total, l.taille_totale));
    println!(
        "{} : {bilan:?} en {duree:.0?}, pointe {} Mo (avant {avant} Mo)",
        chemin.file_name().unwrap().display(),
        memoire().1,
    );
}
