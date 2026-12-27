use std::path::Path;

use super::super::{Galaxy, Lancement, Magasin, Numero, ProgrammeGog};
use super::*;

const PHARE: Entree<'static> = Entree {
    id: "1990010",
    nom: "Le Phare",
    dossier: r"D:\Jeux\GOG\Le Phare\",
    programme: r"D:\Jeux\GOG\Le Phare\phare.exe",
    parametres: "",
    depend_de: "",
};
const GALAXY: &str = r"C:\Magasins\GOG\GalaxyClient.exe";

#[test]
fn un_jeu_installe() {
    let programme = ProgrammeGog::lire(PHARE.programme, Path::new(PHARE.dossier)).unwrap();
    let attendu = Jeu {
        source: Magasin::Gog,
        id: "1990010".into(),
        nom: "Le Phare".into(),
        dossier: r"D:\Jeux\GOG\Le Phare".into(),
        lancement: Lancement::Gog(programme),
        programme: Some(PHARE.programme.into()),
        a_mettre_a_jour: false,
    };
    // Le programme suffit, que Galaxy soit là ou non.
    assert_eq!(jeu(PHARE, None).as_ref(), Ok(&attendu));
    assert_eq!(jeu(PHARE, Some(GALAXY)).as_ref(), Ok(&attendu));
}

/// Le programme seul (un émulateur, souvent) n'ouvrirait pas le jeu : Galaxy, lui, connaît ses paramètres.
#[test]
fn ce_que_le_programme_ne_lance_pas_seul_passe_par_galaxy() {
    let numero = Numero::lire(PHARE.id).unwrap();
    let galaxy = Lancement::Galaxy(Galaxy::lire(GALAXY, numero, PHARE.dossier).unwrap());
    let avec_parametres = Entree {
        parametres: "-conf \"..\\phare.conf\"",
        ..PHARE
    };
    let sans_programme = Entree {
        programme: "",
        ..PHARE
    };
    let ailleurs = Entree {
        programme: r"C:\Windows\System32\cmd.exe",
        ..PHARE
    };
    for entree in [avec_parametres, sans_programme, ailleurs] {
        let lu = jeu(entree, Some(GALAXY)).unwrap();
        assert_eq!(lu.lancement, galaxy);
        // Celui d'un autre dossier n'est pas celui du jeu.
        let sien = entree.programme == PHARE.programme;
        assert_eq!(lu.programme, sien.then(|| PHARE.programme.into()));
        assert_eq!(jeu(entree, None), Err(Raison::Refuse("exe")), "{entree:?}");
        assert_eq!(jeu(entree, Some("cmd.exe")), Err(Raison::Refuse("exe")));
    }
}

#[test]
fn un_champ_absent_ou_refuse() {
    let sans_nom = Entree { nom: " ", ..PHARE };
    assert_eq!(jeu(sans_nom, None).unwrap().nom, "Le Phare");
    let contenu = Entree {
        depend_de: "1990009",
        ..PHARE
    };
    assert_eq!(jeu(contenu, None), Err(Raison::Contenu));
    let sans_dossier = Entree {
        dossier: "",
        ..PHARE
    };
    assert_eq!(jeu(sans_dossier, None), Err(Raison::Manque("path")));
    for dossier in [r"\\serveur\Phare", r"D:\Jeux\..\Phare", "D:\\", "Phare"] {
        let lu = jeu(Entree { dossier, ..PHARE }, None);
        assert_eq!(lu, Err(Raison::Refuse("path")), "{dossier}");
    }
    for id in ["", "12 /x", "12\"", "abc", "1٢"] {
        let lu = jeu(Entree { id, ..PHARE }, Some(GALAXY));
        assert_eq!(lu, Err(Raison::Refuse("id")), "{id}");
    }
}
