//! Ce que la page de réglages fait de chaque geste, à la souris et au clavier, et ce qu'elle dit de ce qui ne va pas.

use std::time::{Duration, Instant};

use recif_core::pages::Couleur;
use recif_core::reglages::{Changement, ChoixDuTheme, Reglages};
use recif_core::vues::GenreVue;
use recif_ui::{GenreBoite, LigneDeReglage, ReglagesUi, SorteDeLigne, ZoneDeReglages};
use slint::{LogicalPosition, Model};

use super::*;
use crate::caches;
use crate::reglages;

const ATELIER: &str = r"favori.D:\Atelier";
const PHOTOS: &str = r"favori.D:\Images\Photos";
const MUSIQUE: &str = r"favori.E:\Musique";
const ONGLET: &str = "touche.nouvel_onglet";
const FAVORIS: [(&str, &str); 4] = [
    ("Atelier", r"D:\Atelier"),
    ("Photos", r"D:\Images\Photos"),
    ("Musique", r"E:\Musique"),
    ("Factures", r"D:\Documents\Factures"),
];

impl Essai {
    pub(super) fn page_de_reglages(&self) -> ReglagesUi<'_> {
        self.ui.global::<ReglagesUi>()
    }

    /// La page ouverte, le clavier sur cette ligne.
    pub(super) fn au_clavier_sur(cle: &str) -> Self {
        let e = Self::neuf();
        e.epingles(&FAVORIS.map(|(nom, chemin)| (nom, chemin.into())));
        e.ouvrir_les_reglages();
        e.viser(cle);
        e
    }

    pub(super) fn viser(&self, cle: &str) {
        let rang = self.montrer_la_ligne(cle) as i32;
        self.aller_a_la_rubrique(&self.rubrique());
        self.presser(Key::Tab);
        self.presser(Key::Home);
        while self.sous_le_clavier().0 != rang {
            self.presser(Key::DownArrow);
        }
    }

    pub(super) fn ligne_visee(&self) -> LigneDeReglage {
        let rang = self.sous_le_clavier().0;
        let lignes = self.page_de_reglages().get_lignes();
        lignes.row_data(rang as usize).unwrap()
    }

    fn ecrire(&self, texte: &str) {
        for lettre in texte.chars() {
            self.presser(lettre);
        }
    }

    fn disque_de_la_barre(&self, lettre: &str) -> (String, recif_ui::Famille) {
        let disques = self.ui.get_disques();
        let disque = disques.iter().find(|d| d.lettre == lettre).unwrap();
        (disque.nom.into(), disque.famille)
    }
}

fn theme() -> ChoixDuTheme {
    reglages::avec(|r| r.theme)
}

// ---- Le clavier ----

/// ← et → passent d'une valeur à l'autre sans faire le tour ; Entrée et Espace prennent la suivante, Suppr l'origine.
#[test]
fn le_clavier_change_un_choix() {
    let e = Essai::au_clavier_sur("theme");
    e.presser(Key::LeftArrow);
    assert_eq!(theme(), ChoixDuTheme::CommeWindows);
    for _ in 0..3 {
        e.presser(Key::RightArrow);
    }
    assert_eq!(theme(), ChoixDuTheme::Clair);
    assert!(e.ligne_visee().change);
    e.presser(Key::LeftArrow);
    assert_eq!(theme(), ChoixDuTheme::Sombre);
    e.presser(" ");
    assert_eq!(theme(), ChoixDuTheme::Clair);
    e.presser(Key::Return);
    assert_eq!(theme(), ChoixDuTheme::CommeWindows);
    e.presser(Key::RightArrow);
    e.presser(Key::Delete);
    assert_eq!(theme(), ChoixDuTheme::CommeWindows);
    assert!(!e.ligne_visee().change);
}

/// Alt+← est à la fenêtre, pas à la page : elle ne règle rien, et n'en laisse rien passer.
#[test]
fn une_touche_avec_un_modificateur_ne_regle_rien() {
    let e = Essai::au_clavier_sur("theme");
    let touches = [
        Key::RightArrow,
        Key::Return,
        Key::Space,
        Key::Delete,
        Key::Escape,
    ];
    for tenue in [Key::Alt, Key::Control, Key::Meta] {
        for touche in touches {
            e.avec(tenue, touche);
            assert!(e.boite_ouverte());
            assert_eq!(theme(), ChoixDuTheme::CommeWindows, "{tenue:?} {touche:?}");
        }
    }
    e.viser("caches");
    e.avec(Key::Alt, " ");
    e.avec(Key::Control, Key::Return);
    assert!(!caches::montres());
    e.presser(" ");
    assert!(caches::montres());
}

/// La flèche du retour à l'origine se joint par →, comme elle se clique.
#[test]
fn le_retour_a_l_origine_se_joint_au_clavier() {
    let e = Essai::au_clavier_sur("caches");
    e.presser(" ");
    e.presser(Key::RightArrow);
    assert_eq!(e.sous_le_clavier().1, 1);
    e.presser(" ");
    assert!(!caches::montres());
    assert_eq!(e.sous_le_clavier().1, 0, "la flèche est partie");
    e.presser(" ");
    let rang = e.montrer_la_ligne("caches") as i32;
    e.page_de_reglages().invoke_remettre(rang);
    e.tourner();
    assert!(!caches::montres());
}

#[test]
fn page_suivante_et_page_precedente_sautent_des_lignes() {
    let e = Essai::au_clavier_sur(ONGLET);
    let depart = e.sous_le_clavier().0;
    e.presser(Key::PageDown);
    assert!(e.sous_le_clavier().0 >= depart + 8);
    e.presser(Key::PageUp);
    assert_eq!(e.sous_le_clavier().0, depart);
}

/// La molette emmène la ligne du clavier hors de la page ; la touche suivante, même sans rien changer, la ramène.
#[test]
fn chaque_touche_remontre_la_ligne_du_clavier() {
    let e = Essai::au_clavier_sur(ONGLET);
    let position = LogicalPosition::new(500.0, 500.0);
    e.ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    // Le survol s'efface à mesure : la même image finit par revenir, ou jamais.
    let revient = |voulue: &slint::SharedPixelBuffer<slint::Rgba8Pixel>| {
        let debut = Instant::now();
        while debut.elapsed() < Duration::from_secs(5) {
            e.tourner();
            if e.ui.window().take_snapshot().unwrap().as_bytes() == voulue.as_bytes() {
                return true;
            }
        }
        false
    };
    let mut avant = e.ui.window().take_snapshot().unwrap();
    while !revient(&avant) {
        avant = e.ui.window().take_snapshot().unwrap();
    }
    let deux_pages = WindowEvent::PointerScrolled {
        position,
        delta_x: 0.0,
        delta_y: -900.0,
    };
    e.ui.window().dispatch_event(deux_pages);
    e.tourner();
    let emmenee = e.ui.window().take_snapshot().unwrap();
    let autres = (avant.as_slice().iter().zip(emmenee.as_slice())).filter(|(a, b)| a != b);
    assert!(autres.count() > 5000, "la page a défilé");
    let ou = e.sous_le_clavier();
    e.presser(Key::LeftArrow);
    assert_eq!(e.sous_le_clavier(), ou);
    assert!(revient(&avant), "la ligne n'est pas revenue");
}

/// Le lecteur d'écran lit ce que montre l'anneau : la rubrique, la ligne et son geste, ou « Fermer ».
#[test]
fn le_lecteur_d_ecran_suit_le_clavier() {
    let e = Essai::neuf();
    e.ouvrir_les_reglages();
    let lu = || e.page_de_reglages().get_lu();
    assert_eq!(lu(), 0);
    e.presser(Key::DownArrow);
    assert_eq!(lu(), 1);
    e.presser(Key::Tab);
    let mut lus = vec![lu()];
    for touche in [Key::DownArrow, Key::RightArrow, Key::DownArrow] {
        e.presser(touche);
        lus.push(lu());
    }
    assert_eq!(lus, [100, 200, 201, 300]);
    e.presser(Key::Tab);
    assert_eq!(lu(), 99);
}

// ---- Une ligne qui bouge ----

#[test]
fn un_element_qui_monte_garde_le_clavier() {
    let e = Essai::au_clavier_sur(MUSIQUE);
    let rang = e.sous_le_clavier().0;
    e.presser(Key::RightArrow);
    e.presser(" ");
    assert_eq!(e.sous_le_clavier(), (rang - 1, 1));
    assert_eq!(e.ligne_visee().cle, MUSIQUE);
    e.presser(" ");
    e.presser(Key::RightArrow);
    e.presser(" ");
    assert_eq!(e.ligne_visee().cle, MUSIQUE);
    assert_eq!(e.sous_le_clavier(), (rang - 1, 2));
}

/// Retirée, elle laisse le clavier à celle d'après, sous la ligne qui propose de la remettre.
#[test]
fn un_element_qui_part_laisse_le_clavier_a_sa_voisine() {
    let e = Essai::au_clavier_sur(ATELIER);
    let rang = e.sous_le_clavier().0;
    for _ in 0..3 {
        e.presser(Key::RightArrow);
    }
    e.presser(" ");
    assert_eq!(e.rang_de_la_ligne(ATELIER), None);
    assert_eq!(e.rang_de_la_ligne("retire"), Some(rang as usize));
    assert_eq!(e.sous_le_clavier(), (rang + 1, 0));
    assert_eq!(e.ligne_visee().cle, PHOTOS);
}

/// Sous le pointeur, une ligne montre ses gestes sans changer de hauteur : rien ne bouge au-dessus ni dessous.
#[test]
fn le_survol_ne_change_que_sa_ligne() {
    let e = Essai::neuf();
    e.ouvrir_les_reglages();
    e.aller_a_la_rubrique("Barre latérale");
    let image = || {
        e.tourner();
        e.ui.window().take_snapshot().unwrap()
    };
    let survoler = |x: f32, y: f32| {
        let position = LogicalPosition::new(x, y);
        (e.ui.window()).dispatch_event(WindowEvent::PointerMoved { position });
    };
    survoler(2.0, 2.0);
    let repos = image();
    let large = repos.width() as usize;
    let mut vues = 0;
    for y in (190..740).step_by(12) {
        survoler(700.0, y as f32);
        let survolee = image();
        let mut autres = (repos.as_slice().iter().zip(survolee.as_slice()).enumerate())
            .filter(|(_, (a, b))| a != b)
            .map(|(rang, _)| rang / large);
        let Some(premiere) = autres.next() else {
            continue;
        };
        let hauteur = autres.next_back().unwrap_or(premiere) - premiere;
        assert!(
            hauteur <= 60,
            "à y = {y} : {hauteur} lignes de l'image changent"
        );
        vues += 1;
    }
    assert!(vues > 10, "des lignes se survolent");
}

// ---- Un nom, une touche ----

#[test]
fn un_disque_se_renomme() {
    let e = Essai::au_clavier_sur("disque.D");
    let avant = e.disque_de_la_barre("D:");
    e.presser(Key::Return);
    assert!(e.page_de_reglages().get_nomme());
    e.presser("n");
    e.presser(Key::Escape);
    assert!(e.boite_ouverte() && !e.page_de_reglages().get_nomme());
    assert_eq!(e.disque_de_la_barre("D:"), avant, "Échap renonce");
    // Tout est choisi : ce qui s'écrit remplace.
    e.presser(Key::Return);
    e.ecrire("Mes dessins ");
    e.presser(Key::Return);
    assert_eq!(e.disque_de_la_barre("D:").0, "Mes dessins");
    assert_eq!(e.ligne_visee().libelle, "Mes dessins (D:)");
    // Fermer la page garde ce qui est écrit, comme un clic ailleurs.
    e.presser(Key::Return);
    e.ecrire("Croquis");
    e.page_de_reglages().invoke_aller(0);
    e.tourner();
    assert_eq!(e.disque_de_la_barre("D:").0, "Croquis");
    e.viser("disque.D");
    e.presser(Key::Return);
    e.ecrire("   ");
    e.presser(Key::DownArrow);
    assert_eq!(
        e.disque_de_la_barre("D:").0,
        "Croquis",
        "vide, rien ne change"
    );
    assert_ne!(
        e.ligne_visee().cle,
        "disque.D",
        "le clavier est passé à la suivante"
    );
}

/// « Réglages » ferme la page comme elle l'a ouverte, quelle que soit sa touche ; l'ancienne n'y fait plus rien.
#[test]
fn la_touche_de_la_page_la_ferme() {
    let e = Essai::neuf();
    let changer = |touche: Option<&str>| {
        let touche = touche.map(str::to_owned);
        reglages::changer(Changement::Raccourci("reglages".into(), touche));
        e.tourner();
    };
    e.ouvrir_les_reglages();
    e.avec(Key::Control, ",");
    assert!(!e.boite_ouverte());
    changer(Some("F9"));
    e.presser(Key::F9);
    e.avec(Key::Control, ",");
    assert!(e.boite_ouverte());
    e.presser(Key::F9);
    assert!(!e.boite_ouverte());
    changer(Some(""));
    e.page_de_reglages().invoke_ouvrir();
    e.tourner();
    e.presser(Key::F9);
    e.avec(Key::Control, ",");
    assert!(e.boite_ouverte());
}

/// Une touche changée le montre, et revient d'origine par Suppr ; la dernière façon d'actualiser le dit en partant (R2907).
#[test]
fn un_raccourci_change_se_remet_d_origine() {
    let e = Essai::neuf();
    reglages::changer(Changement::Raccourci(
        "actualiser".into(),
        Some(String::new()),
    ));
    e.ouvrir_les_reglages();
    e.viser("touche.actualiser");
    let ligne = e.ligne_visee();
    assert!(ligne.change && ligne.touche.is_empty() && !ligne.note.is_empty());
    e.presser(Key::Delete);
    let ligne = e.ligne_visee();
    assert!(!ligne.change && ligne.note.is_empty());
    assert_eq!(ligne.touche, "F5");
    assert!(reglages::avec(|r| r.raccourcis.is_empty()));
}

// ---- Les réglages ----

#[test]
fn le_menu_et_la_page_disent_la_meme_chose_des_caches() {
    let e = Essai::neuf();
    let du_menu = || {
        e.geste(|p| p.invoke_ouvrir_options(UN, 600.0, 700.0));
        let options = e.ui.get_menu_options();
        let rang = options.iter().position(|o| o.libelle == "Fichiers cachés");
        (
            rang.unwrap(),
            options.row_data(rang.unwrap()).unwrap().coche,
        )
    };
    let fermer = || {
        e.ui.invoke_fermer_menu_actions();
        e.tourner();
    };
    let (rang, coche) = du_menu();
    assert!(!coche);
    e.ui.invoke_choisir_option(rang as i32);
    e.tourner();
    fermer();
    assert!(reglages::avec(|r| r.voir_caches), "le réglage suit le menu");
    e.ouvrir_les_reglages();
    let ligne = e.reglage("caches");
    assert!(ligne.allume && ligne.change);
    assert_eq!(ligne.libelle, "Montrer les fichiers cachés");
    e.choisir_le_reglage("caches");
    e.presser(Key::Escape);
    assert!(!du_menu().1);
    fermer();
}

#[test]
fn la_vue_par_defaut_se_regle_par_ses_valeurs() {
    let e = Essai::neuf();
    e.ouvrir_les_reglages();
    let prendre = |cle: &str, valeur: &str| {
        let rang = e.montrer_la_ligne(cle);
        let valeurs = e.reglage(cle).valeurs;
        let valeur = valeurs.iter().position(|v| v.libelle == valeur).unwrap();
        (e.page_de_reglages()).invoke_prendre(rang as i32, valeur as i32);
        e.tourner();
    };
    assert_eq!(e.rang_de_la_ligne("taille"), None);
    prendre("vue", "Miniatures");
    prendre("taille", "Grande");
    prendre("tri", "Plus récents d'abord");
    let defaut = reglages::avec(|r| r.vue_par_defaut);
    assert_eq!(
        (defaut.vue.genre, defaut.vue.mini),
        (GenreVue::Miniatures, 180)
    );
    let recents = (recif_core::tri::Colonne::Modifie, false);
    assert_eq!((defaut.tri.colonne, defaut.tri.croissant), recents);
    for cle in ["taille", "vue", "tri"] {
        let rang = e.montrer_la_ligne(cle) as i32;
        e.page_de_reglages().invoke_remettre(rang);
        e.tourner();
    }
    let origine = Reglages::default().vue_par_defaut;
    assert_eq!(reglages::avec(|r| r.vue_par_defaut), origine);
}

/// Un geste qui change deux clés ne fait suivre les fenêtres qu'une fois : une liste ne se trie pas deux fois.
#[test]
fn un_geste_ne_se_dit_qu_une_fois() {
    let e = Essai::neuf();
    e.ouvrir_les_reglages();
    let combien = |geste: &dyn Fn(&ReglagesUi)| {
        let avant = reglages::DITS.get();
        geste(&e.page_de_reglages());
        e.tourner();
        reglages::DITS.get() - avant
    };
    let tri = e.montrer_la_ligne("tri") as i32;
    let defaut = || reglages::avec(|r| r.vue_par_defaut.tri);
    // « Plus gros d'abord » : une autre colonne, et l'autre sens.
    assert_eq!(combien(&|p| p.invoke_prendre(tri, 4)), 1);
    assert_eq!(
        (defaut().colonne, defaut().croissant),
        (recif_core::tri::Colonne::Taille, false)
    );
    assert_eq!(combien(&|p| p.invoke_remettre(tri)), 1);
    assert_eq!(defaut(), Reglages::default().vue_par_defaut.tri);
    reglages::changer(Changement::Role('D', Some("Dessins".into())));
    reglages::changer(Changement::CouleurDuDisque('D', Some(Couleur::Ciel)));
    e.tourner();
    let disque = e.montrer_la_ligne("disque.D") as i32;
    assert_eq!(combien(&|p| p.invoke_remettre(disque)), 1);
    assert!(!e.reglage("disque.D").change);
}

/// Réglé sur `%USERPROFILE%`, ou écrit dans une autre casse, c'est déjà lui.
#[test]
fn le_dossier_au_demarrage_ne_se_reprend_pas() {
    let e = Essai::neuf();
    e.geste(|p| p.invoke_activer_onglet(UN, 1));
    e.ouvrir_les_reglages();
    let se_prend = || e.reglage("depart").gestes.row_count() == 2;
    assert!(se_prend());
    let ici = e.reel("e").to_str().unwrap().to_owned();
    let profil = std::env::var("USERPROFILE").unwrap();
    let mut ecrits = vec![ici.to_uppercase(), ici.replace('\\', "/")];
    ecrits.extend(
        ici.strip_prefix(&profil)
            .map(|r| format!("%USERPROFILE%{r}")),
    );
    for ecrit in ecrits {
        reglages::changer(Changement::Depart(ecrit.clone()));
        e.tourner();
        assert!(!se_prend(), "{ecrit}");
    }
}

#[test]
fn le_dossier_au_demarrage_se_choisit_et_dit_s_il_manque() {
    let e = Essai::neuf();
    let entier = |ligne: LigneDeReglage| String::from(ligne.chemin.iter().last().unwrap());
    let gestes = |ligne: LigneDeReglage| ligne.gestes.row_count();
    e.ouvrir_les_reglages();
    assert_eq!(gestes(e.reglage("depart")), 1, "une page ne se prend pas");
    let faire = |geste| {
        let rang = e.montrer_la_ligne("depart") as i32;
        e.page_de_reglages().invoke_faire(rang, geste);
        e.tourner();
    };
    let choisi = e.banc.chemin("f");
    e.fictif.boites.choix.borrow_mut().push_back(choisi.clone());
    faire(0);
    assert_eq!(entier(e.reglage("depart")), choisi.to_str().unwrap());
    assert_eq!(e.reglage("depart").note, "", "il est là");
    e.presser(Key::Escape);
    e.geste(|p| p.invoke_activer_onglet(UN, 1));
    e.ouvrir_les_reglages();
    faire(1);
    assert_eq!(entier(e.reglage("depart")), e.reel("e").to_str().unwrap());
    assert_eq!(gestes(e.reglage("depart")), 1, "c'est déjà lui");
    let parti = e.banc.chemin("parti");
    reglages::changer(Changement::Depart(parti.to_str().unwrap().into()));
    e.tourner();
    let note = String::from(e.reglage("depart").note);
    assert!(note.starts_with("Ce dossier n'existe plus."), "{note}");
}

// ---- Les disques ----

/// Sans rôle, un disque reprend le nom de Windows, et garde la couleur choisie ; d'origine, il perd les deux (R3020).
#[test]
fn sans_role_rend_le_nom_et_garde_la_couleur() {
    let e = Essai::neuf();
    let origine = e.disque_de_la_barre("D:");
    e.ouvrir_les_reglages();
    let ligne = || e.reglage("disque.D");
    assert!(!ligne().change);
    assert_eq!(ligne().gestes.row_count(), 1, "aucun rôle à perdre");
    let rang = e.montrer_la_ligne("disque.D") as i32;
    reglages::changer(Changement::Role('D', Some("Films".into())));
    reglages::changer(Changement::CouleurDuDisque('D', Some(Couleur::Ciel)));
    e.tourner();
    let nomme = e.disque_de_la_barre("D:");
    assert_ne!(nomme.0, origine.0);
    let sans_role = ligne().gestes.iter().position(|g| g.libelle == "Sans rôle");
    let page = e.page_de_reglages();
    page.invoke_faire(rang, sans_role.unwrap() as i32);
    e.tourner();
    let rendu = e.disque_de_la_barre("D:");
    assert_eq!((rendu.0, rendu.1), (origine.0.clone(), nomme.1));
    assert!(ligne().change, "sa couleur est choisie");
    page.invoke_remettre(rang);
    e.tourner();
    assert_eq!(e.disque_de_la_barre("D:"), origine);
    assert!(!ligne().change);
}

/// Un disque sans rôle n'est pas « selon son rôle » ; et la page dit d'où vient la couleur, et que Windows garde son nom.
#[test]
fn les_disques_disent_ce_que_leur_nom_change() {
    let e = Essai::neuf();
    e.ouvrir_les_reglages();
    let couleurs = e.reglage("disque.D").valeurs;
    assert_eq!(couleurs.row_data(0).unwrap().libelle, "Automatique");
    let propos = e.reglage("disque.D");
    let propos = (e.page_de_reglages().get_lignes().iter())
        .take_while(|l| *l != propos)
        .find(|l| l.sorte == SorteDeLigne::Propos);
    let dit = propos.expect("une phrase avant les disques").libelle;
    assert!(
        dit.contains("Windows") && dit.contains("Automatique"),
        "{dit}"
    );
}

#[test]
fn la_couleur_d_un_disque_se_choisit_dans_sa_liste() {
    let e = Essai::au_clavier_sur("disque.D");
    let origine = e.disque_de_la_barre("D:");
    e.presser(Key::RightArrow);
    e.presser(Key::RightArrow);
    e.presser(" ");
    let page = e.page_de_reglages();
    assert_eq!(
        (page.get_liste(), page.get_curseur()),
        (e.sous_le_clavier().0, 0)
    );
    e.presser(Key::DownArrow);
    e.presser(Key::Return);
    assert_eq!(page.get_liste(), -1);
    let choisie = Couleur::TOUS[0];
    assert_eq!(reglages::avec(|r| r.couleur_du_disque('D')), Some(choisie));
    assert_eq!(e.ligne_visee().couleur, choisie.nom());
    assert_eq!(e.disque_de_la_barre("D:").0, origine.0);
    assert_ne!(e.disque_de_la_barre("D:").1, origine.1);
    e.presser(Key::Delete);
    assert_eq!(e.disque_de_la_barre("D:"), origine);
}

/// Celui que les réglages changent se montre même débranché ; branché ou débranché, la page suit.
#[test]
fn un_disque_absent_se_montre_s_il_est_regle() {
    let e = Essai::neuf();
    reglages::changer(Changement::CouleurDuDisque('Z', Some(Couleur::Ciel)));
    e.tourner();
    e.ouvrir_les_reglages();
    let absent = e.reglage("disque.Z");
    assert!(absent.absent && !absent.fige);
    assert_eq!(absent.detail, "Pas branché");
    let rang = e.montrer_la_ligne("disque.D");
    let debranche = {
        let mut disques = e.fictif.disques.borrow_mut();
        let rang = disques.iter().position(|d| d.lettre == 'D').unwrap();
        disques.remove(rang)
    };
    liaison::essais::relire_les_disques(e.numero);
    e.tourner();
    assert_eq!(e.rang_de_la_ligne("disque.D"), None);
    e.fictif.disques.borrow_mut().insert(rang, debranche);
    liaison::essais::relire_les_disques(e.numero);
    e.tourner();
    assert_eq!(e.rang_de_la_ligne("disque.D"), Some(rang));
}

// ---- Ce qui ne va pas ----

#[test]
fn un_fichier_mal_ecrit_se_dit_en_tete_de_chaque_rubrique() {
    let e = Essai::neuf();
    let cas = [
        ("theme = ", "mal écrit", 2),
        ("theme = 'mauve'", "ne se comprend pas", 1),
        ("version = 99", "plus récent", 1),
    ];
    for (texte, dit, boutons) in cas {
        reglages::lire_un_texte(texte);
        e.ouvrir_les_reglages();
        for rubrique in e.rubriques() {
            e.aller_a_la_rubrique(&rubrique);
            let premiere = e.page_de_reglages().get_lignes().row_data(0).unwrap();
            assert_eq!(premiere.sorte, SorteDeLigne::Avis, "{texte} {rubrique}");
            assert!(premiere.libelle.contains(dit), "{}", premiere.libelle);
            assert_eq!(premiere.gestes.row_count(), boutons);
        }
        e.presser(Key::Escape);
    }
    reglages::lire_un_texte("");
    e.ouvrir_les_reglages();
    assert_eq!(e.rang_de_la_ligne("avis"), None);
}

/// Un vrai fichier : ce que la main y a changé se lit en ouvrant la page, et l'avis mène à lui.
#[test]
fn le_fichier_se_relit_en_ouvrant_la_page() {
    let e = Essai::neuf();
    let dossier = tempfile::tempdir().unwrap();
    let fichier = dossier.path().join("reglages.toml");
    fs::write(&fichier, "theme = 'sombre'\n").unwrap();
    reglages::charger(Some(fichier.clone()), false);
    fs::write(&fichier, "theme = 'mauve'\n").unwrap();
    e.ouvrir_les_reglages();
    let debut = Instant::now();
    while e.rang_de_la_ligne("avis").is_none() {
        assert!(
            debut.elapsed() < Duration::from_secs(60),
            "rien ne vient de l'ouvrier"
        );
        if let Ok(travail) = e.boucle.recv_timeout(Duration::from_millis(100)) {
            travail();
        }
        e.tourner();
    }
    e.oublier();
    e.page_de_reglages().invoke_faire(0, 0);
    e.tourner();
    let lances = e.fictif.lances.take();
    assert_eq!(lances, [crate::exterieur::Programme::OuvrirTexte(fichier)]);
    reglages::lacher();
}

// ---- Plusieurs fenêtres, plusieurs boîtes ----

#[test]
fn deux_pages_ouvertes_disent_la_meme_chose() {
    let e = Essai::neuf();
    e.banc.ouvrir(Some("e"));
    e.banc.naitre();
    e.tourner();
    let autre = e.banc.derniere_fenetre();
    let page = autre.global::<ReglagesUi>();
    page.invoke_ouvrir();
    e.ouvrir_les_reglages();
    e.choisir_le_reglage("caches");
    let la_bas = page
        .get_lignes()
        .iter()
        .find(|l| l.cle == "caches")
        .unwrap();
    assert!(la_bas.allume);
}

/// Chaque fenêtre reprend la sienne, même si une autre a remplacé la sienne entre-temps.
#[test]
fn deux_pages_reviennent_chacune_apres_sa_boite() {
    let e = Essai::neuf();
    e.banc.ouvrir(Some("e"));
    e.banc.naitre();
    e.tourner();
    let autre = e.banc.derniere_fenetre();
    let numeros = e.banc.montrees();
    let fenetres = [&e.ui, &autre];
    for (ui, numero) in fenetres.into_iter().zip(&numeros) {
        ui.global::<ReglagesUi>().invoke_ouvrir();
        e.tourner();
        liaison::reglages::essais::ouvrir_une_page_depuis_les_reglages(*numero);
        e.tourner();
        assert_eq!(ui.global::<Boites>().get_genre(), GenreBoite::Page);
    }
    for ui in fenetres {
        ui.global::<Boites>().invoke_renoncer();
        e.tourner();
        assert_eq!(ui.global::<Boites>().get_genre(), GenreBoite::Reglages);
    }
}

/// Une boîte ouverte depuis la page la remplace ; fermée, la page revient à sa ligne.
#[test]
fn la_page_revient_apres_une_boite() {
    let e = Essai::au_clavier_sur(MUSIQUE);
    e.presser(Key::RightArrow);
    let ou = e.sous_le_clavier();
    let genre = || e.ui.global::<Boites>().get_genre();
    liaison::reglages::essais::ouvrir_une_page_depuis_les_reglages(e.numero);
    e.tourner();
    assert_eq!(genre(), GenreBoite::Page);
    e.ui.global::<Boites>().invoke_renoncer();
    e.tourner();
    assert_eq!(genre(), GenreBoite::Reglages);
    assert_eq!(e.sous_le_clavier(), ou);
    assert_eq!(e.ligne_visee().cle, MUSIQUE);
    assert_eq!(e.page_de_reglages().get_zone(), ZoneDeReglages::Contenu);
    // Fermée par l'utilisateur, elle ne revient pas après une autre boîte.
    e.presser(Key::Escape);
    assert_eq!(genre(), GenreBoite::Aucune);
}
