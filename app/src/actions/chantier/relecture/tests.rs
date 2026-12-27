use recif_core::annulation::Inverse;
use recif_core::distant::{
    AEffacer, Alias, CheminDistant, Hote, LieuDistant, NomDistant, Original, SiPris,
};

use super::*;

fn lieu(alias: &str) -> LieuDistant {
    LieuDistant {
        hote: Hote::Serveur(Alias::new(alias).unwrap()),
        chemin: CheminDistant::new("/srv").unwrap(),
    }
}

fn envoyer(sources: &[&str], attendus: &[u64]) -> Demande {
    let attendu = |&taille: &u64| Original {
        chemin: CheminDistant::new("/srv/a").unwrap(),
        taille,
        modifie: None,
    };
    Demande::Distante(DemandeDistante::Envoyer {
        sources: sources.iter().map(PathBuf::from).collect(),
        vers: lieu("alpha"),
        si_pris: SiPris::default(),
        cites: Vec::new(),
        attendus: attendus.iter().map(attendu).collect(),
        recreer: false,
        nuage_accepte: false,
    })
}

/// Un fichier disparu part avec ce qu'on attendait de lui : chaque autre garde le sien.
#[test]
fn un_absent_emporte_son_attendu() {
    let absents = [PathBuf::from(r"C:\b")];
    let trois = [r"C:\a", r"C:\b", r"C:\c"];
    for (avant, apres) in [(&[1, 2, 3][..], &[1, 3][..]), (&[], &[])] {
        let mut demande = envoyer(&trois, avant);
        retirer(&mut demande, &absents);
        assert!(demande == envoyer(&[r"C:\a", r"C:\c"], apres), "{avant:?}");
    }
}

/// Un hôte n'a qu'une session pour les opérations (R2207) : elles s'y suivent, même sur des éléments sans rapport.
#[test]
fn deux_demandes_au_meme_hote_se_suivent() {
    let effacer = |alias, nom: &str| {
        Demande::Distante(DemandeDistante::Supprimer {
            de: lieu(alias),
            noms: vec![NomDistant::new(nom).unwrap()],
            quoi: AEffacer::default(),
        })
    };
    let annuler = Demande::Inverse(Inverse::RenommageDistant {
        paires: vec![(lieu("alpha"), lieu("alpha"))],
    });
    let a = effacer("alpha", "a");
    assert!(sont_liees(&a, &effacer("alpha", "b")));
    assert!(sont_liees(&a, &annuler));
    assert!(!sont_liees(&a, &effacer("beta", "a")));
    // Sur ce PC : ce qu'un envoi lit, et le dossier où l'on rapporte.
    let jeter = |cible: &str| Demande::Corbeille {
        cibles: vec![cible.into()],
    };
    assert!(sont_liees(&envoyer(&[r"C:\a"], &[]), &jeter(r"C:\a")));
    assert!(!sont_liees(&envoyer(&[r"C:\a"], &[]), &jeter(r"C:\b")));
    let rapporter = Demande::Distante(DemandeDistante::Rapporter {
        de: lieu("alpha"),
        noms: vec![NomDistant::new("a").unwrap()],
        dossier: r"C:\d".into(),
        si_pris: SiPris::default(),
        cites: Vec::new(),
        liste_incomplete: false,
        pour_deplacer: false,
    });
    assert!(sont_liees(&rapporter, &jeter(r"C:\d\a")));
    assert!(!sont_liees(&rapporter, &jeter(r"C:\e")));
}
