//! Les essais des deux panneaux d'une fenêtre : ouvrir et refermer le second, changer d'actif,
//! fermer leurs onglets, et ce que rapportent les ouvriers d'un côté comme de l'autre.

use recif_core::grille::Forme;

use super::*;
use crate::contenu::Defilement;

pub(super) mod decrit;
mod deplacer;
mod recherche;
mod sommeil;
mod vues;

/// Un défilement qui n'est pas celui de départ, avec la vue où il vaut.
const DEFILE: Defilement = Defilement {
    haut: 90.0,
    forme: Some(Forme {
        largeur: 640.0,
        cellule_min: 230.0,
        hauteur: 26.0,
        ecart_x: 8.0,
        ecart_y: 0.0,
        une_colonne: false,
    }),
    hauteur: 300.0,
};

/// Des dossiers d'essai, chacun avec ses fichiers, et une navigation sur le premier, lue.
struct Banc {
    _tmp: tempfile::TempDir,
    racine: PathBuf,
    nav: Navigation,
    reception: mpsc::Receiver<(u64, Evenement)>,
}

fn banc(dossiers: &[(&str, &[&str])]) -> Banc {
    let (_tmp, racine) = dossier_d_essai();
    for (dossier, fichiers) in dossiers {
        fs::create_dir_all(racine.join(dossier)).unwrap();
        for fichier in *fichiers {
            fs::write(racine.join(dossier).join(fichier), b"x").unwrap();
        }
    }
    let (envoi, reception) = mpsc::channel();
    let depart = racine.join(dossiers[0].0);
    let nav = Navigation::new(&depart, poste(1, &envoi));
    let mut banc = Banc {
        _tmp,
        racine,
        nav,
        reception,
    };
    banc.finir();
    banc
}

impl Banc {
    fn t(&self, chemin: &str) -> PathBuf {
        self.racine.join(chemin)
    }

    fn finir(&mut self) {
        finir(&mut self.nav, &self.reception);
    }

    /// F10, puis le second va à `dossier` et reste actif.
    fn en_double_sur(&mut self, dossier: &str) {
        self.nav.ouvrir_le_second();
        self.nav.activer_cote(Cote::Second);
        self.nav.aller(&self.racine.join(dossier));
        self.finir();
    }

    fn panneau(&self, cote: Cote) -> &Panneau {
        self.nav.rangee(cote).expect("panneau là").panneau()
    }

    fn noms(&self, cote: Cote) -> Vec<String> {
        let contenu = self.panneau(cote).contenu();
        let noms = contenu.entrees().iter();
        noms.map(|e| e.nom.to_str().unwrap().to_owned()).collect()
    }

    fn est_choisi(&self, cote: Cote, nom: &str) -> bool {
        let contenu = self.panneau(cote).contenu();
        contenu.selection.est_choisi(OsStr::new(nom))
    }
}

#[test]
fn le_second_s_ouvre_sur_le_dossier_montre_et_le_premier_reste_actif() {
    let mut b = banc(&[("a", &["f.txt"])]);
    assert!(!b.nav.double());
    assert!(b.nav.en_face().is_none());
    b.nav.ouvrir_le_second();
    assert!(b.nav.double());
    assert_eq!(b.nav.actif(), Cote::Premier);
    let en_face = b.nav.en_face().expect("le second");
    assert_eq!(en_face.emplacement(), b.t("a"));
    b.finir();
    assert_eq!(b.noms(Cote::Second), ["f.txt"]);
    // L'ouvrir deux fois ne change rien.
    let numero = b.nav.rangee(Cote::Second).unwrap().numero_onglet();
    b.nav.ouvrir_le_second();
    let rangee = b.nav.rangee(Cote::Second).unwrap();
    assert_eq!(rangee.numero_onglet(), numero);
}

#[test]
fn referme_quand_il_etait_actif_le_premier_reprend_l_actif() {
    let mut b = banc(&[("a", &[]), ("b", &[])]);
    b.en_double_sur("b");
    assert_eq!(b.nav.panneau().emplacement(), b.t("b"));
    b.nav.saisir();
    b.nav.fermer_le_second();
    assert_eq!(b.nav.actif(), Cote::Premier);
    assert_eq!(b.nav.panneau().emplacement(), b.t("a"));
    b.nav.ouvrir_le_second();
    let second = b.nav.rangee(Cote::Second).unwrap();
    assert!(second.saisie().is_none(), "sa saisie s'est fermée");
    b.finir();
}

#[test]
fn echanger_garde_l_actif_sur_son_dossier() {
    let mut b = banc(&[("a", &["f.txt"]), ("b", &["g.txt", "h.txt"]), ("c", &[])]);
    b.nav.echanger();
    assert_eq!(b.nav.panneau().emplacement(), b.t("a"), "rien en simple");
    // Deux onglets à gauche ; à droite, un seul, avec un choix, qui est l'actif.
    b.nav.nouvel_onglet_sur(&b.t("c"));
    b.nav.activer_onglet(0);
    b.en_double_sur("b");
    b.nav.cliquer(1, Modificateurs::default());
    b.nav.saisir();
    let rangee = |b: &Banc, cote| {
        let rangee = b.nav.rangee(cote).unwrap();
        let onglets: Vec<PathBuf> = rangee.panneaux().map(|p| p.emplacement().clone()).collect();
        (rangee.numero_onglet(), rangee.onglet_actif(), onglets)
    };
    let (un, deux) = (rangee(&b, Cote::Premier), rangee(&b, Cote::Second));
    let versions = |b: &Banc| Cote::TOUS.map(|c| b.nav.rangee(c).unwrap().version_chemin());
    let avant = versions(&b);

    b.nav.echanger();
    assert_eq!(b.nav.actif(), Cote::Premier, "l'actif suit son dossier");
    assert_eq!(rangee(&b, Cote::Premier), deux);
    assert_eq!(rangee(&b, Cote::Second), un);
    assert!(b.est_choisi(Cote::Premier, "h.txt"));
    assert_eq!(b.noms(Cote::Second), ["f.txt"], "sans rien relire");
    assert!(b.nav.rangee(Cote::Premier).unwrap().saisie().is_none());
    // Chaque côté recrée ses segments, même si leurs versions étaient égales.
    assert!(versions(&b).iter().all(|v| !avant.contains(v)));

    // Une lecture en cours suit son onglet.
    b.nav.panneau_mut().actualiser();
    b.nav.echanger();
    b.finir();
    assert_eq!(b.nav.actif(), Cote::Second);
    assert_eq!(b.noms(Cote::Second), ["g.txt", "h.txt"]);
}

#[test]
fn le_second_panneau_devient_l_unique() {
    let mut b = banc(&[("a", &[]), ("b", &["f.txt"])]);
    b.en_double_sur("b");
    b.nav.cliquer(0, Modificateurs::default());
    let version = b.nav.rangee(Cote::Premier).unwrap().version_chemin();
    // Le dernier onglet du premier se ferme, depuis l'autre : le second prend toute la place.
    let fermeture = b.nav.fermer_onglet_de(Cote::Premier, 0);
    assert_eq!(fermeture, Fermeture::Panneau);
    assert!(!b.nav.double());
    assert_eq!(b.nav.actif(), Cote::Premier);
    assert_eq!(b.nav.panneau().emplacement(), b.t("b"));
    assert!(b.est_choisi(Cote::Premier, "f.txt"), "tel qu'il était");
    assert!(!b.nav.panneau().lit_encore(), "sans relire");
    // Slint recrée les segments de ce côté : ils sont ceux d'un autre chemin.
    assert_ne!(b.nav.version_chemin(), version);
    // F10 rouvre un second panneau, neuf.
    b.nav.ouvrir_le_second();
    assert_eq!(b.nav.en_face().unwrap().emplacement(), b.t("b"));
    b.finir();
}

#[test]
fn le_dernier_onglet_du_second_finit_le_double() {
    let mut b = banc(&[("a", &[]), ("b", &[])]);
    b.en_double_sur("b");
    b.nav.nouvel_onglet();
    assert_eq!(
        b.nav.fermer_onglet_de(Cote::Second, 1),
        Fermeture::Onglet,
        "il lui en reste un"
    );
    assert_eq!(b.nav.fermer_onglet_de(Cote::Second, 0), Fermeture::Panneau);
    assert!(!b.nav.double());
    assert_eq!(b.nav.actif(), Cote::Premier);
    assert_eq!(b.nav.panneau().emplacement(), b.t("a"));
    // Fermé, il ne s'est pas endormi : F10 repart du dossier montré.
    b.nav.ouvrir_le_second();
    assert_eq!(b.nav.en_face().unwrap().emplacement(), b.t("a"));
    b.finir();
}

#[test]
fn le_dernier_de_tous_ferme_la_fenetre() {
    let mut b = banc(&[("a", &[]), ("b", &[])]);
    assert_eq!(b.nav.fermer_onglet_de(Cote::Premier, 0), Fermeture::Fenetre);
    // Les onglets endormis d'un second panneau refermé ne la retiennent pas.
    b.en_double_sur("b");
    b.nav.fermer_le_second();
    assert_eq!(b.nav.fermer_onglet_de(Cote::Premier, 0), Fermeture::Fenetre);
    assert_eq!(b.nav.panneau().emplacement(), b.t("a"), "il reste");
}

#[test]
fn une_lecture_va_a_son_cote_meme_inactif() {
    let mut b = banc(&[("a", &["a.txt"]), ("b", &["b.txt"])]);
    b.nav.ouvrir_le_second();
    b.nav.activer_cote(Cote::Second);
    b.nav.aller(&b.racine.join("b"));
    // On revient au premier avant que la lecture ait répondu.
    b.nav.activer_cote(Cote::Premier);
    let mut cotes = Vec::new();
    while b.panneau(Cote::Second).lit_encore() {
        let (_, evenement) = b.reception.recv_timeout(Duration::from_secs(30)).unwrap();
        let effets = b.nav.recevoir(evenement);
        if effets.liste {
            cotes.push(effets.cote);
        }
    }
    assert!(!cotes.is_empty());
    assert!(cotes.iter().all(|c| *c == Cote::Second), "{cotes:?}");
    assert_eq!(b.noms(Cote::Second), ["b.txt"]);
    assert_eq!(b.noms(Cote::Premier), ["a.txt"]);
    assert_eq!(b.nav.actif(), Cote::Premier);
}

#[test]
fn le_meme_dossier_des_deux_cotes_garde_deux_choix() {
    let mut b = banc(&[("a", &["1.txt", "2.txt"])]);
    b.nav.ouvrir_le_second();
    b.finir();
    b.nav.cliquer(0, Modificateurs::default());
    b.nav.activer_cote(Cote::Second);
    b.nav.cliquer(1, Modificateurs::default());
    b.nav.panneau_mut().trier_par(Colonne::Nom);
    assert!(b.est_choisi(Cote::Premier, "1.txt") && !b.est_choisi(Cote::Premier, "2.txt"));
    assert!(b.est_choisi(Cote::Second, "2.txt") && !b.est_choisi(Cote::Second, "1.txt"));
    assert_eq!(b.noms(Cote::Premier), ["1.txt", "2.txt"]);
    assert_eq!(b.noms(Cote::Second), ["2.txt", "1.txt"]);
    // Un fichier de plus : chacun le voit par sa propre surveillance.
    fs::write(b.t(r"a\3.txt"), b"x").unwrap();
    finir_que(&mut b.nav, &b.reception, |nav| {
        Cote::TOUS.iter().all(|c| {
            let panneau = nav.rangee(*c).unwrap().panneau();
            panneau.contenu().entrees().len() == 3
        })
    });
}

#[test]
fn un_dossier_disparu_d_un_cote_laisse_l_autre() {
    let mut b = banc(&[("a", &["a.txt"]), ("b", &["b.txt"])]);
    b.en_double_sur("b");
    b.nav.activer_cote(Cote::Premier);
    fs::remove_dir_all(b.t("b")).unwrap();
    finir_que(&mut b.nav, &b.reception, |nav| {
        nav.rangee(Cote::Second).unwrap().panneau().erreur == Some(ErreurListe::Introuvable)
    });
    assert_eq!(b.nav.actif(), Cote::Premier);
    assert_eq!(b.nav.panneau().erreur, None);
    assert_eq!(b.noms(Cote::Premier), ["a.txt"]);
}

#[test]
fn un_disque_parti_relit_chaque_cote_qui_le_montrait() {
    let mut b = banc(&[("a", &[])]);
    b.nav.ouvrir_le_second();
    b.nav.activer_cote(Cote::Second);
    b.nav.aller(Path::new(r"Q:\ailleurs"));
    b.finir();
    b.nav.activer_cote(Cote::Premier);
    // « Q: » reparaît : seul le second, en erreur, se relit, et la liaison le remontre.
    assert!(b.nav.volumes_changes(|_| true, &['Q']));
    assert!(b.panneau(Cote::Second).lit_encore());
    assert!(!b.panneau(Cote::Premier).lit_encore());
    b.finir();
}

#[test]
fn un_deplacement_suit_dans_les_deux_panneaux() {
    let mut b = banc(&[("a", &[]), ("z", &["f.txt"])]);
    b.nav.ouvrir_le_second();
    b.finir();
    assert!(
        b.nav
            .chemins_deplaces(&Deplacements::de(&[(b.t("a"), b.t("z"))]))
    );
    b.finir();
    for cote in Cote::TOUS {
        assert_eq!(b.panneau(cote).emplacement(), b.t("z"));
        assert_eq!(b.noms(cote), ["f.txt"]);
        let segments = b.nav.rangee(cote).unwrap().segments();
        assert_eq!(segments.last().unwrap().nom, "z");
    }
}

#[test]
fn changer_de_panneau_ferme_la_saisie_et_garde_la_recherche() {
    let mut b = banc(&[("a", &["1.txt", "2.txt"])]);
    b.nav.ouvrir_le_second();
    b.finir();
    b.nav.chercher(false);
    b.nav.filtrer("1");
    b.nav.activer_cote(Cote::Second);
    b.nav.saisir();
    b.nav.activer_cote(Cote::Premier);
    assert!(b.nav.rangee(Cote::Second).unwrap().saisie().is_none());
    assert_eq!(b.panneau(Cote::Premier).recherche().unwrap().texte, "1");
    assert_eq!(b.noms(Cote::Premier), ["1.txt"]);
    // Le menu du chemin se ferme aussi.
    derouler_le_dernier(&mut b.nav);
    b.nav.activer_cote(Cote::Second);
    assert!(b.nav.rangee(Cote::Premier).unwrap().menu().is_none());
    // Sans second panneau, il n'y a rien à activer.
    b.nav.fermer_le_second();
    b.nav.activer_cote(Cote::Second);
    assert_eq!(b.nav.actif(), Cote::Premier);
}

#[test]
fn une_fenetre_qui_recommence_n_a_qu_un_panneau() {
    let mut b = banc(&[("a", &[]), ("b", &[])]);
    b.en_double_sur("b");
    b.nav.suspendre();
    for cote in Cote::TOUS {
        assert!(!b.panneau(cote).surveille(), "{cote:?}");
    }
    b.nav.recommencer(&b.racine.join("a"));
    assert!(!b.nav.double());
    assert_eq!(b.nav.actif(), Cote::Premier);
    assert!(b.nav.seconde.is_none());
    b.finir();
}
