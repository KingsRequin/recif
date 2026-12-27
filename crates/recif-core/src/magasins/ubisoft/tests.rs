use super::super::{Lancement, Magasin, Numero};
use super::*;

const PHARE: Entree<'static> = Entree {
    id: "9910",
    dossier: "D:/Jeux/Ubisoft/LE_PHARE2/",
    nom: "Le Phare 2",
    icone: "D:/Jeux/Ubisoft/LE_PHARE2/phare.exe",
};

#[test]
fn un_jeu_installe() {
    let attendu = Jeu {
        source: Magasin::Ubisoft,
        id: "9910".into(),
        nom: "Le Phare 2".into(),
        dossier: r"D:\Jeux\Ubisoft\LE_PHARE2".into(),
        lancement: Lancement::Ubisoft(Numero::lire("9910").unwrap()),
        programme: Some(r"D:\Jeux\Ubisoft\LE_PHARE2\phare.exe".into()),
        a_mettre_a_jour: false,
    };
    assert_eq!(jeu(PHARE), Ok(attendu));
}

/// Ubisoft donne parfois à un jeu le nom de son dossier.
#[test]
fn un_nom_de_dossier_se_lit_mieux_sans_ses_tirets_bas() {
    let nomme = |nom| jeu(Entree { nom, ..PHARE }).unwrap().nom;
    for nom in ["", "LE_PHARE2"] {
        assert_eq!(nomme(nom), "LE PHARE2");
    }
    assert_eq!(nomme("Le Phare_2"), "Le Phare_2");
}

#[test]
fn un_champ_refuse() {
    for id in ["", "99 10", "9910/0", "9910&x", "٩", "Uplay"] {
        let lu = jeu(Entree { id, ..PHARE });
        assert_eq!(lu, Err(Raison::Refuse("id")), "{id}");
    }
    let place = |dossier| jeu(Entree { dossier, ..PHARE });
    assert_eq!(place(" "), Err(Raison::Manque("InstallDir")));
    for dossier in ["Phare", r"\\serveur\Phare", r"D:\..\Phare", "D:/"] {
        assert_eq!(
            place(dossier),
            Err(Raison::Refuse("InstallDir")),
            "{dossier}"
        );
    }
}
