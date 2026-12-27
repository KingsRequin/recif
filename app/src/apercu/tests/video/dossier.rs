//! Une vidéo qui se lit, et une opération sur son dossier (R477) : mpv la tient ouverte, et Windows ne
//! renomme pas un dossier où un fichier est ouvert.

use std::path::PathBuf;

use super::*;

#[test]
fn une_video_lache_pour_son_dossier() {
    let mut s = Salle::sur("a.mp4");
    let dossier = [PathBuf::from(r"D:\Photos")];
    assert!(s.b.apercu.tient(&dossier));
    s.b.apercu.lacher(1, dossier.to_vec());
    assert_eq!(s.ordres(), [Arreter, Liberer]);
    assert!(s.b.apercu.tient(&dossier), "son processus vit encore");
    s.b.apercu.lecteur_libere();
    assert!(!s.b.apercu.tient(&dossier));
    assert!(s.apres(ms(10_000)).is_empty(), "rien pendant l'opération");
    s.b.apercu.reprendre(1);
    s.ordres();
    assert_eq!(s.apres(DELAI), [charger("a.mp4")]);
}

#[test]
fn une_video_se_renomme_sans_s_arreter() {
    let mut s = Salle::sur("a.mp4");
    let fichier = [PathBuf::from(r"D:\Photos\a.mp4")];
    assert!(!s.b.apercu.tient(&fichier));
    s.b.apercu.lacher(1, fichier.to_vec());
    assert!(s.ordres().is_empty());
}
