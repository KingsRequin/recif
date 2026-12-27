//! Renvoyer un fichier ouvert d'ailleurs : il ne remplace que ce qui a été lu, et rien d'autre.

use recif_core::distant::{Original, Panne};

use super::*;

const NOTES: &str = "/srv/app/notes.md";

/// `/srv/app/notes.md` a été lu quand il disait « avant » ; sa copie de ce PC dit « d'ici ».
struct Renvoi {
    l: Loin,
    copie: PathBuf,
    lu: Original,
}

impl Renvoi {
    fn nouveau() -> Self {
        let l = Loin::serveur();
        l.fichier(NOTES, "avant");
        let lu = Original::de(chemin(NOTES), &l.faux.voir(&l.hote, NOTES).unwrap());
        // Windows a pu lui donner un autre nom.
        let copie = l.poser("_notes.md", "d'ici");
        Self { l, copie, lu }
    }

    fn mener(&self) -> Bilan {
        self.renvoyer(false)
    }

    fn renvoyer(&self, recreer: bool) -> Bilan {
        self.l.distante(DemandeDistante::Envoyer {
            sources: vec![self.copie.clone()],
            vers: self.l.lieu("/srv/app"),
            si_pris: SiPris::Remplacer,
            cites: noms(&["notes.md"]),
            attendus: vec![self.lu.clone()],
            recreer,
            nuage_accepte: false,
        })
    }

    #[track_caller]
    fn les_deux_sont_la(&self, bilan: &Bilan, la_bas: &str) {
        assert_eq!(self.l.dans("/srv/app"), ["notes (2).md", "notes.md"]);
        assert_eq!(self.l.contenu(NOTES).as_deref(), Some(la_bas));
        let voisin = self.l.contenu("/srv/app/notes (2).md");
        assert_eq!(voisin.as_deref(), Some("d'ici"));
        let fait = distant(bilan);
        assert_eq!((fait.remplaces, fait.non_remplaces), (0, 1));
        assert!(fait.entames.is_empty());
        assert_eq!(fait.vus[0].chemin, chemin("/srv/app/notes (2).md"));
        let raison = &fait.manquants[0].raison;
        assert!(raison.contains("changé là-bas aussi"), "{raison}");
    }
}

/// Sous le nom de l'original, pas sous celui de la copie ; et le bilan dit l'état à retrouver la fois d'après.
#[test]
fn l_original_intact_se_remplace() {
    let r = Renvoi::nouveau();
    let bilan = r.mener();
    assert_eq!(r.l.dans("/srv/app"), ["notes.md"], "{bilan:?}");
    assert_eq!(r.l.contenu(NOTES).as_deref(), Some("d'ici"));
    let fait = distant(&bilan);
    assert_eq!((fait.remplaces, fait.non_remplaces), (1, 0));
    let la = r.l.faux.voir(&r.l.hote, NOTES).unwrap();
    assert_eq!(fait.vus, [Original::de(chemin(NOTES), &la)]);
}

/// Un service le récrit aussitôt : le bilan dit ce que l'envoi a posé, et le renvoi suivant ne le prendra pas pour le sien.
#[test]
fn le_bilan_dit_ce_que_l_envoi_a_pose() {
    let r = Renvoi::nouveau();
    (r.l.faux).pendant(&r.l.hote, Geste::Remplacer, |faux| {
        faux.pendant(&faux.serveur("alpha"), Geste::EtatSuivi, |faux| {
            faux.fichier(&faux.serveur("alpha"), NOTES, "du service");
        });
    });
    let bilan = r.mener();
    assert_eq!(distant(&bilan).vus[0].taille, 5);
}

#[test]
fn change_des_deux_cotes_rien_n_est_remplace() {
    // La taille, puis la date seule.
    let r = Renvoi::nouveau();
    r.l.fichier(NOTES, "de là-bas");
    r.les_deux_sont_la(&r.mener(), "de là-bas");

    let r = Renvoi::nouveau();
    r.l.fichier(NOTES, "autre");
    (r.l.faux).regler(&r.l.hote, NOTES, |etat| etat.modifie = Some(DATE + 1));
    r.les_deux_sont_la(&r.mener(), "autre");
}

/// Changé pendant l'envoi même : la dernière vérification précède le remplacement.
#[test]
fn change_pendant_l_envoi_il_reste_aussi() {
    let r = Renvoi::nouveau();
    (r.l.faux).pendant(&r.l.hote, Geste::EcrireProvisoire, |faux| {
        faux.fichier(&faux.serveur("alpha"), NOTES, "de là-bas");
    });
    r.les_deux_sont_la(&r.mener(), "de là-bas");
}

/// Sans date, rien ne prouve que c'est le même.
#[test]
fn sans_date_rien_ne_se_remplace() {
    let mut r = Renvoi::nouveau();
    r.lu.modifie = None;
    (r.l.faux).regler(&r.l.hote, NOTES, |etat| etat.modifie = None);
    r.les_deux_sont_la(&r.mener(), "avant");
}

/// Un lien a pris sa place : ce qu'il montre n'est pas ce qu'on a lu.
#[test]
fn un_lien_a_sa_place_ne_se_suit_pas() {
    let r = Renvoi::nouveau();
    r.l.fichier("/srv/autre", "avant");
    r.l.faux.oter(&r.l.hote, NOTES);
    r.l.faux.lien(&r.l.hote, NOTES, "/srv/autre");
    r.mener();
    assert_eq!(r.l.dans("/srv/app"), ["notes (2).md", "notes.md"]);
    assert_eq!(r.l.contenu("/srv/autre").as_deref(), Some("avant"));
}

/// Effacé ou renommé là-bas, avant l'envoi, pendant, ou à l'instant du remplacement : rien n'y revient, et le bilan le dit.
#[test]
fn disparu_la_bas_il_ne_revient_pas_seul() {
    let oter = |faux: &Faux| faux.oter(&faux.serveur("alpha"), NOTES);
    for quand in [None, Some(Geste::EcrireProvisoire), Some(Geste::Remplacer)] {
        let r = Renvoi::nouveau();
        match quand {
            None => oter(&r.l.faux),
            Some(geste) => r.l.faux.pendant(&r.l.hote, geste, oter),
        }
        let bilan = r.mener();
        assert_eq!(r.l.dans("/srv/app"), [""; 0], "{quand:?} : {bilan:?}");
        let fait = distant(&bilan);
        assert!(fait.original_disparu && !fait.est_sans_defaut());
        assert!(fait.vus.is_empty() && fait.entames.is_empty());
    }
}

/// L'utilisateur le demande : il y revient sous son nom.
#[test]
fn disparu_la_bas_il_revient_sur_demande() {
    let r = Renvoi::nouveau();
    r.l.faux.oter(&r.l.hote, NOTES);
    let bilan = r.renvoyer(true);
    assert_eq!(r.l.dans("/srv/app"), ["notes.md"]);
    assert_eq!(r.l.contenu(NOTES).as_deref(), Some("d'ici"));
    assert!(distant(&bilan).est_sans_defaut());
}

/// Un remplacement qui échoue laisse l'original tel quel.
#[test]
fn un_envoi_coupe_ne_touche_pas_l_original() {
    let r = Renvoi::nouveau();
    (r.l.faux).rater(&r.l.hote, Geste::EcrireProvisoire, Panne::Coupee);
    let bilan = r.mener();
    assert_eq!(r.l.contenu(NOTES).as_deref(), Some("avant"));
    assert!(distant(&bilan).vus.is_empty());
    assert!(!distant(&bilan).est_sans_defaut());
}

/// Un attendu qui n'est pas dans le dossier visé, ou en nombre différent : la demande est fausse, et rien ne part.
#[test]
fn une_demande_mal_faite_ne_part_pas() {
    let r = Renvoi::nouveau();
    let ailleurs = Original {
        chemin: chemin("/srv/autre/notes.md"),
        ..r.lu.clone()
    };
    for attendus in [vec![ailleurs], vec![r.lu.clone(), r.lu.clone()]] {
        let demande = Demande::Distante(DemandeDistante::Envoyer {
            sources: vec![r.copie.clone()],
            vers: r.l.lieu("/srv/app"),
            si_pris: SiPris::Remplacer,
            cites: Vec::new(),
            attendus,
            recreer: false,
            nuage_accepte: false,
        });
        let lieux = Arc::new(r.l.faux.clone());
        let options = Options {
            racine: Some(r.l.ici.path().to_owned()),
            ..Options::default()
        };
        let corbeille = Box::new(|_| panic!("rien ne se jette"));
        let rappel = Box::new(|_| panic!("rien n'a commencé"));
        let lancee = operer_avec(
            lieux,
            demande,
            options,
            Annulation::new(),
            corbeille,
            rappel,
        );
        assert_eq!(lancee.unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
    }
}
