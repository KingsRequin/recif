//! Un son (R273, dessin D) : rien ne s'entend avant un clic, un seul média joue à la fois, et le
//! fichier se lit une fois. Où il se pose et ce qu'il montre sont dans `son/montre.rs`.

use super::*;
use crate::apercu::demandes::Echelle;

mod montre;

fn son(nom: &str) -> Sujet {
    Sujet::Fichier {
        element: element(nom, false),
        genre: Genre::Son,
    }
}

fn charger_le_son(nom: &str) -> OrdreLecteur {
    OrdreLecteur::Charger {
        chemin: chemin(&film(nom)).to_path_buf(),
        mode: ModeLecture::Son,
        hwnd: None,
        fond: FOND,
    }
}

impl Salle {
    /// Choisit le son `nom`, étiquettes et onde lues ; rend les ordres d'avant.
    fn choisir_le_son(&mut self, nom: &str) -> Vec<OrdreLecteur> {
        let ordres = self.choisir(&son(nom));
        self.b.finir_une_lecture();
        ordres
    }

    /// Le son `nom` joue.
    fn ou_joue(nom: &str) -> Self {
        let mut s = Self::nouvelle(Some((640, 360)));
        s.choisir_le_son(nom);
        assert_eq!(s.clic_sur_lire(), [charger_le_son(nom), Son(true)]);
        s
    }

    /// Le bouton Lire, puis ce que l'aperçu en fait.
    fn clic_sur_lire(&mut self) -> Vec<OrdreLecteur> {
        let mut ordres = self.b.apercu.lire_ou_pause(self.t);
        ordres.extend(self.ordres());
        ordres
    }

    fn lit(&self) -> bool {
        barre(self.b.apercu.etat()).lit
    }
}

#[test]
fn son_ne_demarre_pas_seul() {
    let mut s = Salle::nouvelle(None);
    s.choisir_le_son("chanson.mp3");
    s.t += ms(60_000);
    let (ordres, delai) = s.b.apercu.suivre_la_lecture(FOND, true, s.t);
    assert_eq!((ordres, delai), (vec![], None), "et rien ne tourne");
    let barre = barre(s.b.apercu.etat());
    assert!(!barre.lit && !barre.piste_active);
    assert_eq!(barre.temps, "0:00 / 0:08", "la durée de Windows");
}

#[test]
fn lecture_du_son_au_clic() {
    let mut s = Salle::nouvelle(None);
    s.choisir_le_son("chanson.mp3");
    // Sans fenêtre où dessiner : il n'en a pas besoin.
    assert!(s.b.apercu.lire_ou_pause(s.t).is_empty());
    let (ordres, delai) = s.b.apercu.suivre_la_lecture(FOND, false, s.t);
    assert_eq!(ordres, [charger_le_son("chanson.mp3"), Son(true)]);
    assert_eq!(delai, None);
    assert!(s.lit());
    s.dit(EvenementLecteur::PremiereImage);
    assert!(!s.b.apercu.etat().lecture.a_son_image(), "aucune fenêtre");
    assert_eq!(s.clic_sur_lire(), [Pause(true)]);
    assert!(!s.lit());
    assert_eq!(s.clic_sur_lire(), [Pause(false)]);
}

#[test]
fn un_son_apres_une_video_arrete_la_video() {
    let mut s = Salle::sur("a.mp4");
    s.b.apercu.basculer_son();
    assert_eq!(s.choisir_le_son("chanson.mp3"), [Arreter]);
    assert_eq!(
        s.clic_sur_lire(),
        [charger_le_son("chanson.mp3"), Son(true)]
    );
}

#[test]
fn une_video_apres_un_son_arrete_le_son() {
    let mut s = Salle::ou_joue("chanson.mp3");
    s.dit(EvenementLecteur::Position {
        secondes: 3.0,
        duree: 8.0,
    });
    assert_eq!(s.choisir(&film("a.mp4")), [Arreter]);
    assert_eq!(barre(s.b.apercu.etat()).temps, "0:00 / 0:08", "la sienne");
    assert_eq!(s.apres(DELAI), [charger("a.mp4")], "muette");
    assert!(!barre(s.b.apercu.etat()).son);
}

#[test]
fn un_son_s_arrete_des_qu_on_regarde_ailleurs() {
    // Un autre fichier, un autre dossier ou onglet, un clic dans le vide.
    for sujet in [
        photo("b.jpg"),
        Sujet::Dossier(element("Projets", true)),
        Sujet::Rien,
    ] {
        let mut s = Salle::ou_joue("chanson.mp3");
        s.b.montrer(&sujet);
        assert_eq!(s.ordres(), [Arreter], "{sujet:?}");
    }
    let mut s = Salle::ou_joue("chanson.mp3");
    assert_eq!(s.choisir_le_son("autre.mp3"), [Arreter]);
    assert!(s.apres(ms(1000)).is_empty(), "le suivant attend son clic");
    // Un aperçu fermé, une fenêtre réduite ; revenu, il ne repart pas.
    for (cachee, ordres) in [
        (Visibilite::Ferme, vec![Arreter]),
        (Visibilite::FenetreCachee, vec![Arreter, Liberer]),
    ] {
        let mut s = Salle::ou_joue("chanson.mp3");
        s.b.apercu.voir(cachee);
        assert_eq!(s.ordres(), ordres);
        s.b.apercu.voir(Visibilite::Vu);
        s.b.finir_une_lecture();
        s.b.finir_une_lecture();
        assert!(s.apres(ms(1000)).is_empty());
        assert!(!s.lit());
    }
}

#[test]
fn un_son_fini_se_libere_puis_se_relit() {
    let mut s = Salle::ou_joue("chanson.mp3");
    s.dit(EvenementLecteur::Fin);
    assert!(!s.lit());
    assert!(s.apres(ms(29_000)).is_empty());
    assert_eq!(s.apres(ms(1000)), [Liberer]);
    assert_eq!(
        s.clic_sur_lire(),
        [charger_le_son("chanson.mp3"), Son(true)]
    );
    // Avant les 30 s, il repart sans se recharger.
    s.dit(EvenementLecteur::Fin);
    assert_eq!(s.clic_sur_lire(), [Chercher(0.0), Pause(false)]);
}

#[test]
fn un_clic_sur_l_onde_y_va_une_fois_la_lecture_partie() {
    let mut s = Salle::nouvelle(None);
    s.choisir_le_son("chanson.mp3");
    assert!(s.b.apercu.aller_a(0.5, s.t).is_empty());
    s.clic_sur_lire();
    assert!(barre(s.b.apercu.etat()).piste_active);
    assert_eq!(s.b.apercu.aller_a(0.5, s.t), [Chercher(4.0)]);
}

#[test]
fn un_son_illisible_le_dit_et_ne_repart_pas_seul() {
    let mut s = Salle::ou_joue("chanson.mp3");
    s.dit(EvenementLecteur::Erreur);
    assert_eq!(s.ordres(), [Arreter]);
    let v = vue(s.b.apercu.etat());
    assert_eq!(v.message, "Aperçu impossible : le fichier est illisible.");
    assert_eq!(v.genre, GenreVue::Son);
    // Sa copie finit : il se relit, et attend un nouveau clic.
    s.b.montrer(&avec_taille(&son("chanson.mp3"), 9_000_000));
    s.b.finir_une_lecture();
    s.b.finir_une_lecture();
    assert!(s.apres(ms(1000)).is_empty());
    assert_eq!(vue(s.b.apercu.etat()).message, "");
    assert_eq!(s.clic_sur_lire().len(), 2);
}

/// Les étiquettes d'abord, l'onde ensuite, et chacune une fois, quoi que fasse la fenêtre.
#[test]
fn une_seule_lecture_des_etiquettes_puis_de_l_onde() {
    let mut s = Salle::nouvelle(None);
    s.b.montrer(&son("chanson.mp3"));
    let contenu = s.b.finir_une_lecture();
    assert_eq!(contenu.quoi.sorte(), Sorte::Contenu);
    assert!(s.b.apercu.etat().son_lu().is_some(), "montrées sans l'onde");
    assert!(s.b.apercu.etat().onde.is_none());
    let onde = s.b.debut();
    assert_eq!(onde.demande.quoi, Quoi::Onde);
    // Une autre taille de fenêtre, la vue en grand : rien ne se relit.
    s.b.apercu.carte(Some(carte((500, 300))), EN_GRAND, 1.0);
    s.b.apercu.zone(500.0, 300.0);
    assert!(!s.b.apercu.voulues.attend(Sorte::Contenu));
    // Une autre échelle ne refait que la pochette.
    s.b.apercu.carte(Some(carte((500, 300))), EN_GRAND, 1.5);
    let pochette = s.b.finir_une_lecture();
    onde.lacher();
    let reponse = s.b.reponse();
    s.b.apercu.recevoir(reponse);
    let Quoi::Contenu { echelle, .. } = pochette.quoi else {
        panic!("{pochette:?}");
    };
    assert_eq!(echelle, Echelle::new(1.5));
    assert!(matches!(s.b.apercu.etat().onde, Some(Ok(_))));
    assert!(s.b.apercu.attentes().is_empty());
    assert_eq!(s.b.releve().len(), 3);
}

/// La fenêtre passe sur un autre écran pendant la première lecture : la pochette se refait à la
/// réponse, une fois.
#[test]
fn une_echelle_changee_pendant_la_lecture_refait_la_pochette() {
    let mut s = Salle::nouvelle(None);
    s.b.montrer(&son("chanson.mp3"));
    s.b.apercu.carte(Some(carte(CADRE)), EN_GRAND, 1.5);
    s.b.finir_une_lecture();
    s.b.finir_une_lecture();
    s.b.finir_une_lecture();
    assert_eq!(
        s.b.apercu.etat().son_lu().unwrap().echelle,
        Echelle::new(1.5)
    );
    assert!(matches!(s.b.apercu.etat().onde, Some(Ok(_))));
    assert!(s.b.apercu.attentes().is_empty());
    assert_eq!(s.b.releve().len(), 3, "deux lectures, une onde");
}

/// Une relecture qui échoue (le fichier s'écrit) laisse l'onde montrée, comme les étiquettes (R314).
#[test]
fn une_onde_qui_ne_se_relit_pas_laisse_la_precedente() {
    let mut s = Salle {
        b: Banc::new(|demande| match demande.quoi {
            Quoi::Onde if demande.revision == 1 => Conduite::RetenueEnEchec,
            _ => Conduite::Son,
        }),
        t: Duration::ZERO,
        fond: FOND,
    };
    s.choisir_le_son("chanson.mp3");
    s.b.montrer(&avec_taille(&son("chanson.mp3"), 9_000_000));
    s.b.finir_une_lecture();
    let relue = s.b.finir_une_lecture();
    assert_eq!((relue.quoi, relue.revision), (Quoi::Onde, 1));
    assert!(matches!(s.b.apercu.etat().onde, Some(Ok(_))));
    // La suivante la remplace.
    s.b.montrer(&avec_taille(&son("chanson.mp3"), 9_500_000));
    s.b.finir_une_lecture();
    s.b.finir_une_lecture();
    assert!(matches!(s.b.apercu.etat().onde, Some(Ok(_))));
}

#[test]
fn sans_lecteur_un_son_ne_parle_pas_de_video() {
    let mut s = Salle::ou_joue("chanson.mp3");
    s.dit(EvenementLecteur::Absent);
    let v = vue(s.b.apercu.etat());
    assert_eq!(v.message, "Le lecteur de Récif est absent.");
    assert_eq!(v.genre, GenreVue::Son, "sous son onde");
}

/// Il se relit, étiquettes et onde, sans que la lecture s'interrompe (révise R314).
#[test]
fn un_son_change_se_relit_sans_s_interrompre() {
    let mut s = Salle::ou_joue("chanson.mp3");
    s.b.montrer(&avec_taille(&son("chanson.mp3"), 9_000_000));
    assert!(s.ordres().is_empty());
    // Changé encore pendant sa lecture : une seule relecture est retenue.
    s.b.montrer(&avec_taille(&son("chanson.mp3"), 9_500_000));
    s.b.montrer(&avec_taille(&son("chanson.mp3"), 9_600_000));
    let revisions: Vec<(Sorte, u64)> = (0..4)
        .map(|_| s.b.finir_une_lecture())
        .map(|d| (d.quoi.sorte(), d.revision))
        .collect();
    let (contenu, onde) = (Sorte::Contenu, Sorte::Onde);
    assert_eq!(
        revisions,
        [(contenu, 1), (onde, 1), (contenu, 2), (onde, 2)]
    );
    assert!(s.b.apercu.attentes().is_empty());
    assert!(s.ordres().is_empty() && s.lit());
}

/// Une vidéo de son seul, ou d'une pochette : mpv n'y trouve pas d'image.
#[test]
fn une_video_sans_image_se_presente_comme_un_son() {
    let mut s = Salle::sur("a.mp4");
    s.dit(EvenementLecteur::RienALire);
    assert_eq!(s.ordres(), [Arreter], "les 30 s s'arment");
    let contenu = s.b.finir_une_lecture();
    assert_eq!(
        (contenu.genre, contenu.quoi.sorte()),
        (Genre::Son, Sorte::Contenu)
    );
    assert_eq!(s.b.finir_une_lecture().quoi, Quoi::Onde);
    let v = vue(s.b.apercu.etat());
    assert_eq!((v.genre, v.message.as_str()), (GenreVue::Son, ""));
    assert_eq!(v.picto, Some("film"), "elle garde sa famille");
    assert!(matches!(
        s.b.apercu.etat().sujet,
        Sujet::Fichier {
            genre: Genre::Video,
            ..
        }
    ));
    assert!(s.apres(ms(1000)).is_empty(), "elle ne part pas seule");
    assert_eq!(s.clic_sur_lire(), [charger_le_son("a.mp4"), Son(true)]);
    // Aucun son non plus : cette fois, c'est un échec.
    s.dit(EvenementLecteur::RienALire);
    assert_eq!(s.ordres(), [Arreter]);
    assert!(vue(s.b.apercu.etat()).message.contains("illisible"));
}

#[test]
fn une_video_sans_image_changee_en_a_peut_etre_une() {
    let mut s = Salle::sur("a.mp4");
    s.dit(EvenementLecteur::RienALire);
    s.ordres();
    s.b.finir_une_lecture();
    s.b.finir_une_lecture();
    // Le même nom, une autre vidéo.
    let changee = avec_taille(&film("a.mp4"), 9_000_000);
    s.choisir(&changee);
    assert_eq!(s.apres(DELAI), [charger("a.mp4")]);
    // Une autre vidéo ne garde rien de celle-ci.
    s.dit(EvenementLecteur::RienALire);
    s.ordres();
    // La lecture de celle-ci, en route, peut s'inscrire après : seules comptent celles de l'autre.
    let autre = film("b.mp4");
    s.b.montrer(&autre);
    while s.b.apercu.etat().lu.is_none() {
        s.b.finir_une_lecture();
    }
    let genres: Vec<Genre> =
        s.b.releve()
            .iter()
            .filter(|d| d.chemin == chemin(&autre))
            .map(|d| d.genre)
            .collect();
    assert_eq!(genres, [Genre::Video]);
}
