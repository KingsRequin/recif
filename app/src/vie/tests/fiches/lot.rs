//! Renommer en lot, par la boîte : ce que ses champs montrent, ce qu'elle laisse partir, et le dossier qui change
//! derrière elle.

use recif_ui::{GenreBoite, RenommageEnLot};
use slint::Model;

use super::*;
use crate::liaison::essais::relire;
use crate::liaison::outils::essais::{changer_pour_un_essai, lectures_ici, prevus_ici};

/// Un vrai dossier de ces fichiers, montré, la fenêtre ayant le clavier.
fn dans_un_dossier(noms: &[&str]) -> Essai {
    let e = Essai::neuf();
    for nom in noms {
        fs::write(e.banc.chemin("e").join(nom), "").unwrap();
    }
    e.geste(|p| p.invoke_activer_onglet(UN, 1));
    (e.ui.window()).dispatch_event(WindowEvent::WindowActiveChanged(true));
    e
}

/// Le même, la boîte ouverte sur `rangs`.
fn sur(noms: &[&str], rangs: &[i32]) -> Essai {
    let e = dans_un_dossier(noms);
    e.choisir(rangs);
    e.touche(Key::F2);
    assert!(e.boite_du_lot());
    e
}

const PLAGE: [&str; 4] = ["a.jpg", "autre.jpg", "b.jpg", "c.jpg"];

impl Essai {
    fn lot(&self) -> RenommageEnLot<'_> {
        self.ui.global::<RenommageEnLot>()
    }

    fn boite_du_lot(&self) -> bool {
        self.ui.global::<Boites>().get_genre() == GenreBoite::Lot
    }

    /// Chaque ligne : son nom d'avant, et celui d'après s'il change.
    fn lignes(&self) -> Vec<(String, String)> {
        let lignes = self.lot().get_lignes();
        let ligne = |l: recif_ui::LigneDuLot| {
            let avant = format!("{}{}", l.avant, l.fin_avant);
            (avant, format!("{}{}{}", l.nom, l.fin_nom, l.extension))
        };
        lignes.iter().map(ligne).collect()
    }

    fn apres(&self) -> Vec<String> {
        self.lignes().into_iter().map(|(_, apres)| apres).collect()
    }

    /// Met ce modèle, sans laisser tourner la boucle.
    fn poser_le_modele(&self, modele: &str) {
        self.lot().set_modele(modele.into());
        self.lot().invoke_changer();
    }

    fn remplacer(&self, cherche: &str, par: &str) {
        self.lot().set_cherche(cherche.into());
        self.lot().set_par(par.into());
        self.lot().invoke_changer();
        self.tourner();
    }

    fn renommer(&self) {
        self.lot().invoke_renommer();
        self.tourner();
    }

    /// Les noms des renommages partis, tous du dossier montré.
    fn renommes(&self) -> Vec<(String, String)> {
        let dossier = self.reel("e");
        let nom = |c: &Path| {
            let parent = fs::canonicalize(c.parent().unwrap()).unwrap();
            assert_eq!(parent, fs::canonicalize(&dossier).unwrap());
            c.file_name().unwrap().to_str().unwrap().to_owned()
        };
        let demandes = self.demandes();
        let paires = demandes.iter().flat_map(|d| match d {
            Demande::RenommerEnLot { paires } => paires.clone(),
            autre => panic!("{autre:?}"),
        });
        paires.map(|(a, b)| (nom(&a), nom(&b))).collect()
    }
}

fn couples(noms: &[(&str, &str)]) -> Vec<(String, String)> {
    let couple = |&(a, b): &(&str, &str)| (a.to_owned(), b.to_owned());
    noms.iter().map(couple).collect()
}

#[test]
fn f2_sur_plusieurs_ouvre_la_boite() {
    let e = dans_un_dossier(&PLAGE);
    e.choisir(&[0]);
    e.touche(Key::F2);
    assert!(!e.boite_ouverte(), "un seul se renomme dans la liste");
    assert_eq!(e.ui.get_rang_edite(), 0);
    e.presser(Key::Escape);

    e.choisir(&[0, 2]);
    e.touche(Key::F2);
    assert!(e.boite_du_lot());
    assert_eq!(e.ui.get_rang_edite(), -1);
    let lot = e.lot();
    assert_eq!(lot.get_titre(), "Renommer 2 éléments");
    assert_eq!(
        (lot.get_modele(), lot.get_depart()),
        ("".into(), "1".into())
    );
    assert_eq!(lot.get_extensions(), ".jpg");
    assert_eq!(e.lignes(), couples(&[("a.jpg", ""), ("b.jpg", "")]));
    assert_eq!(
        (lot.get_bouton(), lot.get_pret()),
        ("Renommer".into(), false)
    );
    e.renommer();
    assert!(e.boite_du_lot() && e.demandes().is_empty(), "rien à faire");
}

/// Le clavier seul : le nom se tape, Entrée renomme, et la liste reprend le clavier.
#[test]
fn le_clavier_remplit_renomme_et_revient_a_la_liste() {
    let e = sur(&PLAGE, &[0, 2, 3]);
    for lettre in ["P", "#"] {
        e.presser(lettre);
    }
    assert_eq!(e.apres(), ["P1.jpg", "P2.jpg", "P3.jpg"]);
    // Le départ, tout choisi : des chiffres seulement.
    e.presser(Key::Tab);
    for lettre in ["0", "x", "9"] {
        e.presser(lettre);
    }
    assert_eq!(e.lot().get_depart(), "09");
    assert_eq!(e.apres(), ["P09.jpg", "P10.jpg", "P11.jpg"]);
    assert_eq!(e.lot().get_bouton(), "Renommer 3 fichiers");
    // « Remplacer », « par », puis la casse, aux flèches.
    e.presser(Key::Tab);
    e.presser("P");
    e.presser(Key::Tab);
    for lettre in ["É", "t"] {
        e.presser(lettre);
    }
    assert_eq!(e.apres()[0], "Ét09.jpg");
    e.presser(Key::Tab);
    e.presser(Key::RightArrow);
    e.presser(Key::RightArrow);
    assert_eq!(e.apres()[0], "ÉT09.jpg");
    e.presser(Key::Return);
    assert!(!e.boite_ouverte());
    let attendus = [
        ("a.jpg", "ÉT09.jpg"),
        ("b.jpg", "ÉT10.jpg"),
        ("c.jpg", "ÉT11.jpg"),
    ];
    assert_eq!(e.renommes(), couples(&attendus));
    assert_eq!(e.demandes().len(), 1, "une seule opération");
    e.choisir(&[0]);
    e.presser(Key::DownArrow);
    assert_eq!(chemins_choisis(e.numero), [e.reel(r"e\autre.jpg")]);
}

/// Tab fait le tour, sans s'arrêter sur ce qui est éteint ou absent ; Maj+Tab dans l'autre sens.
#[test]
fn tab_fait_le_tour_et_echap_renonce() {
    let e = sur(&PLAGE, &[0, 2]);
    // Rien ne change : nom, départ, remplacer, par, casse, liste, « Annuler », puis le nom.
    let tour = |pas: usize, touche: Key| {
        for _ in 0..pas {
            e.presser(touche);
        }
    };
    tour(7, Key::Tab);
    e.presser("x");
    assert_eq!(e.lot().get_modele(), "x");
    // En double : « Voir » s'ajoute, « Renommer » reste éteint.
    tour(8, Key::Tab);
    e.presser("y");
    assert_eq!(e.lot().get_modele(), "y", "tout choisi, donc remplacé");
    // Prêt : « Renommer » s'ajoute, « Voir » est parti.
    e.presser("#");
    tour(8, Key::Tab);
    e.presser("z");
    assert_eq!(e.lot().get_modele(), "z");
    tour(8, Key::Backtab);
    e.presser("w");
    assert_eq!(e.lot().get_modele(), "w");
    // Entrée sur « Annuler », puis Échap.
    tour(1, Key::Backtab);
    e.presser(Key::Return);
    assert!(!e.boite_ouverte());
    e.touche(Key::F2);
    assert_eq!(e.lot().get_modele(), "", "elle repart de zéro");
    e.presser("n");
    e.presser("#");
    e.presser(Key::Escape);
    assert!(!e.boite_ouverte() && e.demandes().is_empty());
}

#[test]
fn un_nom_pris_eteint_le_bouton_et_dit_lequel() {
    let e = sur(&PLAGE, &[0, 2, 3]);
    e.remplacer("b", "autre");
    let lot = e.lot();
    assert_eq!(e.apres(), ["", "autre.jpg", ""]);
    assert!(!lot.get_pret());
    assert_eq!(lot.get_phrase(), "Déjà dans le dossier : autre.jpg");
    assert_eq!(lot.get_refusees().iter().collect::<Vec<_>>(), [1]);
    assert_eq!(lot.get_lignes().row_data(1).unwrap().refus, "Déjà pris");
    e.renommer();
    assert!(e.boite_du_lot() && e.demandes().is_empty());
    // Entrée montre le nom à corriger, sans rien renommer.
    e.presser(Key::Return);
    assert!(e.boite_du_lot() && e.demandes().is_empty());
    e.remplacer("b", "autres");
    assert!(lot.get_pret());
    assert_eq!(
        (lot.get_phrase(), lot.get_refusees().row_count()),
        ("".into(), 0)
    );
}

/// Le dossier change derrière la boîte : un nom se prend, se libère, un élément du lot s'en va.
#[test]
fn le_dossier_qui_change_refait_la_prevision() {
    let e = sur(&PLAGE, &[0, 2, 3]);
    let dossier = e.banc.chemin("e");
    let change = || {
        relire(e.numero, Cote::Premier);
        e.tourner();
    };
    e.poser_le_modele("n#");
    e.tourner();
    assert!(e.lot().get_pret());
    fs::write(dossier.join("N2.jpg"), "").unwrap();
    change();
    assert!(!e.lot().get_pret(), "pris par un nouveau venu");
    assert_eq!(e.lot().get_phrase(), "Déjà dans le dossier : n2.jpg");
    assert_eq!(e.lignes().len(), 3, "qui n'est pas du lot");
    fs::remove_file(dossier.join("N2.jpg")).unwrap();
    change();
    assert!(e.lot().get_pret());
    // L'ordre reste celui de l'ouverture, sans celui qui est parti.
    e.geste(|p| p.invoke_trier(UN, 0));
    fs::remove_file(dossier.join("b.jpg")).unwrap();
    change();
    assert_eq!(
        e.lignes(),
        couples(&[("a.jpg", "n1.jpg"), ("c.jpg", "n2.jpg")])
    );
    assert_eq!(e.lot().get_titre(), "Renommer 2 éléments");
    e.renommer();
    assert_eq!(
        e.renommes(),
        couples(&[("a.jpg", "n1.jpg"), ("c.jpg", "n2.jpg")])
    );
}

/// Plus aucun de ses éléments, ou un autre dossier : la boîte n'a plus d'objet.
#[test]
fn sans_ses_elements_la_boite_se_ferme() {
    let e = sur(&PLAGE, &[0, 2]);
    for nom in ["a.jpg", "b.jpg"] {
        fs::remove_file(e.banc.chemin("e").join(nom)).unwrap();
    }
    relire(e.numero, Cote::Premier);
    e.tourner();
    assert!(!e.boite_ouverte());
    e.choisir(&[0, 1]);
    e.touche(Key::F2);
    assert!(e.boite_du_lot());
    crate::liaison::essais::aller_pour_un_essai(
        e.numero,
        recif_core::historique::Lieu::sur(e.banc.chemin("a")),
    );
    relire(e.numero, Cote::Premier);
    e.tourner();
    assert!(!e.boite_ouverte());
    assert!(e.demandes().is_empty());
}

/// Une recherche « Ici » montre aussi ce qui est plus bas : ceux-là ne se renomment pas ensemble.
#[test]
fn un_resultat_d_un_sous_dossier_ne_se_renomme_pas_en_lot() {
    let e = dans_un_dossier(&PLAGE);
    fs::create_dir(e.banc.chemin(r"e\sous")).unwrap();
    let plus_bas = e.banc.chemin(r"e\sous\d.jpg");
    fs::write(&plus_bas, "").unwrap();
    e.fictif.indexes.borrow_mut().push(Entree {
        nom: e.reel(r"e\sous\d.jpg").into(),
        ..Entree::default()
    });
    e.geste(|p| p.invoke_filtrer(UN, "jpg".into()));
    e.choisir(&[0, 4]);
    e.touche(Key::F2);
    assert!(!e.boite_ouverte());
    assert_eq!(e.avis(), "Seulement des éléments du même dossier.");
    // Ceux du dossier même, oui.
    e.choisir(&[0, 2]);
    e.touche(Key::F2);
    assert!(e.boite_du_lot());
    e.remplacer("b", "autre");
    assert!(
        !e.lot().get_pret(),
        "même un nom que la recherche cacherait est pris"
    );
}

/// Dix mille fichiers, tous choisis.
fn de_dix_mille() -> Essai {
    let e = dans_un_dossier(&[]);
    let dossier = e.banc.chemin("e");
    for n in 0..10_000 {
        fs::File::create(dossier.join(format!("img{n:05}.jpg"))).unwrap();
    }
    relire(e.numero, Cote::Premier);
    e.tourner();
    e.texte("a", true, false);
    e
}

/// L'essai a cherché dans son dossier ; les relectures de ses gestes attendent.
fn parmi_des_resultats() -> Essai {
    let e = dans_un_dossier(&PLAGE);
    for nom in PLAGE {
        fs::write(e.banc.chemin("a").join(nom), "").unwrap();
    }
    fs::create_dir(e.banc.chemin(r"e\sous")).unwrap();
    fs::write(e.banc.chemin(r"e\sous\d.jpg"), "").unwrap();
    e.fictif.indexes.borrow_mut().push(Entree {
        nom: e.reel(r"e\sous\d.jpg").into(),
        ..Entree::default()
    });
    e.geste(|p| p.invoke_filtrer(UN, "jpg".into()));
    e.choisir(&[0, 2]);
    e.fictif.retenir_les_relectures.set(true);
    e.touche(Key::F2);
    assert!(!e.boite_ouverte(), "elle attend la relecture");
    e
}

/// Le dossier où l'on est passé entre-temps a des fichiers du même nom : ce ne sont pas ceux qu'on a choisis.
#[test]
fn passer_ailleurs_pendant_la_relecture_n_ouvre_rien() {
    let e = parmi_des_resultats();
    crate::liaison::essais::aller_pour_un_essai(
        e.numero,
        recif_core::historique::Lieu::sur(e.banc.chemin("a")),
    );
    relire(e.numero, Cote::Premier);
    e.tourner();
    e.fictif.finir_les_relectures(true);
    e.tourner();
    assert!(!e.boite_ouverte());
}

#[test]
fn un_second_f2_ne_vide_pas_la_boite_ouverte() {
    let e = parmi_des_resultats();
    e.fictif.retenir_les_relectures.set(false);
    e.touche(Key::F2);
    assert!(e.boite_du_lot());
    e.poser_le_modele("n#");
    e.tourner();
    // La relecture du premier F2 revient maintenant.
    e.fictif.finir_les_relectures(true);
    e.tourner();
    assert_eq!(e.lot().get_modele(), "n#");
    assert_eq!(e.apres(), ["n1.jpg", "n2.jpg"]);
}

/// Un fichier que la liste ne montre pas tient quand même son nom, même protégé par Windows.
#[test]
fn un_nom_pris_par_un_fichier_cache_se_voit() {
    const CACHE: u32 = 2;
    const SYSTEME: u32 = 4;
    let e = dans_un_dossier(&["a.jpg", "b.jpg", "N1.jpg", "n2.jpg"]);
    for (nom, attributs) in [("N1.jpg", CACHE), ("n2.jpg", CACHE | SYSTEME)] {
        recif_sys::attributs::poser(&e.banc.chemin("e").join(nom), attributs).unwrap();
    }
    relire(e.numero, Cote::Premier);
    e.tourner();
    e.choisir(&[0, 1]);
    e.touche(Key::F2);
    e.poser_le_modele("n#");
    e.tourner();
    let lot = e.lot();
    assert!(!lot.get_pret());
    assert_eq!(
        lot.get_phrase(),
        "2 noms à corriger. Pris par un fichier caché : n1.jpg"
    );
    assert_eq!(lot.get_lignes().row_data(1).unwrap().refus, "Fichier caché");
    e.poser_le_modele("m#");
    e.tourner();
    assert!(lot.get_pret());
}

/// Windows refuse un chemin de plus de 259 signes, son dossier compris.
#[test]
fn un_chemin_trop_long_se_voit() {
    let e = sur(&PLAGE, &[0, 2]);
    let dossier = e.reel("e").as_os_str().len();
    let place = 259 - dossier - r"\#.jpg".len();
    e.poser_le_modele(&format!("{}#", "x".repeat(place)));
    e.tourner();
    assert!(e.lot().get_pret());
    e.poser_le_modele(&format!("{}#", "x".repeat(place + 1)));
    e.tourner();
    assert!(!e.lot().get_pret());
    assert_eq!(e.lot().get_lignes().row_data(0).unwrap().refus, "Trop long");
}

/// Un téléchargement grossit dans le dossier : ses noms ne changent pas, « Renommer » ne clignote pas, et une lecture
/// à la fois suffit.
#[test]
fn un_fichier_qui_grossit_ne_derange_pas_la_boite() {
    let e = sur(&PLAGE, &[0, 2]);
    e.poser_le_modele("n#");
    e.tourner();
    lectures_ici();
    for _ in 0..5 {
        changer_pour_un_essai(e.numero, false);
        assert!(e.lot().get_pret());
    }
    while !liaison::au_repos(e.numero) {
        let travail = e.boucle.recv_timeout(Duration::from_secs(60)).unwrap();
        travail();
        assert!(e.lot().get_pret());
    }
    e.tourner();
    assert_eq!(
        lectures_ici(),
        2,
        "celle en cours, et une autre à son retour"
    );
}

/// Avant la première lecture, le bouton dit ce qu'il attend, quand il n'attend qu'elle.
#[test]
fn la_boite_dit_qu_elle_lit_le_dossier() {
    let e = dans_un_dossier(&PLAGE);
    e.choisir(&[0, 2]);
    let f2 = char::from(Key::F2).to_string();
    (e.ui).invoke_touche_liste(f2.as_str().into(), false, false, false, false, false);
    assert_eq!(e.lot().get_phrase(), "Aucun nom ne change.");
    e.poser_le_modele("n#");
    assert!(!e.lot().get_pret());
    assert_eq!(e.lot().get_phrase(), "Lecture du dossier…");
    e.poser_le_modele("n:#");
    assert!(e.lot().get_phrase().contains("Signe interdit"));
    e.poser_le_modele("n#");
    e.tourner();
    assert!(e.lot().get_pret());
    assert_eq!(e.lot().get_phrase(), "");
}

/// « Renommer » pressé quand le dossier vient de changer : l'utilisateur voit d'abord la nouvelle liste.
#[test]
fn rien_ne_part_d_une_liste_qui_vient_de_changer() {
    let e = sur(&PLAGE, &[0, 2, 3]);
    e.poser_le_modele("n#");
    e.tourner();
    fs::remove_file(e.banc.chemin("e").join("a.jpg")).unwrap();
    lectures_ici();
    relire(e.numero, Cote::Premier);
    while lectures_ici() == 0 {
        let travail = e.boucle.recv_timeout(Duration::from_secs(60)).unwrap();
        travail();
    }
    e.renommer();
    assert!(e.boite_du_lot() && e.demandes().is_empty());
    assert!(e.lot().get_pret());
    assert_eq!(
        e.lignes(),
        couples(&[("b.jpg", "n1.jpg"), ("c.jpg", "n2.jpg")])
    );
}

/// Le clic arrive avant que la boîte ait vu le changement : elle relit, et il part si la liste est restée la même.
#[test]
fn renommer_relit_d_abord_un_dossier_qui_a_change() {
    let e = sur(&PLAGE, &[0, 2]);
    e.poser_le_modele("n#");
    e.tourner();
    assert!(e.lot().get_pret());
    changer_pour_un_essai(e.numero, true);
    assert!(e.boite_du_lot() && !e.lot().get_pret());
    assert_eq!(e.lot().get_phrase(), "Lecture du dossier…");
    e.tourner();
    assert!(!e.boite_ouverte());
    assert_eq!(e.renommes().len(), 2);
}

/// « Renommer » pressé quand ce fichier vient d'arriver, avant que la boîte l'ait vu.
fn renommer_quand_arrive(nom: &str) -> Essai {
    let e = sur(&PLAGE, &[0, 2]);
    e.poser_le_modele("n#");
    e.tourner();
    fs::write(e.banc.chemin("e").join(nom), "").unwrap();
    changer_pour_un_essai(e.numero, true);
    e.tourner();
    e
}

#[test]
fn une_entree_part_apres_la_lecture_si_la_liste_reste_la_meme() {
    let e = renommer_quand_arrive("z.part");
    assert!(!e.boite_ouverte());
    assert_eq!(e.renommes().len(), 2);
}

#[test]
fn une_entree_ne_part_pas_si_la_lecture_change_la_liste() {
    let e = renommer_quand_arrive("n1.jpg");
    assert!(e.boite_du_lot() && e.demandes().is_empty());
    assert!(!e.lot().get_pret());
    assert_eq!(e.lot().get_phrase(), "Déjà dans le dossier : n1.jpg");
}

/// Une lettre tapée pendant l'attente : ce n'est plus ce que l'utilisateur a accepté.
#[test]
fn une_lettre_tapee_reprend_l_entree_en_attente() {
    let e = sur(&PLAGE, &[0, 2]);
    e.poser_le_modele("n#");
    e.tourner();
    changer_pour_un_essai(e.numero, true);
    e.poser_le_modele("m#");
    e.tourner();
    assert!(e.boite_du_lot() && e.demandes().is_empty() && e.lot().get_pret());
}

/// Plus rien à voir : le clavier passe de « Voir » à « Renommer ».
#[test]
fn le_clavier_quitte_voir_avec_le_dernier_refus() {
    let e = sur(&["a.jpg", "b.jpg", "n1.jpg"], &[0, 1]);
    e.poser_le_modele("n#");
    e.tourner();
    for _ in 0..6 {
        e.presser(Key::Tab);
    }
    e.presser(Key::Return);
    assert!(e.boite_du_lot() && e.demandes().is_empty(), "« Voir »");
    fs::remove_file(e.banc.chemin("e").join("n1.jpg")).unwrap();
    relire(e.numero, Cote::Premier);
    e.tourner();
    assert!(e.lot().get_pret());
    // L'espace n'agit que sur un bouton.
    e.presser(" ");
    assert_eq!(e.renommes().len(), 2);
}

/// Un gros lot se prévoit sur un ouvrier. Tant que la liste ne montre pas ce que disent les champs, rien ne part ;
/// la réponse d'une frappe dépassée ne se montre pas.
#[test]
fn dix_mille_noms_ne_tiennent_pas_le_fil() {
    let e = de_dix_mille();
    prevus_ici();
    e.touche(Key::F2);
    let lot = e.lot();
    assert_eq!(lot.get_titre(), "Renommer 10 000 éléments");
    assert_eq!(
        (lot.get_lignes().row_count(), lot.get_depart()),
        (10_000, "00001".into())
    );

    e.poser_le_modele("Vieux #");
    assert!(!lot.get_pret(), "la réponse n'est pas là");
    e.renommer_sans_attendre();
    e.poser_le_modele("Plage #");
    assert!(!lot.get_pret());
    assert!(e.boite_du_lot() && e.demandes().is_empty());
    let montrees = lot.get_prevision();
    e.tourner();
    assert!(lot.get_pret());
    assert_eq!(
        lot.get_prevision(),
        montrees + 1,
        "la dépassée ne s'est pas montrée"
    );
    assert_eq!(lot.get_lignes().row_data(9_999).unwrap().nom, "Plage 10000");
    // Une frappe reprise avant la réponse : la liste est déjà la bonne.
    e.poser_le_modele("Autre #");
    e.poser_le_modele("Plage #");
    assert!(lot.get_pret());
    e.tourner();
    assert!(lot.get_pret());
    assert_eq!(lot.get_lignes().row_data(0).unwrap().nom, "Plage 00001");
    assert_eq!(prevus_ici(), 0, "aucun nom prévu sur le fil");
    e.renommer();
    let renommes = e.renommes();
    assert_eq!(renommes.len(), 10_000);
    assert_eq!(renommes[9_999].1, "Plage 10000.jpg");
}

impl Essai {
    fn renommer_sans_attendre(&self) {
        self.lot().invoke_renommer();
    }
}

/// Ce que chaque geste coûte au fil de l'interface, et le plus long travail qui lui revient ensuite.
#[test]
#[ignore = "mesure : à lancer à la main, seule, en release"]
fn mesure_de_la_boite_sur_dix_mille() {
    let e = de_dix_mille();
    let mesurer = |quoi: &str, geste: &dyn Fn()| {
        let depuis = std::time::Instant::now();
        geste();
        let appel = depuis.elapsed();
        let mut pire = Duration::ZERO;
        while !liaison::au_repos(e.numero) {
            let travail = e.boucle.recv_timeout(Duration::from_secs(60)).unwrap();
            let depuis = std::time::Instant::now();
            travail();
            pire = pire.max(depuis.elapsed());
        }
        println!("{quoi} : {appel:.1?}, puis {pire:.1?} au plus");
        e.tourner();
    };
    let f2 = char::from(Key::F2).to_string();
    for tour in 0..3 {
        mesurer("F2", &|| {
            (e.ui).invoke_touche_liste(f2.as_str().into(), false, false, false, false, false);
        });
        for lettre in ["#", "P", "l", "a"] {
            let modele = format!("{lettre}{}", e.lot().get_modele());
            mesurer("une lettre", &|| e.poser_le_modele(&modele));
        }
        mesurer("Le dossier change", &|| {
            changer_pour_un_essai(e.numero, false)
        });
        if tour < 2 {
            mesurer("Annuler", &|| e.ui.global::<Boites>().invoke_renoncer());
        }
    }
    mesurer("Renommer", &|| e.lot().invoke_renommer());
}
