use std::cell::Cell;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use recif_core::depot::EffetsDepot;
use recif_core::distant::{
    Ailleurs, Alias, CheminDistant, EntreeDistante, Etat, Genre, LieuDistant, NomDistant, Panne,
};
use recif_core::noms_suivis::Deplacements;
use recif_core::requete::{Portee, Recherche};
use recif_distant::Faux;
use recif_distant::faux::Geste;
use recif_sys::temps::date_locale_de_ms;

use super::super::Chargement;
use super::*;
use crate::ailleurs::tout_oublier;
use crate::exterieur::{self, Exterieur, Fictif};
use crate::liste::message;
use crate::navigation::decrit::{OngletDecrit, RangeeDecrite};
use crate::ouvriers::{Lecture, abaisser_la_limite_a_plat};
use recif_core::selection::Modificateurs;
use recif_core::session::OngletRetenu;
use std::time::Instant;

/// Des noms qui, joints à un dossier de ce PC, y viseraient autre chose, ou en sortiraient.
const PIEGES: [&[u8]; 9] = [
    b"notes.txt",
    b"a\\b",
    b"..\\..\\Windows",
    b"C:",
    b"C:\\Windows",
    b"\\\\machine\\partage",
    b"CON",
    b"fin.",
    b"\xff\xfe",
];

thread_local! {
    /// Celle de l'appli, qu'un essai avance.
    static HEURE: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

fn attendre(duree: Duration) {
    HEURE.set(HEURE.get() + duree);
}

struct Essai {
    panneau: Panneau,
    fictif: Rc<Fictif>,
    lectures: Receiver<Lecture>,
}

fn lieu(fictif: &Fictif, chemin: &str) -> LieuDistant {
    LieuDistant {
        hote: fictif.lieux.serveur("alpha"),
        chemin: CheminDistant::new(chemin).unwrap(),
    }
}

fn element(nom: &[u8], genre: Genre) -> Entree {
    let element = EntreeDistante {
        nom: NomDistant::new(nom).unwrap(),
        etat: Etat {
            genre,
            ..Etat::default()
        },
        cible: None,
    };
    element.en_liste(date_locale_de_ms)
}

impl Essai {
    /// Un onglet dans `/srv/app`, d'où l'on voit un fichier et un dossier par piège.
    fn nouveau() -> Self {
        let fictif = Rc::new(Fictif::default());
        exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
        tout_oublier();
        horloge::poser(Rc::new(|| HEURE.get()));
        let (envoi, lectures) = mpsc::channel();
        let retour = Arc::new(move |lecture| {
            let _ = envoi.send(lecture);
        });
        let mut panneau = Panneau::new(retour);
        panneau.aller_a(Lieu::ailleurs(lieu(&fictif, "/srv/app")));
        let genres = [Genre::Fichier, Genre::Dossier].into_iter().cycle();
        let elements = PIEGES.iter().zip(genres);
        panneau.montrer_ailleurs(elements.map(|(nom, genre)| element(nom, genre)).collect());
        assert_eq!(panneau.contenu().entrees().len(), PIEGES.len());
        Self {
            panneau,
            fictif,
            lectures,
        }
    }

    fn noms(&self) -> Vec<OsString> {
        let contenu = self.panneau.contenu();
        contenu.entrees().iter().map(|e| e.nom.clone()).collect()
    }
}

/// Tout ce qui fait d'un nom de la liste un chemin de ce PC, dans tous les états où la liste peut être.
#[test]
fn ailleurs_aucun_nom_ne_devient_un_chemin_de_windows() {
    let mut e = Essai::nouveau();
    let noms = e.noms();
    let face = Panneau::new(Arc::new(|_| {}));
    for recherche in [None, Some("n"), Some("")] {
        if let Some(texte) = recherche {
            e.panneau.filtrer(texte);
            // Rien n'y mène, même demandé.
            e.panneau.porter_la_recherche(Portee::Partout);
        }
        assert_eq!(e.panneau.base_des_noms(), None);
        assert_eq!(e.panneau.dossier(), None);
        assert_eq!(e.panneau.dossier_de_l_onglet(), None);
        for nom in &noms {
            assert_eq!(e.panneau.chemin_de(nom), None, "{nom:?}");
        }
        let copie = EffetsDepot::COPIE;
        assert!(e.panneau.refus_vers(&noms, &face, copie).is_none());
        // Il reçoit des copies, par son lieu.
        assert!(e.panneau.peut_recevoir_ailleurs());
        let rangs = e.panneau.contenu().entrees().len();
        for rang in 0..rangs {
            let glisse = e.panneau.preparer_glisser(rang);
            assert_eq!(glisse, Vec::<PathBuf>::new(), "{rang}");
            assert_eq!(e.panneau.arrivee(Some(rang)), None, "{rang}");
            assert_eq!(e.panneau.emplacement_du_choix(), None, "{rang}");
        }
        assert_eq!(e.panneau.arrivee(None), None);
        assert_eq!(e.panneau.chemin_de(OsStr::new(r"C:\Windows")), None);
    }
    // Une recherche « Partout » venue d'une session abîmée n'y change rien : ses résultats seraient de ce PC.
    e.panneau.resultats = Some(super::super::Resultats::de(Recherche {
        texte: "n".into(),
        portee: Portee::Partout,
        ..Recherche::default()
    }));
    for nom in &noms {
        assert_eq!(e.panneau.chemin_de(nom), None, "« Partout » : {nom:?}");
    }
}

#[test]
fn un_onglet_distant_ne_lit_rien_de_ce_pc() {
    let mut e = Essai::nouveau();
    e.panneau.actualiser();
    e.panneau.filtrer("n");
    e.lire_pour_de_vrai();
    assert!(e.fictif.dossiers_lus.borrow().is_empty());
    // Ni ce qui bouge sur ce PC.
    let suivis = [
        ("notes.txt".into(), r"E:\b".into()),
        ("".into(), r"E:\".into()),
    ];
    assert!(!e.panneau.chemins_deplaces(&Deplacements::de(&suivis)));
}

#[test]
fn on_remonte_jusqu_a_la_racine_et_on_revient() {
    let mut e = Essai::nouveau();
    let ici = |e: &Essai| e.panneau.lieu_distant().unwrap().chemin.affiche();
    assert_eq!(e.panneau.titre(), "app");
    assert!(e.panneau.a_un_parent() && e.panneau.parent());
    assert_eq!(ici(&e), "/srv");
    assert_eq!(e.panneau.historique.actuel().unwrap().choix, ["app"]);
    assert!(e.panneau.parent());
    assert_eq!((ici(&e).as_str(), &*e.panneau.titre()), ("/", "alpha"));
    assert!(!e.panneau.a_un_parent() && !e.panneau.parent());
    assert!(e.panneau.precedent() && e.panneau.precedent());
    assert_eq!(ici(&e), "/srv/app");
    // Un dossier de ce PC, puis le retour : l'onglet n'a pas perdu sa place.
    e.panneau.aller(&PathBuf::from(r"C:\nulle part"));
    assert!(e.panneau.lieu_distant().is_none());
    assert!(e.panneau.precedent());
    assert_eq!(ici(&e), "/srv/app");
}

/// L'affichage s'y règle, mais aucun dossier de ce PC ne le retient.
#[test]
fn le_tri_ne_se_retient_pas() {
    let mut e = Essai::nouveau();
    let avant = crate::vues::avec_retenues(|vues| vues.de(std::path::Path::new("")));
    let colonne = recif_core::tri::Colonne::Taille;
    e.panneau.trier_par(colonne);
    assert_eq!(e.panneau.tri().colonne, colonne);
    let apres = crate::vues::avec_retenues(|vues| vues.de(std::path::Path::new("")));
    assert_eq!(avant, apres);
}

impl Essai {
    /// Un onglet neuf à ce lieu, dont la lecture est partie.
    fn a(lieu: impl Into<Ailleurs>) -> Self {
        let mut e = Self::nouveau();
        e.panneau.aller_a(Lieu::ailleurs(lieu));
        e.lire(false);
        e
    }

    fn lire(&mut self, relecture: bool) {
        self.panneau.chargement = Some(Chargement {
            depuis: Instant::now(),
            relecture,
            lus: relecture.then(Vec::new),
        });
    }

    fn lot(&mut self, noms: &[&str]) {
        let entrees = noms
            .iter()
            .map(|nom| element(nom.as_bytes(), Genre::Fichier));
        let lot = Lecture::Lot {
            generation: self.panneau.generation,
            tri: self.panneau.tri(),
            entrees: entrees.collect(),
        };
        assert!(self.panneau.recevoir(lot));
    }

    fn finir(&mut self, resultat: Result<(), Panne>) -> bool {
        let generation = self.panneau.generation;
        let fin = Lecture::FinAilleurs {
            generation,
            resultat: resultat.map(|()| Lue::Entiere),
        };
        self.panneau.recevoir(fin)
    }
}

#[test]
fn la_fin_d_une_lecture_distante_dit_sa_panne() {
    let ici = lieu(&Fictif::default(), "/srv");
    let mut e = Essai::a(ici.clone());
    assert_eq!(message(&e.panneau), "", "elle lit encore");
    assert!(e.finir(Err(Panne::HoteInconnu)));
    assert!(!e.panneau.lit_encore());
    assert_eq!(e.panneau.panne(), Some(Panne::HoteInconnu));
    assert_eq!(message(&e.panneau), Panne::HoteInconnu.phrase());
    // Même quand une recherche est ouverte : rien n'a été cherché.
    e.panneau.filtrer("a");
    assert_eq!(message(&e.panneau), Panne::HoteInconnu.phrase());

    // Coupée en route, puis à la relecture : ce qui se montrait reste.
    let mut e = Essai::a(ici.clone());
    e.lot(&["a", "b"]);
    assert!(e.finir(Err(Panne::Coupee)));
    assert_eq!((e.noms().len(), message(&e.panneau)), (2, String::new()));
    e.lire(true);
    e.lot(&["c"]);
    assert!(e.finir(Err(Panne::Muet)));
    assert_eq!((e.noms().len(), e.panneau.panne()), (2, Some(Panne::Muet)));
    e.lire(true);
    e.lot(&["c"]);
    assert!(e.finir(Ok(())));
    assert_eq!((e.noms(), e.panneau.panne()), (vec!["c".into()], None));

    let mut e = Essai::a(ici);
    assert!(e.finir(Ok(())));
    assert_eq!(message(&e.panneau), "Ce dossier est vide");
    // Un autre dossier repart de zéro, et une réponse périmée se jette.
    let ancienne = e.panneau.generation;
    e.panneau
        .aller_a(Lieu::ailleurs(lieu(&Fictif::default(), "/etc")));
    e.lire(false);
    let resultat = Err(Panne::Coupee);
    let perimee = Lecture::FinAilleurs {
        generation: ancienne,
        resultat,
    };
    assert!(!e.panneau.recevoir(perimee) && e.panneau.lit_encore());
    assert_eq!(e.panneau.panne(), None);
}

/// La liste gardée malgré la panne se filtre comme une autre : ce qui n'y est pas n'est pas la faute de l'hôte.
#[test]
fn une_panne_ne_cache_pas_aucun_resultat() {
    let mut e = Essai::a(lieu(&Fictif::default(), "/srv"));
    e.lot(&["a", "b"]);
    assert!(e.finir(Ok(())));
    e.lire(true);
    assert!(e.finir(Err(Panne::Coupee)));
    e.panneau.filtrer("zzz");
    assert_eq!(e.noms(), Vec::<OsString>::new());
    assert_eq!(message(&e.panneau), "Aucun résultat dans ce dossier");
}

/// Recliquer sur son hôte quand on est déjà à son départ : un seul pas, et « Précédent » mène ailleurs.
#[test]
fn revenir_au_depart_ne_fait_pas_deux_pas() {
    let depart = lieu(&Fictif::default(), "/root");
    let mut e = Essai::a(depart.clone());
    assert!(e.finir(Ok(())));
    let pas = e.panneau.historique.pas().0.len();
    for _ in 0..2 {
        (e.panneau).aller_a(Lieu::ailleurs(Ailleurs::Depart(depart.hote.clone())));
        e.lire(false);
        let dit = Lecture::DepartAilleurs {
            generation: e.panneau.generation,
            lieu: depart.clone(),
        };
        assert!(e.panneau.recevoir(dit));
        let (historique, position) = e.panneau.historique.pas();
        assert_eq!((historique.len(), position), (pas, Some(pas - 1)));
        assert_eq!(e.panneau.lieu_distant(), Some(&depart));
    }
    assert!(e.panneau.precedent());
    assert_eq!(e.panneau.titre(), "app");
}

/// L'onglet va d'abord chez un hôte ; son dossier de départ prend la place du même pas.
#[test]
fn l_hote_dit_son_depart() {
    let depart = lieu(&Fictif::default(), "/root");
    let mut e = Essai::a(Ailleurs::Depart(depart.hote.clone()));
    let pas = e.panneau.historique.pas().0.len();
    assert_eq!(
        (e.panneau.titre().as_str(), e.panneau.lieu_distant()),
        ("alpha", None)
    );
    let dit = |lieu: LieuDistant, e: &Essai| Lecture::DepartAilleurs {
        generation: e.panneau.generation,
        lieu,
    };
    // Celui d'un autre n'est pas le sien.
    let autre = LieuDistant {
        hote: Fictif::default().lieux.serveur("beta"),
        ..depart.clone()
    };
    assert!(!e.panneau.recevoir(dit(autre, &e)));
    assert!(e.panneau.recevoir(dit(depart.clone(), &e)));
    assert_eq!(e.panneau.lieu_distant(), Some(&depart));
    assert_eq!(e.panneau.titre(), "root");
    let (historique, _) = e.panneau.historique.pas();
    assert_eq!(historique.len(), pas);
    assert_eq!(historique.last(), Some(&Lieu::ailleurs(depart.clone())));
    // La lecture continue, et un second départ n'y change rien.
    e.lot(&["a"]);
    assert!(!e.panneau.recevoir(dit(lieu(&e.fictif, "/etc"), &e)));
    assert!(e.finir(Ok(())));
    assert_eq!(e.panneau.lieu_distant(), Some(&depart));
}

/// Aucun n'a d'adresse : rien n'y a de chemin, rien n'y remonte, sauf des conteneurs à leur serveur, et la session retient le pas d'avant.
#[test]
fn un_lieu_sans_adresse_n_est_pas_un_dossier() {
    let fictif = Fictif::default();
    let telephone = fictif.lieux.telephone("SERIE-1", "Téléphone d'essai");
    for (sans_adresse, titre) in [
        (Ailleurs::Depart(telephone), "Téléphone"),
        (Ailleurs::QuelTelephone, "Téléphone"),
        (
            Ailleurs::Docker(Alias::new("alpha").unwrap()),
            "Docker · alpha",
        ),
    ] {
        let mut e = Essai::nouveau();
        e.fictif.lieux.telephone("SERIE-1", "Téléphone d'essai");
        e.panneau.aller_a(Lieu::ailleurs(sans_adresse.clone()));
        assert_eq!(e.panneau.base_des_noms(), None);
        assert_eq!(e.panneau.chemin_de("notes.txt".as_ref()), None);
        assert!(e.panneau.ne_cherche_qu_ici());
        assert_eq!(e.panneau.a_un_parent(), sans_adresse.docker().is_some());
        assert_eq!(e.panneau.titre(), titre);
        let colonne = recif_core::tri::Colonne::Taille;
        e.panneau.trier_par(colonne);
        assert_eq!(e.panneau.tri().colonne, colonne);

        let retenus = |onglet: OngletDecrit| RangeeDecrite::seul(onglet).retenue().onglets;
        let avant = lieu(&fictif, "/srv/app");
        assert_eq!(
            retenus(e.panneau.decrire()),
            [OngletRetenu::Ailleurs { ailleurs: avant }]
        );
        let seul = OngletDecrit {
            pas: vec![Lieu::ailleurs(sans_adresse)],
            ..OngletDecrit::default()
        };
        assert_eq!(
            retenus(seul)[0].dossier(),
            Some(PathBuf::new()),
            "aucun : la session l'écarte"
        );
    }
}

impl Essai {
    /// Un onglet sur ce lieu des faux hôtes que `poser` a remplis ; la lecture est partie.
    fn chez(poser: impl FnOnce(&Faux) -> Ailleurs) -> Self {
        let mut e = Self::nouveau();
        let lieu = poser(&e.fictif.lieux);
        e.panneau.aller_a(Lieu::ailleurs(lieu));
        e
    }

    /// Prend ce que l'hôte rend, jusqu'à ce que l'onglet n'attende plus rien.
    fn lire_pour_de_vrai(&mut self) {
        while self.panneau.lit_encore() || self.panneau.attend_la_place() {
            let lecture = self.lectures.recv_timeout(Duration::from_secs(60));
            self.panneau.recevoir(lecture.expect("une réponse"));
        }
    }

    fn montre(&self) -> Vec<String> {
        let noms = self.noms().into_iter();
        noms.map(|nom| nom.into_string().unwrap()).collect()
    }
}

fn lieu_chez(hote: &Hote, chemin: &str) -> LieuDistant {
    LieuDistant {
        hote: hote.clone(),
        chemin: CheminDistant::new(chemin).unwrap(),
    }
}

/// Le dossier de départ de « alpha », avec un dossier, deux fichiers et un nom caché.
fn alpha(faux: &Faux) -> Ailleurs {
    let hote = Hote::Serveur(Alias::new("alpha").unwrap());
    faux.dossier(&hote, "/root/jeux");
    for nom in ["b.txt", "a.txt", ".secret"] {
        faux.fichier(&hote, format!("/root/{nom}"), "abc");
    }
    faux.poser_la_place(
        &hote,
        Some(Place {
            total: 100 << 30,
            libre: 40 << 30,
        }),
    );
    Ailleurs::Depart(hote)
}

#[test]
fn un_dossier_distant_se_lit_comme_un_dossier() {
    jour::fixer(recif_core::groupes::Jour {
        annee: 2026,
        mois: 1,
        jour: 10,
    });
    let mut e = Essai::chez(alpha);
    e.lire_pour_de_vrai();
    let connexions = e.fictif.lieux.compte(Geste::Ouvrir);
    assert_eq!(e.montre(), ["jeux", "a.txt", "b.txt"], ".secret est caché");
    assert_eq!(e.panneau.titre(), "root");
    assert_eq!(e.panneau.lu_a(), Some("14:32"));
    assert_eq!(e.panneau.place_d_ailleurs().unwrap().libre, 40 << 30);
    assert_eq!(message(&e.panneau), "");
    assert_eq!(e.panneau.bouton_d_ailleurs(), None);
    // Le même dossier relu, puis un autre : la même connexion.
    e.panneau.actualiser();
    e.lire_pour_de_vrai();
    let jeux = e.panneau.dossier_distant_de(0).unwrap();
    assert_eq!(e.panneau.dossier_distant_de(1), None, "un fichier");
    e.panneau.aller_a(jeux);
    e.lire_pour_de_vrai();
    assert_eq!(message(&e.panneau), "Ce dossier est vide");
    assert_eq!(e.fictif.lieux.compte(Geste::Ouvrir), connexions);
}

/// Les fichiers cachés se montrent, et eux seuls en plus.
#[test]
fn un_nom_a_point_est_cache_comme_sur_ce_pc() {
    let avant = caches::montres();
    caches::montrer(true);
    let mut e = Essai::chez(alpha);
    e.lire_pour_de_vrai();
    let vus = e.montre();
    caches::montrer(avant);
    assert_eq!(vus, ["jeux", ".secret", "a.txt", "b.txt"]);
}

/// La connexion se dit après 400 ms, se laisse arrêter, et se réessaie.
#[test]
fn une_connexion_qui_dure_se_dit_et_s_arrete() {
    let mut e = Essai::nouveau();
    // « alpha » est peut-être déjà joint : le panneau en lit un dossier.
    let hote = e.fictif.lieux.serveur("beta");
    e.fictif.lieux.taire(&hote, true);
    (e.panneau).aller_a(Lieu::ailleurs(Ailleurs::Depart(hote.clone())));
    let etat = |e: &Essai| (message(&e.panneau), e.panneau.bouton_d_ailleurs());
    attendre(Duration::from_millis(399));
    assert_eq!(etat(&e), (String::new(), None));
    assert_eq!(
        e.panneau.attente_d_ailleurs(),
        Some(Duration::from_millis(1))
    );
    attendre(Duration::from_millis(1));
    let arreter = Some(BoutonDAilleurs::Arreter);
    assert_eq!(etat(&e), ("Connexion à beta…".into(), arreter));
    e.panneau.arreter_ailleurs();
    assert!(!e.panneau.lit_encore());
    let reessayer = Some(BoutonDAilleurs::Reessayer);
    assert_eq!(etat(&e), (Panne::Arretee.phrase().into(), reessayer));
    // L'hôte reparle : ce qui était parti ne se montre plus.
    e.fictif.lieux.taire(&hote, false);
    e.fictif.lieux.dossier(&hote, "/root/jeux");
    e.panneau.actualiser();
    e.lire_pour_de_vrai();
    assert_eq!((e.montre(), etat(&e).1), (vec!["jeux".to_owned()], None));
}

/// La phrase change quand l'hôte ouvre, si elle se montre déjà ; sinon rien ne se redessine.
#[test]
fn l_hote_joint_redessine_une_attente_montree() {
    let mut e = Essai::nouveau();
    let hote = Hote::Serveur(Alias::new("alpha").unwrap());
    e.fictif.lieux.taire(&hote, true);
    (e.panneau).aller_a(Lieu::ailleurs(Ailleurs::Depart(hote)));
    let joint = |e: &mut Essai| {
        let generation = e.panneau.generation;
        e.panneau.recevoir(Lecture::HoteJoint { generation })
    };
    assert!(!joint(&mut e));
    attendre(Duration::from_millis(400));
    assert!(joint(&mut e));
}

/// Chaque panne prend la place de la liste, avec « Réessayer » ; sauf la clé changée, que réessayer n'arrange pas, et un
/// serveur inconnu, que l'utilisateur accepte d'abord.
#[test]
fn chaque_panne_se_dit_avec_son_bouton() {
    let ici = lieu(&Fictif::default(), "/srv");
    for &panne in Panne::TOUTES {
        let mut e = Essai::a(ici.clone());
        assert!(e.finir(Err(panne)));
        assert_eq!(message(&e.panneau), panne.phrase());
        let bouton = match panne {
            Panne::CleChangee => None,
            Panne::HoteInconnu => Some(BoutonDAilleurs::OuvrirUnTerminal),
            _ => Some(BoutonDAilleurs::Reessayer),
        };
        assert_eq!(e.panneau.bouton_d_ailleurs(), bouton, "{panne:?}");
        assert_eq!(e.panneau.note_d_ailleurs(), None);
    }
}

/// Une liste lue à demi reste ; la barre d'état dit alors ce qui l'a coupée, et rien n'est relu deux fois.
#[test]
fn une_liste_coupee_reste_et_se_dit() {
    let mut e = Essai::chez(|faux| {
        let depart = alpha(faux);
        faux.par_lots_de(1);
        faux.couper_la_liste_apres(&depart.hote().unwrap(), 2, Panne::Coupee);
        depart
    });
    e.lire_pour_de_vrai();
    assert!((1..=2).contains(&e.montre().len()), "{:?}", e.montre());
    assert_eq!(
        (message(&e.panneau), e.panneau.bouton_d_ailleurs()),
        (String::new(), None)
    );
    assert_eq!(e.panneau.lu_a(), None);
    assert_eq!(
        e.panneau.note_d_ailleurs().unwrap(),
        "La connexion s'est coupée."
    );
    e.panneau.actualiser();
    e.lire_pour_de_vrai();
    assert_eq!((e.montre().len(), e.panneau.note_d_ailleurs()), (3, None));
}

/// Réveillé, l'onglet repart de rien : ce qu'il lit à demi n'est pas la liste entière d'avant.
#[test]
fn une_liste_relue_de_rien_oublie_l_heure_d_avant() {
    let mut e = Essai::chez(alpha);
    e.lire_pour_de_vrai();
    assert!(e.panneau.lu_a().is_some());
    let hote = Hote::Serveur(Alias::new("alpha").unwrap());
    e.fictif.lieux.par_lots_de(1);
    (e.fictif.lieux).couper_la_liste_apres(&hote, 2, Panne::Coupee);
    e.panneau.endormir();
    e.panneau.reveiller();
    assert_eq!(e.panneau.lu_a(), None, "elle lit encore");
    e.lire_pour_de_vrai();
    assert!((1..=2).contains(&e.montre().len()), "{:?}", e.montre());
    assert_eq!(e.panneau.panne(), Some(Panne::Coupee));
    assert_eq!(e.panneau.lu_a(), None);
}

/// « Arrêter » reprend le geste : ni le réveil, ni un réglage, ni une copie de l'onglet ne rejoignent l'hôte.
#[test]
fn un_onglet_arrete_ne_se_reconnecte_pas_seul() {
    let mut e = Essai::nouveau();
    let hote = Hote::Serveur(Alias::new("alpha").unwrap());
    e.fictif.lieux.taire(&hote, true);
    (e.panneau).aller_a(Lieu::ailleurs(Ailleurs::Depart(hote)));
    e.panneau.arreter_ailleurs();
    let arrete = |e: &Essai, quoi: &str| {
        assert!(!e.panneau.lit_encore(), "{quoi}");
        assert_eq!(message(&e.panneau), Panne::Arretee.phrase(), "{quoi}");
    };
    e.panneau.endormir();
    e.panneau.reveiller();
    arrete(&e, "réveil");
    e.panneau.suivre_les_caches();
    arrete(&e, "fichiers cachés");
    assert!(!e.panneau.decrire().voulu_ailleurs);
    e.panneau.actualiser();
    assert!(e.panneau.lit_encore() && e.panneau.est_voulu_ailleurs());
}

/// Un hôte qui inventerait des éléments sans fin : la lecture s'arrête d'elle-même, et ce qu'elle a pris se montre.
#[test]
fn une_liste_sans_fin_a_un_plafond() {
    const LIMITE: usize = 5;
    let trop_grand = Some(TROP_GRAND.to_owned());
    for (cache, montres) in [(false, LIMITE), (true, 0)] {
        abaisser_la_limite_a_plat(LIMITE);
        let mut e = Essai::chez(|faux| {
            let depart = alpha(faux);
            let hote = &depart.hote().unwrap();
            faux.par_lots_de(3);
            for n in 0..20 {
                let point = if cache { "." } else { "" };
                faux.fichier(hote, format!("/srv/tout/{point}{n:02}"), "");
            }
            lieu_chez(hote, "/srv/tout").into()
        });
        e.lire_pour_de_vrai();
        assert_eq!(e.montre().len(), montres);
        assert_eq!((e.panneau.panne(), e.panneau.lu_a()), (None, None));
        match cache {
            false => assert_eq!(e.panneau.note_d_ailleurs(), trop_grand),
            true => assert_eq!(message(&e.panneau), TROP_GRAND),
        }
        // Relu, il montre le même début, et la session sert encore.
        let ouvertes = e.fictif.lieux.compte(Geste::Ouvrir);
        e.panneau.actualiser();
        e.lire_pour_de_vrai();
        assert_eq!(e.montre().len(), montres);
        assert_eq!(e.fictif.lieux.compte(Geste::Ouvrir), ouvertes);
    }
    // Juste à la limite, rien ne manque.
    abaisser_la_limite_a_plat(LIMITE);
    let mut e = Essai::chez(|faux| {
        let depart = alpha(faux);
        faux.fichier(&depart.hote().unwrap(), "/root/c.txt", "");
        depart
    });
    e.lire_pour_de_vrai();
    assert_eq!((e.montre().len(), e.panneau.note_d_ailleurs()), (4, None));
    assert!(e.panneau.lu_a().is_some());
}

/// Un lien cassé se dit comme un lien qui tourne en rond : il est là, et ne mène nulle part.
#[test]
fn un_lien_qui_ne_mene_nulle_part_ne_s_ouvre_pas() {
    let mut e = Essai::chez(|faux| {
        let depart = alpha(faux);
        let hote = &depart.hote().unwrap();
        faux.lien(hote, "/srv/liens/boucle", "boucle");
        faux.lien(hote, "/srv/liens/casse", "/parti");
        lieu_chez(hote, "/srv/liens").into()
    });
    e.lire_pour_de_vrai();
    assert_eq!(e.montre(), ["boucle", "casse"], "ils se montrent");
    assert_eq!(e.panneau.dossier_distant_de(0), None);
    assert_eq!(e.panneau.dossier_distant_de(1), None);
    // Par son adresse.
    let boucle = lieu_chez(
        &e.panneau.ailleurs().unwrap().hote().unwrap(),
        "/srv/liens/boucle",
    );
    e.panneau.aller_a(Lieu::ailleurs(boucle));
    e.lire_pour_de_vrai();
    assert_eq!(message(&e.panneau), "Ce lien ne mène nulle part.");
}

/// Une session morte pendant son repos se rouvre une fois, sans rien dire ; une neuve qui échoue le dit tout de suite.
#[test]
fn une_session_morte_se_rouvre_une_fois() {
    let hote = Hote::Serveur(Alias::new("alpha").unwrap());
    let mut e = Essai::chez(alpha);
    e.lire_pour_de_vrai();
    let connexions = e.fictif.lieux.compte(Geste::Ouvrir);
    let rouvertes = |e: &Essai| e.fictif.lieux.compte(Geste::Ouvrir) - connexions;
    e.fictif.lieux.rater(&hote, Geste::Lister, Panne::Coupee);
    e.panneau.actualiser();
    e.lire_pour_de_vrai();
    assert_eq!((rouvertes(&e), e.panneau.panne()), (1, None));
    // Deux fois de suite : c'est l'hôte.
    for _ in 0..2 {
        e.fictif.lieux.rater(&hote, Geste::Lister, Panne::Coupee);
    }
    e.panneau.actualiser();
    e.lire_pour_de_vrai();
    assert_eq!((rouvertes(&e), e.panneau.panne()), (2, Some(Panne::Coupee)));
    // Un refus n'est pas une session morte.
    e.fictif
        .lieux
        .rater(&hote, Geste::Lister, Panne::DroitRefuse);
    e.panneau.actualiser();
    e.lire_pour_de_vrai();
    assert_eq!(
        (rouvertes(&e), e.panneau.panne()),
        (3, Some(Panne::DroitRefuse))
    );
}

/// Aucun, un seul, plusieurs : la question ne reste que s'il y a de quoi choisir, et ce n'est jamais une ligne.
#[test]
fn quel_telephone() {
    let question = Ailleurs::QuelTelephone;
    let mut e = Essai::chez(|_| question.clone());
    assert_eq!(message(&e.panneau), "");
    e.lire_pour_de_vrai();
    assert_eq!(message(&e.panneau), Panne::AucunAppareil.phrase());

    let mut e = Essai::chez(|faux| {
        faux.telephone("SERIE-1", "Téléphone d'essai");
        question.clone()
    });
    let pas = |e: &Essai| e.panneau.historique.pas().0.len();
    let avant = pas(&e);
    e.lire_pour_de_vrai();
    assert_eq!(e.panneau.titre(), "sdcard");
    assert_eq!(pas(&e), avant, "la question a laissé sa place");

    let mut e = Essai::chez(|faux| {
        faux.telephone("SERIE-1", "Téléphone d'essai");
        let ferme = faux.telephone("SERIE-2", "Autre téléphone");
        faux.fermer(&ferme, Some(Panne::NonAutorise));
        question.clone()
    });
    e.lire_pour_de_vrai();
    assert_eq!(message(&e.panneau), "Quel téléphone ?");
    assert_eq!(e.panneau.bouton_d_ailleurs(), None);
    assert!(e.noms().is_empty());
    let panne = |rang: usize| e.panneau.telephones()[rang].panne;
    assert_eq!((panne(0), panne(1)), (None, Some(Panne::NonAutorise)));
    assert!(!e.panneau.choisir_le_telephone(2));
    assert!(e.panneau.choisir_le_telephone(0));
    e.lire_pour_de_vrai();
    assert_eq!(e.panneau.titre(), "sdcard");
    assert!(e.panneau.telephones().is_empty());
}

/// `C:` et `C:foo` sont deux noms d'un même dossier, pas un disque et ce qu'il contient.
#[test]
fn tout_le_choix_part() {
    let mut e = Essai::nouveau();
    let elements = [&b"C:"[..], b"C:foo", b"C:\\bar"];
    let elements = elements.map(|nom| element(nom, Genre::Dossier));
    e.panneau.montrer_ailleurs(elements.to_vec());
    e.panneau
        .choisir(|choix, entrees| choix.choisir_ces(entrees, &[0, 1, 2]));
    assert_eq!(e.panneau.cibles().len(), 3);
}

/// Le champ rend l'octet qu'il ne sait pas montrer ; l'avis d'un nom perdu, lui, le montre.
#[test]
fn le_champ_de_renommage_garde_les_octets() {
    let mut e = Essai::nouveau();
    let nom = NomDistant::new(b"a\\b\xff\n.txt").unwrap();
    e.panneau
        .montrer_ailleurs(vec![element(nom.octets(), Genre::Fichier)]);
    e.panneau.choisir(|choix, entrees| {
        choix.cliquer(entrees, 0, Modificateurs::default());
    });
    let (champ, _) = e.panneau.commencer_renommage().unwrap();
    assert!(champ.starts_with("a\\b") && !champ.contains(['\n', '\u{FFFD}']));
    let relu = recif_core::distant::noms::depuis_la_saisie(&champ);
    assert_eq!(relu, Some(nom.clone()));
    e.panneau.montrer_ailleurs(Vec::new());
    assert_eq!(e.panneau.prendre_renommage_perdu(), Some(nom.affiche()));
}
