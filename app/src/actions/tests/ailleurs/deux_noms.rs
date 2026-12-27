//! Un serveur joint sous deux alias : ce qui protège ses fichiers vaut sous l'un comme sous l'autre.

use recif_distant::Serveur;

use super::*;
use crate::ailleurs::meme_hote::retenir_les_serveurs;

fn alias(texte: &str) -> Alias {
    Alias::new(texte).unwrap()
}

/// La copie par un alias s'arrête : la suppression demandée derrière elle, par l'autre, ne part pas (R685).
#[test]
fn une_copie_arretee_retient_la_suppression_par_un_autre_alias() {
    for lies in [true, false] {
        retenir_les_serveurs(&[Serveur {
            alias: alias("alpha"),
            autres: lies.then(|| alias("alpha-bis")).into_iter().collect(),
            identite: Default::default(),
        }]);
        let mut d = sur_disque();
        let lieux = &d.banc.fictif.lieux;
        for nom in ["alpha", "alpha-bis"] {
            let hote = lieux.serveur(nom);
            lieux.fichier(&hote, "/srv/app/a.txt", "abc");
        }
        d.banc.fictif.retenir.set(true);
        let noms = vec![NomDistant::new("a.txt").unwrap()];
        let copier = DemandeDistante::Rapporter {
            de: lieu(),
            noms: noms.clone(),
            dossier: d.racine.clone(),
            si_pris: SiPris::default(),
            cites: Vec::new(),
            liste_incomplete: false,
            pour_deplacer: false,
        };
        let bis = LieuDistant {
            hote: Hote::Serveur(alias("alpha-bis")),
            ..lieu()
        };
        let recense = recif_core::distant::Recense {
            chemin: CheminDistant::new("/srv/app/a.txt").unwrap(),
            est_un_dossier: false,
        };
        let effacer = DemandeDistante::Supprimer {
            de: bis.clone(),
            noms,
            quoi: AEffacer::Recenses([recense].into()),
        };
        let origine = Origine::de(FENETRE, Montre::Ailleurs);
        for demande in [copier, effacer] {
            let _ = (d.chantier()).agir_sur_des_resultats(origine, Demande::Distante(demande));
        }
        let parties = d.banc.fictif.tenues.borrow().len();
        assert_eq!(parties, if lies { 1 } else { 2 });
        let copie = d.chantier().en_cours(FENETRE).unwrap().id;
        d.chantier().arreter(copie);
        d.banc.fictif.retenir.set(false);
        d.banc.fictif.finir();
        d.banc.au_repos();
        let encore = d.banc.fictif.lieux.voir(&bis.hote, "/srv/app/a.txt");
        assert_eq!(encore.is_some(), lies);
    }
}
