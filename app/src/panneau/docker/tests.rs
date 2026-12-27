use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use recif_core::distant::commande::CommandeDocker;
use recif_core::distant::docker::DossierDuProjet;
use recif_core::distant::{Ailleurs, Hote};
use recif_core::historique::Lieu;

use super::*;
use crate::ailleurs::tout_oublier;
use crate::apercu::horloge;
use crate::exterieur::{self, Exterieur, Fictif};
use crate::liste::message;
use crate::ouvriers::Lecture;
use crate::raccourcis::phrase_de_docker;

thread_local! {
    static HEURE: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

struct Essai {
    panneau: Panneau,
    fictif: Rc<Fictif>,
    hote: Hote,
    lectures: Receiver<Lecture>,
}

/// Ce que lit [`Essai::nouveau`].
pub fn parc_d_essai() -> Parc {
    Essai::lu().panneau.parc().expect("lu").clone()
}

impl Essai {
    /// Un onglet devant les conteneurs d'« alpha » : « boutique » en a deux, « atelier » un, et « relais » est seul.
    fn nouveau() -> Self {
        let fictif = Rc::new(Fictif::default());
        exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
        tout_oublier();
        jour::fixer(recif_core::groupes::Jour {
            annee: 2026,
            mois: 1,
            jour: 10,
        });
        HEURE.set(Duration::ZERO);
        horloge::poser(Rc::new(|| HEURE.get()));
        let faux = &fictif.lieux;
        let hote = faux.serveur("alpha");
        faux.conteneur(&hote, "boutique", "web", "running", "Up 12 hours (healthy)");
        faux.conteneur(
            &hote,
            "boutique",
            "taches",
            "exited",
            "Exited (0) 3 weeks ago",
        );
        faux.conteneur(&hote, "atelier", "four", "running", "Up 2 days");
        faux.conteneur(&hote, "", "relais", "running", "Up 2 days");
        faux.jamais_sur_ce_fil();
        let (envoi, lectures) = mpsc::channel();
        let retour = Arc::new(move |lecture| {
            let _ = envoi.send(lecture);
        });
        Self {
            panneau: Panneau::new(retour),
            fictif,
            hote,
            lectures,
        }
    }

    fn y_aller(&mut self) {
        let lieu = Ailleurs::Docker(Alias::new("alpha").unwrap());
        self.panneau.aller_a(Lieu::ailleurs(lieu));
    }

    fn lu() -> Self {
        let mut e = Self::nouveau();
        e.y_aller();
        e.recevoir();
        e
    }

    /// Attend la réponse en cours. Aucun dossier ne se lit ici : la première venue est la bonne.
    fn recevoir(&mut self) {
        while self.panneau.lit_encore() {
            let lecture = self.lectures.recv_timeout(Duration::from_secs(60));
            self.panneau.recevoir(lecture.expect("une réponse"));
        }
    }

    fn relire(&mut self) {
        self.panneau.actualiser();
        self.recevoir();
    }

    fn lignes(&self) -> Vec<String> {
        let lignes = self.panneau.lignes_de_docker().into_iter();
        lignes.map(|ligne| nom_de(&ligne)).collect()
    }

    fn choisie(&self) -> Option<String> {
        self.panneau.ligne_de_docker().map(|ligne| nom_de(&ligne))
    }

    fn id(&self, nom: &str) -> IdDeLigne {
        let lignes = self.panneau.lignes_de_docker();
        let ligne = lignes.iter().find(|ligne| nom_de(ligne) == nom);
        ligne.expect("une ligne").id()
    }

    fn choisir(&mut self, nom: &str) {
        let id = self.id(nom);
        assert!(self.panneau.choisir_de_docker(&id));
    }

    fn basculer(&mut self, nom: &str) {
        let id = self.id(nom);
        self.panneau.basculer_de_docker(&id);
    }

    fn lectures_parties(&self) -> usize {
        self.fictif.lieux.commandes_docker(&self.hote).len()
    }
}

/// « + » : un projet replié ; « - » : déplié.
fn nom_de(ligne: &LigneDeDocker<'_>) -> String {
    let signe = |replie| if replie { "+" } else { "-" };
    match ligne {
        LigneDeDocker::Projet { projet, replie } => format!("{}{}", signe(*replie), projet.nom),
        LigneDeDocker::Seuls { replie } => format!("{}Sans projet", signe(*replie)),
        LigneDeDocker::Conteneur(conteneur) => conteneur.nom.clone(),
    }
}

const TOUT: [&str; 7] = [
    "-atelier",
    "four",
    "-boutique",
    "taches",
    "web",
    "-Sans projet",
    "relais",
];

#[test]
fn tout_est_deplie_et_les_isoles_viennent_en_dernier() {
    let e = Essai::lu();
    assert_eq!(e.lignes(), TOUT);
    assert_eq!(e.panneau.lu_a(), Some("14:32"));
    assert_eq!(message(&e.panneau), "", "la vue dit tout");
    assert_eq!(e.panneau.bouton_d_ailleurs(), None);
    assert!(
        e.panneau.contenu().entrees().is_empty(),
        "aucun n'est un élément"
    );
    assert!(e.panneau.dossier().is_none() && e.panneau.lieu_distant().is_none());
    assert_eq!(
        e.fictif.lieux.commandes_docker(&e.hote),
        [CommandeDocker::Lister]
    );
}

#[test]
fn f5_garde_le_choix_et_les_replis() {
    let mut e = Essai::lu();
    e.basculer("-boutique");
    e.basculer("-Sans projet");
    e.choisir("four");
    // Un voisin arrive, et change les rangs.
    (e.fictif.lieux).conteneur(&e.hote, "abri", "banc", "running", "Up 1 seconds");
    e.panneau.actualiser();
    assert_eq!(e.choisie().as_deref(), Some("four"), "pendant la lecture");
    e.recevoir();
    let attendues = [
        "-abri",
        "banc",
        "-atelier",
        "four",
        "+boutique",
        "+Sans projet",
    ];
    assert_eq!(e.lignes(), attendues);
    assert_eq!(e.choisie().as_deref(), Some("four"));
    assert_eq!(e.lectures_parties(), 2);

    // Ailleurs, puis de retour : les replis tiennent autant que l'onglet.
    e.panneau.aller_a(Lieu::sur(std::env::temp_dir()));
    assert!(e.panneau.lignes_de_docker().is_empty());
    e.y_aller();
    e.recevoir();
    assert_eq!(e.lignes(), attendues);
}

/// Recréé sous le même nom, c'est un autre conteneur (R2571).
#[test]
fn un_conteneur_recree_n_est_plus_choisi() {
    let mut e = Essai::lu();
    e.choisir("web");
    let IdDeLigne::Conteneur(ancien) = e.id("web") else {
        panic!("un conteneur");
    };
    e.fictif.lieux.recreer_le_conteneur(&e.hote, &ancien);
    e.relire();
    assert_eq!(e.lignes(), TOUT);
    assert_eq!(e.choisie(), None);
    assert!(!e.panneau.choisir_de_docker(&IdDeLigne::Conteneur(ancien)));
}

#[test]
fn le_clavier_parcourt_les_lignes_et_plie() {
    let mut e = Essai::lu();
    let pas = |e: &mut Essai, pas| {
        e.panneau.marcher_dans_docker(pas);
        e.choisie().unwrap_or_default()
    };
    assert_eq!(pas(&mut e, Pas::Replier), "", "rien de choisi");
    assert_eq!(pas(&mut e, Pas::De(1)), "-atelier");
    assert_eq!(pas(&mut e, Pas::De(-1)), "-atelier");
    assert_eq!(pas(&mut e, Pas::Deplier), "four");
    assert_eq!(pas(&mut e, Pas::Deplier), "four");
    assert_eq!(pas(&mut e, Pas::Fin), "relais");
    assert_eq!(pas(&mut e, Pas::De(9)), "relais");
    assert_eq!(pas(&mut e, Pas::Replier), "-Sans projet");
    assert_eq!(pas(&mut e, Pas::Replier), "+Sans projet");
    assert_eq!(pas(&mut e, Pas::Replier), "+Sans projet");
    assert_eq!(pas(&mut e, Pas::De(-1)), "web");
    assert_eq!(pas(&mut e, Pas::Debut), "-atelier");
    // Le conteneur choisi se cache : le choix passe à son projet.
    e.choisir("web");
    e.basculer("-boutique");
    assert_eq!(e.choisie().as_deref(), Some("+boutique"));
    assert!(e.panneau.projet_choisi().is_some());
    e.choisir("four");
    e.basculer("+boutique");
    assert_eq!(e.choisie().as_deref(), Some("four"), "un autre projet");
    assert!(e.panneau.projet_choisi().is_none());
}

/// Une relecture ratée garde ce qui se montrait, et le dit ; sans rien à garder, la panne prend toute la place.
#[test]
fn une_relecture_ratee_garde_les_conteneurs() {
    let mut e = Essai::lu();
    e.choisir("web");
    e.fictif
        .lieux
        .docker_en_panne(&e.hote, Some(PanneDocker::Eteint));
    e.relire();
    assert_eq!(e.lignes(), TOUT);
    assert_eq!(e.choisie().as_deref(), Some("web"));
    assert_eq!(message(&e.panneau), "");
    let phrase = PanneDocker::Eteint.phrase().to_owned();
    assert_eq!(e.panneau.note_d_ailleurs(), Some(phrase));
    e.fictif.lieux.docker_en_panne(&e.hote, None);
    e.relire();
    assert_eq!(e.panneau.note_d_ailleurs(), None);
}

#[test]
fn chaque_panne_a_sa_phrase_et_son_bouton() {
    use BoutonDAilleurs::{OuvrirUnTerminal, Reessayer};
    let mut e = Essai::nouveau();
    e.y_aller();
    e.recevoir();
    for (panne, bouton) in [
        (Panne::Muet.into(), Some(Reessayer)),
        (Panne::HoteInconnu.into(), Some(OuvrirUnTerminal)),
        (Panne::CleChangee.into(), None),
        (PanneDocker::Absent, None),
        (PanneDocker::Eteint, Some(Reessayer)),
        (PanneDocker::Refuse, Some(Reessayer)),
        (PanneDocker::SudoRefuse, Some(Reessayer)),
        (PanneDocker::Illisible, Some(Reessayer)),
        (PanneDocker::TropLong, Some(Reessayer)),
        (PanneDocker::Autre, Some(Reessayer)),
    ] {
        let mut e = Essai::nouveau();
        e.fictif.lieux.docker_en_panne(&e.hote, Some(panne));
        e.y_aller();
        e.recevoir();
        assert_eq!(message(&e.panneau), phrase_de_docker(panne));
        assert_eq!(e.panneau.bouton_d_ailleurs(), bouton, "{panne:?}");
        assert_eq!(e.panneau.lu_a(), None);
    }
}

/// La connexion se dit après 400 ms, se laisse arrêter, et ce qui en revient encore est jeté.
#[test]
fn une_lecture_qui_dure_s_arrete_et_sa_reponse_est_jetee() {
    let mut e = Essai::nouveau();
    e.fictif.lieux.taire(&e.hote, true);
    e.y_aller();
    let etat = |e: &Essai| (message(&e.panneau), e.panneau.bouton_d_ailleurs());
    assert_eq!(etat(&e), (String::new(), None));
    HEURE.set(Duration::from_millis(400));
    let arreter = Some(BoutonDAilleurs::Arreter);
    assert_eq!(etat(&e), ("Connexion à alpha…".into(), arreter));
    let generation = e.panneau.generation;
    e.panneau.arreter_ailleurs();
    let reessayer = Some(BoutonDAilleurs::Reessayer);
    assert_eq!(etat(&e), (Panne::Arretee.phrase().into(), reessayer));
    let tardive = Lecture::Docker {
        generation,
        resultat: Ok(Parc::default()),
    };
    assert!(!e.panneau.recevoir(tardive));
    assert!(e.panneau.parc().is_none());
    // Arrêté, il n'est plus voulu : un réveil ne le relit pas.
    e.panneau.endormir();
    e.panneau.reveiller();
    assert!(!e.panneau.lit_encore());
    e.fictif.lieux.taire(&e.hote, false);
    e.relire();
    assert_eq!(e.lignes(), TOUT);
}

/// Deux onglets sur le même serveur : la seconde demande attend la première, et n'y va pas si personne ne l'attend plus.
#[test]
fn une_seule_demande_a_la_fois_par_serveur() {
    let mut e = Essai::nouveau();
    e.fictif.lieux.taire(&e.hote, true);
    e.y_aller();
    for _ in 0..3 {
        e.panneau.actualiser();
    }
    e.fictif.lieux.taire(&e.hote, false);
    e.recevoir();
    assert_eq!(e.lignes(), TOUT);
    // Celles qu'on a remplacées n'ont rien demandé à Docker.
    assert_eq!(e.lectures_parties(), 1);
}

/// Un dossier qui n'est pas un chemin entier et propre, ou sur lequel ils ne s'accordent pas, ne s'ouvre pas.
#[test]
fn un_dossier_hostile_ne_se_connait_pas() {
    for dossier in ["srv/boutique", "/srv/../etc", "/srv\0", "/srv\n", "-x", "~"] {
        let mut e = Essai::nouveau();
        let champs = [
            "pot",
            "image",
            "running",
            "Up 2 days",
            "piege",
            dossier,
            "pot",
        ];
        e.fictif.lieux.conteneur_brut(&e.hote, champs);
        e.y_aller();
        e.recevoir();
        e.choisir("-piege");
        let projet = e.panneau.projet_choisi().unwrap();
        assert_eq!(projet.dossier, DossierDuProjet::Inconnu, "{dossier:?}");
    }
}

#[test]
fn la_cle_d_une_ligne_se_relit() {
    let e = Essai::lu();
    for ligne in e.panneau.lignes_de_docker() {
        let id = ligne.id();
        assert!(IdDeLigne::lire(&id.cle()) == Some(id));
    }
    for fausse in ["", "x", "c12", "cweb"] {
        assert!(IdDeLigne::lire(fausse).is_none(), "{fausse}");
    }
}

/// Docker a sa propre connexion : celle des dossiers, déjà ouverte, ne dit rien de la sienne.
#[test]
fn l_attente_ne_suit_pas_la_session_des_dossiers() {
    let mut e = Essai::nouveau();
    let depart = Ailleurs::Depart(e.hote.clone());
    e.panneau.aller_a(Lieu::ailleurs(depart));
    e.recevoir();
    e.fictif.lieux.taire(&e.hote, true);
    e.y_aller();
    HEURE.set(Duration::from_secs(1));
    let dit = e.panneau.message_d_ailleurs();
    e.fictif.lieux.taire(&e.hote, false);
    assert_eq!(dit.as_deref(), Some("Connexion à alpha…"));
}

/// Passé dans une autre fenêtre, ou rouvert, l'onglet garde ses replis et son choix.
#[test]
fn un_onglet_refait_garde_ses_replis() {
    let mut e = Essai::lu();
    e.basculer("-boutique");
    e.choisir("-atelier");
    let (lignes, decrit) = (e.lignes(), e.panneau.decrire());
    assert!(!format!("{decrit:?}").contains("boutique"));
    e.panneau = Panneau::endormi(e.panneau.retour.clone(), &decrit);
    e.panneau.reveiller();
    e.recevoir();
    assert_eq!(e.lignes(), lignes);
    assert_eq!(e.choisie().as_deref(), Some("-atelier"));
}
