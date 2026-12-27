use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use recif_core::distant::docker::{EtatDuConteneur, GesteDocker, Sante};

use super::*;
use crate::Annuaire;

fn jeton() -> Jeton {
    Jeton::new(Arc::default(), 0)
}

fn faux() -> (Faux, Hote, Alias) {
    let faux = Faux::default();
    let hote = faux.serveur("exemple");
    (faux, hote, Alias::new("exemple").unwrap())
}

fn etats(parc: &Parc) -> Vec<EtatDuConteneur> {
    parc.conteneurs().map(|c| c.etat).collect()
}

#[test]
fn un_parc_en_memoire_se_lit_comme_un_vrai() {
    let (faux, hote, alias) = faux();
    let annuaire: &dyn Annuaire = &faux;
    let lire = || annuaire.docker().parc(&alias, &jeton());
    assert_eq!(lire(), Ok(Parc::default()));
    faux.conteneur(&hote, "boutique", "web", "running", "Up 3 days (healthy)");
    faux.conteneur(&hote, "", "relais", "exited", "Exited (1) 2 days ago");
    faux.docker_par_sudo(&hote, true);
    let parc = lire().unwrap();
    assert!(parc.avec_sudo);
    assert_eq!(parc.projets[0].conteneurs[0].sante, Some(Sante::Bonne));
    assert_eq!(parc.seuls[0].code, Some(1));
    assert_eq!(
        faux.commandes_docker(&hote),
        [const { CommandeDocker::Lister }; 2]
    );
    // Rien d'autre ne s'est ouvert.
    assert_eq!((faux.gestes().len(), faux.sessions_ouvertes()), (0, 0));
}

#[test]
fn une_action_ne_touche_que_ce_qu_elle_vise() {
    use EtatDuConteneur::{Arrete, EnMarche};
    let (faux, hote, alias) = faux();
    let lire = || faux.parc(&alias, &jeton()).unwrap();
    let agir = |action: &ActionDocker| faux.agir(&alias, action, &jeton());
    let a = faux.conteneur(&hote, "boutique", "a", "running", "Up 3 days");
    faux.conteneur(&hote, "boutique", "b", "running", "Up 3 days");
    let arreter = lire().viser(GesteDocker::Arreter, &a).unwrap();
    let constat = agir(&arreter).unwrap();
    assert_eq!(etats(&constat.parc), [Arrete, EnMarche]);
    assert!(constat.fait);
    assert_eq!(constat.parc, lire());

    // Recréé sous le même nom, ce n'est plus lui.
    let demarrer = lire().viser(GesteDocker::Demarrer, &a).unwrap();
    let neuf = faux.recreer_le_conteneur(&hote, &a);
    assert_eq!(agir(&demarrer).unwrap().cause, Some(PanneDocker::Disparu));
    assert_eq!(etats(&lire()), [Arrete, EnMarche]);
    let demarrer = lire().viser(GesteDocker::Demarrer, &neuf).unwrap();
    assert_eq!(etats(&agir(&demarrer).unwrap().parc), [EnMarche, EnMarche]);

    // Un conteneur lancé à part n'est pas du projet ; un nouveau empêche l'action de partir.
    let c = faux.conteneur(&hote, "boutique", "c", "running", "Up 3 days");
    faux.lancer_a_part(&hote, &c);
    let projet = lire().viser_le_projet(GesteDocker::Arreter, "boutique");
    let projet = projet.unwrap();
    assert_eq!(
        etats(&agir(&projet).unwrap().parc),
        [Arrete, Arrete, EnMarche]
    );
    faux.conteneur(&hote, "boutique", "d", "running", "Up 3 days");
    assert_eq!(agir(&projet).unwrap().cause, Some(PanneDocker::AChange));
}

/// Une action ratée est partie ; la lecture d'avant, non.
#[test]
fn une_action_se_rate_a_part_des_lectures() {
    let (faux, hote, alias) = faux();
    let id = faux.conteneur(&hote, "", "a", "running", "Up 3 days");
    let montre = faux.parc(&alias, &jeton()).unwrap();
    let arreter = montre.viser(GesteDocker::Arreter, &id).unwrap();
    faux.rater_l_action(&hote, PanneDocker::Incertaine);
    assert_eq!(faux.parc(&alias, &jeton()), Ok(montre));
    let rendu = faux.agir(&alias, &arreter, &jeton());
    assert_eq!(rendu.unwrap().cause, Some(PanneDocker::Incertaine));
    assert_eq!(faux.commandes_docker(&hote)[3], arreter.commande(None).0);
    faux.reessayer(&alias);
    assert_eq!(faux.reessais_de_docker(&hote), 1);
}

#[test]
fn chaque_panne_vient_a_la_demande() {
    let (faux, hote, alias) = faux();
    let lire = || faux.parc(&alias, &jeton()).map(|_| ());
    for panne in [
        PanneDocker::Absent,
        PanneDocker::SudoRefuse,
        PanneDocker::Autre,
    ] {
        faux.docker_en_panne(&hote, Some(panne));
        assert_eq!(lire(), Err(panne));
    }
    faux.docker_en_panne(&hote, None);
    faux.rater_docker(&hote, PanneDocker::Illisible);
    assert_eq!(lire(), Err(PanneDocker::Illisible));
    assert_eq!(lire(), Ok(()));
    let parties = faux.commandes_docker(&hote).len();
    // Celles de la connexion : rien n'arrive à Docker.
    faux.fermer(&hote, Some(Panne::HoteInconnu));
    assert_eq!(lire(), Err(Panne::HoteInconnu.into()));
    assert_eq!(faux.commandes_docker(&hote).len(), parties);
    let inconnu = Alias::new("autre").unwrap();
    let lu = faux.parc(&inconnu, &jeton());
    assert_eq!(lu, Err(Panne::Injoignable.into()));
}

/// Retenue, elle est partie, et son jeton périmé n'y change rien ; les autres serveurs et les lectures continuent.
#[test]
fn une_action_qui_dure_finit_quand_on_la_lache() {
    let (faux, hote, alias) = faux();
    let id = faux.conteneur(&hote, "", "a", "running", "Up 3 days");
    faux.retenir_les_actions(&hote, true);
    let courante = Arc::<AtomicU64>::default();
    let montre = faux.parc(&alias, &jeton()).unwrap();
    let arret = montre.viser(GesteDocker::Arreter, &id).unwrap();
    std::thread::scope(|fils| {
        let action = fils.spawn(|| faux.agir(&alias, &arret, &Jeton::new(courante.clone(), 0)));
        while !faux
            .commandes_docker(&hote)
            .contains(&arret.commande(None).0)
        {
            std::thread::yield_now();
        }
        courante.store(1, Ordering::Release);
        let pendant = faux.parc(&alias, &jeton()).unwrap();
        assert_eq!(etats(&pendant), [EtatDuConteneur::EnMarche]);
        assert!(!action.is_finished());
        faux.retenir_les_actions(&hote, false);
        assert!(action.join().unwrap().unwrap().fait);
    });
    let apres = faux.parc(&alias, &jeton()).unwrap();
    assert_eq!(etats(&apres), [EtatDuConteneur::Arrete]);
    // Périmé avant de partir, rien ne part.
    let perime = Jeton::new(courante, 0);
    assert_eq!(
        faux.agir(&alias, &arret, &perime),
        Err(Panne::Arretee.into())
    );
}

#[test]
#[should_panic(expected = "sur le fil de l'interface")]
fn docker_ne_se_demande_pas_sur_le_fil_de_l_interface() {
    let (faux, _, alias) = faux();
    faux.jamais_sur_ce_fil();
    let _ = faux.parc(&alias, &jeton());
}

/// « client » passe par le réseau de « vpn » : l'ordre des noms le ferait refuser. Un refus n'arrête pas les autres, et se nomme.
#[test]
fn un_projet_demarre_dans_l_ordre() {
    let (faux, hote, alias) = faux();
    let poser = |nom| faux.conteneur(&hote, "p", nom, "exited", "Exited (0) 2 days ago");
    let [client, preparation, vpn] = ["client", "preparation", "vpn"].map(poser);
    faux.emprunter_le_reseau(&hote, &client, &vpn);
    faux.finir_aussitot(&hote, &preparation);
    let agir = |geste| {
        let montre = faux.parc(&alias, &jeton()).unwrap();
        let action = montre.viser_le_projet(geste, "p").unwrap();
        faux.agir(&alias, &action, &jeton()).unwrap()
    };
    let constat = agir(GesteDocker::Demarrer);
    assert!(constat.fait && constat.ordre_sur, "{constat:?}");
    assert_eq!(constat.finis.len(), 1);

    assert!(agir(GesteDocker::Arreter).fait);
    faux.refuser_le_conteneur(&hote, &vpn, PanneDocker::PortPris);
    let constat = agir(GesteDocker::Demarrer);
    assert_eq!(constat.cause, Some(PanneDocker::PortPris));
    let restent: Vec<_> = constat.restent.iter().map(|c| c.nom.as_str()).collect();
    // « preparation » a peut-être fini : après un refus, rien ne le dit.
    assert_eq!(restent, ["client", "preparation", "vpn"]);
}

/// Lancé avec `--rm`, arrêté, il n'est plus là ; redémarré, il reste, sauf si Docker n'arrive pas à le relancer.
#[test]
fn un_conteneur_jetable_s_efface() {
    let (faux, hote, alias) = faux();
    let poser = |nom| {
        let id = faux.conteneur(&hote, "", nom, "running", "Up 2 days");
        faux.rendre_jetable(&hote, &id);
        id
    };
    let [a, b] = ["a", "b"].map(poser);
    let agir = |geste, id| {
        let (parc, reglages) = faux.parc_et_reglages(&alias, &jeton()).unwrap();
        let action = parc.viser(geste, id).unwrap().eclairer(&parc, reglages);
        faux.agir(&alias, &action, &jeton()).unwrap()
    };
    let constat = agir(GesteDocker::Redemarrer, &a);
    assert!(constat.fait && constat.effaces == 0);
    let constat = agir(GesteDocker::Arreter, &a);
    assert!(constat.fait && constat.effaces == 1);
    faux.refuser_le_conteneur(&hote, &b, PanneDocker::PortPris);
    let constat = agir(GesteDocker::Redemarrer, &b);
    assert!(!constat.fait && constat.effaces == 1);
    assert_eq!(constat.parc.conteneurs().count(), 0);

    // La liste se lit, ses réglages non.
    faux.conteneur(&hote, "", "c", "running", "Up 2 days");
    faux.rater_les_reglages(&hote, PanneDocker::Autre);
    assert!(faux.parc(&alias, &jeton()).is_ok());
    let lu = faux.parc_et_reglages(&alias, &jeton());
    assert_eq!(lu, Err(PanneDocker::Autre));
}
