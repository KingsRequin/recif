use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;

use super::fichier::analyser;
use super::*;
use crate::pages::Constat;

fn de(notes: &[(&str, bool, i64)]) -> Recents {
    let mut recents = Recents::default();
    for (chemin, est_dossier, instant) in notes {
        recents.noter(Path::new(chemin), *est_dossier, *instant);
    }
    recents
}

fn chemins(recents: &Recents) -> Vec<String> {
    let chemins = recents.elements().iter();
    chemins.map(|e| e.chemin.display().to_string()).collect()
}

fn suivre(recents: &mut Recents, ancien: &str, nouveau: &str) -> bool {
    recents.suivre(&Deplacements::de(vec![(ancien.into(), nouveau.into())]))
}

/// Un lot échange deux noms : chacun suit le sien, et aucun ne prend la place de l'autre.
#[test]
fn deux_elements_qui_echangent_leurs_noms_restent_deux() {
    let mut recents = de(&[(r"D:\a.txt", false, 1), (r"D:\b.txt", false, 2)]);
    let echange = [(r"D:\a.txt", r"D:\b.txt"), (r"D:\b.txt", r"D:\a.txt")];
    let echange: Vec<_> = echange.map(|(a, b)| (a.into(), b.into())).into();
    assert!(recents.suivre(&Deplacements::de(echange)));
    assert_eq!(chemins(&recents), [r"D:\a.txt", r"D:\b.txt"]);
    assert_eq!(recents.elements()[0].ouvert_ms, 2);
}

#[test]
fn un_element_revu_remonte_sans_doublon() {
    let recents = de(&[
        (r"D:\photos\Été.jpg", false, 1),
        (r"D:\photos", true, 2),
        (r"d:\PHOTOS\été.JPG", false, 3),
    ]);
    assert_eq!(chemins(&recents), [r"d:\PHOTOS\été.JPG", r"D:\photos"]);
    assert_eq!(recents.elements()[0].ouvert_ms, 3);
}

#[test]
fn une_horloge_qui_recule_ne_fait_pas_redescendre_et_l_heure_reste_vraie() {
    let mut recents = de(&[
        (r"D:\avant.txt", false, 5),
        (r"D:\en avance.txt", false, 100),
        (r"D:\b.txt", false, 10),
        (r"D:\c.txt", false, 11),
    ]);
    let ordre = [
        r"D:\c.txt",
        r"D:\b.txt",
        r"D:\en avance.txt",
        r"D:\avant.txt",
    ];
    assert_eq!(chemins(&recents), ordre);
    let heures: Vec<_> = recents.elements().iter().map(|e| e.ouvert_ms).collect();
    assert_eq!(heures, [11, 10, 100, 5]);
    // Un retrait défait retrouve sa place, pas celle de son heure.
    let retires = [r"D:\en avance.txt", r"D:\b.txt"].map(PathBuf::from);
    let retrait = recents.retirer(&retires).unwrap();
    assert!(recents.rendre(retrait));
    assert_eq!(chemins(&recents), ordre);
    // Et l'ordre est le même une fois relu.
    let (relus, _) = analyser(&serde_json::to_vec(&recents).unwrap());
    assert_eq!(relus, recents);
}

#[test]
fn les_plus_anciens_s_en_vont_chacun_dans_son_genre() {
    let mut recents = Recents::default();
    for i in 0..300 {
        recents.noter(Path::new(&format!(r"D:\f{i}.txt")), false, i);
        recents.noter(Path::new(&format!(r"D:\d{i}")), true, i);
    }
    let dossiers = recents.elements().iter().filter(|e| e.est_dossier).count();
    assert_eq!(dossiers, DOSSIERS_MAX);
    assert_eq!(recents.elements().len() - dossiers, FICHIERS_MAX);
    let restes = chemins(&recents);
    assert!(restes.contains(&r"D:\f100.txt".to_owned()));
    assert!(!restes.contains(&r"D:\f99.txt".to_owned()));
    assert!(restes.contains(&r"D:\d200".to_owned()));
    assert!(!restes.contains(&r"D:\d199".to_owned()));
}

#[test]
fn un_retrait_se_defait_a_sa_place() {
    let mut recents = de(&[
        (r"D:\a.txt", false, 1),
        (r"D:\b.txt", false, 2),
        (r"D:\c.txt", false, 3),
    ]);
    let avant = recents.clone();
    let retrait = recents.retirer(&[r"d:\B.TXT".into()]).expect("une ligne");
    assert_eq!(retrait.combien(), 1);
    assert_eq!(chemins(&recents), [r"D:\c.txt", r"D:\a.txt"]);
    assert_eq!(recents.retirer(&[r"D:\b.txt".into()]), None);
    assert!(recents.rendre(retrait.clone()));
    assert_eq!(recents, avant);
    assert!(!recents.rendre(retrait), "déjà là");
}

/// Ce qui a servi depuis reste au-dessus, même un voisin qui était en dessous.
#[test]
fn un_retrait_defait_tard_revient_sous_ce_qui_a_servi_depuis() {
    let mut recents = de(&[
        (r"D:\a.txt", false, 1),
        (r"D:\b.txt", false, 2),
        (r"D:\c.txt", false, 3),
    ]);
    let retrait = recents.retirer(&[r"D:\c.txt".into()]).unwrap();
    recents.noter(Path::new(r"D:\b.txt"), false, 4);
    recents.noter(Path::new(r"D:\neuf.txt"), false, 5);
    assert!(recents.rendre(retrait));
    let ordre = [r"D:\neuf.txt", r"D:\b.txt", r"D:\c.txt", r"D:\a.txt"];
    assert_eq!(chemins(&recents), ordre);

    let mut seul = de(&[(r"D:\a.txt", false, 1)]);
    let retrait = seul.retirer(&[r"D:\a.txt".into()]).unwrap();
    seul.noter(Path::new(r"D:\neuf.txt"), false, 2);
    assert!(seul.rendre(retrait));
    assert_eq!(chemins(&seul), [r"D:\neuf.txt", r"D:\a.txt"]);
}

/// Les voisins ont changé de nom entre-temps : la place ne dépend pas d'eux.
#[test]
fn un_retrait_se_defait_a_sa_place_entre_des_voisins_renommes() {
    let mut recents = de(&[
        (r"D:\a.txt", false, 1),
        (r"D:\b.txt", false, 2),
        (r"D:\c.txt", false, 3),
        (r"D:\d.txt", false, 4),
    ]);
    let retrait = recents.retirer(&[r"D:\d.txt".into(), r"D:\b.txt".into()]);
    suivre(&mut recents, r"D:\a.txt", r"D:\a2.txt");
    suivre(&mut recents, r"D:\c.txt", r"D:\c2.txt");
    recents.noter(Path::new(r"D:\neuf.txt"), false, 5);
    assert!(recents.rendre(retrait.unwrap()));
    let ordre = [
        r"D:\neuf.txt",
        r"D:\d.txt",
        r"D:\c2.txt",
        r"D:\b.txt",
        r"D:\a2.txt",
    ];
    assert_eq!(chemins(&recents), ordre);
}

#[test]
fn un_element_rouvert_depuis_son_retrait_garde_sa_nouvelle_heure() {
    let mut recents = de(&[(r"D:\a.txt", false, 1), (r"D:\b.txt", false, 2)]);
    let retrait = recents.retirer(&[r"D:\a.txt".into()]).unwrap();
    recents.noter(Path::new(r"D:\a.txt"), false, 9);
    assert!(!recents.rendre(retrait));
    assert_eq!(recents.elements()[0].ouvert_ms, 9);
    assert_eq!(recents.elements().len(), 2);
}

#[test]
fn tout_effacer_ne_laisse_rien() {
    let mut recents = de(&[(r"D:\a.txt", false, 1), (r"D:\b", true, 2)]);
    let retrait = recents.retirer(&[r"D:\a.txt".into()]).unwrap();
    recents.effacer_tout();
    assert!(recents.est_vide());
    assert_eq!(recents.effacements(), 1);
    // Ce qui en était sorti avant n'y revient pas par Ctrl+Z.
    assert!(!recents.rendre(retrait));
    assert!(recents.est_vide());
}

#[test]
fn un_renommage_de_recif_se_suit_et_son_contenu_aussi() {
    let mut recents = de(&[
        (r"D:\vieux\note.txt", false, 1),
        (r"D:\vieux", true, 2),
        (r"D:\vieux 2\x.txt", false, 3),
    ]);
    assert!(suivre(&mut recents, r"D:\vieux", r"E:\neuf"));
    assert_eq!(
        chemins(&recents),
        [r"D:\vieux 2\x.txt", r"E:\neuf", r"E:\neuf\note.txt"]
    );
    assert!(!suivre(&mut recents, r"D:\ailleurs", r"D:\ici"));
}

#[test]
fn deux_elements_devenus_le_meme_n_en_font_qu_un() {
    let mut recents = de(&[(r"D:\a.txt", false, 1), (r"D:\b.txt", false, 2)]);
    assert!(suivre(&mut recents, r"D:\b.txt", r"D:\A.txt"));
    assert_eq!(chemins(&recents), [r"D:\A.txt"]);
    assert_eq!(recents.elements()[0].ouvert_ms, 2);
}

#[test]
fn le_fichier_se_relit_tel_quel() {
    let mut recents = de(&[(r"D:\été\a.txt", false, 1), (r"\\serveur\partage", true, 2)]);
    let casse: PathBuf = OsString::from_wide(&[0x44, 0x3A, 0x5C, 0xD800]).into();
    recents.noter(&casse, false, 3);
    let ecrit = serde_json::to_vec_pretty(&recents).unwrap();
    let (relus, constat) = analyser(&ecrit);
    assert!(matches!(constat, Constat::Bon));
    assert_eq!(relus, recents);
}

#[test]
fn un_fichier_abime_repart_vide_et_se_dit() {
    for abime in [
        "",
        "{",
        "[]",
        r#"{"version":1}"#,
        r#"{"version":1,"elements":3}"#,
    ] {
        let (recents, constat) = analyser(abime.as_bytes());
        assert!(recents.est_vide(), "{abime}");
        assert!(matches!(constat, Constat::Abime), "{abime} : {constat:?}");
    }
}

#[test]
fn un_element_illisible_ne_perd_que_lui() {
    let texte = r#"{"version":1,"elements":[
        {"chemin":"D:\\a.txt","est_dossier":false,"ouvert_ms":5},
        {"chemin":"a.txt","est_dossier":false,"ouvert_ms":4},
        {"chemin":"D:\\b.txt","ouvert_ms":3},
        {"chemin":"d:\\A.TXT","est_dossier":false,"ouvert_ms":2}]}"#;
    let (recents, constat) = analyser(texte.as_bytes());
    assert_eq!(chemins(&recents), [r"D:\a.txt"]);
    assert!(matches!(constat, Constat::Pertes(2)), "{constat:?}");
}

#[test]
fn celui_d_un_recif_plus_recent_se_montre_et_ne_se_reecrit_pas() {
    let texte = r#"{"version":2,"elements":[
        {"chemin":"D:\\a.txt","est_dossier":false,"ouvert_ms":5,"epingle":true}]}"#;
    let (recents, constat) = analyser(texte.as_bytes());
    assert_eq!(chemins(&recents), [r"D:\a.txt"]);
    assert!(matches!(constat, Constat::PlusRecent(2)));
}
