//! Trouver les doublons, par la boîte : ce qu'elle laisse cocher, ce qui part, et tout ce qui l'en empêche. La
//! corbeille est inventée, et les opérations simulées : aucun fichier ne part.

mod mise_a_la_corbeille;

use essais_par_regles::prelude::*;
use recif_core::doublons::{Exemplaire, Groupe};
use recif_core::entree::{DateLocale, attr};
use recif_ui::{Doublons, GenreBoite, GenreDeLigne, LigneDeDoublon};
use slint::platform::PointerEventButton;
use slint::{LogicalPosition, Model};

use super::*;
use crate::liaison::outils::doublons::{trouver_pour_un_essai, verifier_ailleurs_pour_un_essai};

const GRAND: &str = "le grand contenu";
const PETIT: &str = "abc";
/// Deux groupes, le grand d'abord, et un fichier seul.
const DEUX: [(&str, &str); 6] = [
    ("a.txt", GRAND),
    (r"sous\b.txt", GRAND),
    ("c.txt", GRAND),
    ("d.txt", PETIT),
    (r"sous\e.txt", PETIT),
    ("seul.txt", "seul"),
];

/// Ces fichiers dans un vrai dossier, montré ; son disque a une corbeille.
fn dans_un_dossier(fichiers: &[(&str, &str)]) -> Essai {
    let e = Essai::neuf();
    for (i, (nom, contenu)) in fichiers.iter().enumerate() {
        let chemin = e.banc.chemin("e").join(nom);
        fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        fs::write(&chemin, contenu).unwrap();
        // Du plus ancien au plus récent, dans l'ordre dit.
        let date = std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + 60 * i as u64);
        let fichier = fs::File::options().write(true).open(&chemin).unwrap();
        fichier.set_modified(date).unwrap();
    }
    e.donner_une_corbeille();
    e.geste(|p| p.invoke_activer_onglet(UN, 1));
    (e.ui.window()).dispatch_event(WindowEvent::WindowActiveChanged(true));
    e
}

/// De même, et la recherche finie.
fn sur(fichiers: &[(&str, &str)]) -> Essai {
    let e = dans_un_dossier(fichiers);
    e.action(Action::TrouverLesDoublons);
    assert!(e.boite_des_doublons());
    e
}

impl Essai {
    fn doublons(&self) -> Doublons<'_> {
        self.ui.global::<Doublons>()
    }

    fn boite_des_doublons(&self) -> bool {
        self.ui.global::<Boites>().get_genre() == GenreBoite::Doublons
    }

    fn volume(&self) -> PathBuf {
        self.reel("e").ancestors().last().unwrap().to_owned()
    }

    fn donner_une_corbeille(&self) {
        let ou = self.banc.chemin("corbeille de l'essai");
        (self
            .fictif
            .fausse_corbeille
            .poser_un_disque(&self.volume(), &ou))
        .unwrap();
    }

    fn vues(&self) -> Vec<LigneDeDoublon> {
        self.doublons().get_lignes().iter().collect()
    }

    /// Le nom de chaque ligne.
    fn noms_vus(&self) -> Vec<String> {
        let vues = self.vues().into_iter();
        vues.map(|l| l.nom_du_fichier.into()).collect()
    }

    fn ligne(&self, nom: &str) -> LigneDeDoublon {
        let mut vues = self.vues().into_iter();
        vues.find(|l| l.nom_du_fichier == nom).expect("sa ligne")
    }

    fn basculer(&self, nom: &str) {
        self.doublons().invoke_basculer(self.ligne(nom));
        self.tourner();
    }

    fn les_coches(&self) -> Vec<String> {
        let coches = self.vues().into_iter().filter(|l| l.coche);
        let mut coches: Vec<String> = coches.map(|l| l.nom_du_fichier.into()).collect();
        coches.sort();
        coches
    }

    fn garder(&self, recents: bool) {
        self.doublons().invoke_garder(recents);
        self.tourner();
    }

    fn jeter(&self) {
        self.doublons().invoke_jeter();
        self.tourner();
    }

    fn message(&self) -> String {
        self.doublons().get_message().into()
    }

    /// Les noms de ce que chaque opération a jeté ; aucune autre n'est partie.
    fn jetes(&self) -> Vec<Vec<String>> {
        let nom = |c: &PathBuf| c.file_name().unwrap().to_str().unwrap().to_owned();
        let demandes = self.demandes().into_iter();
        let strictes = self.fictif.corbeille_ou_rien.borrow();
        let demandes = demandes.inspect(|demande| {
            assert!(strictes.contains(demande), "effacerait : {demande:?}");
        });
        let garants = self.fictif.garants.borrow();
        let jetes = demandes.map(|demande| match demande {
            Demande::Corbeille { cibles } => {
                let mut garants = garants.iter();
                let tous = garants.any(|g| cibles.iter().all(|c| g.repondent_de(c)));
                assert!(tous, "partis sans garant : {cibles:?}");
                assert!(cibles.iter().all(|c| c.is_file()), "{cibles:?}");
                let mut noms: Vec<_> = cibles.iter().map(nom).collect();
                noms.sort();
                noms
            }
            autre => panic!("{autre:?}"),
        });
        jetes.collect()
    }

    /// Les vraies touches : celles que reçoit ce qui a le clavier.
    fn ctrl_z(&self) {
        let ctrl = || slint::SharedString::from(Key::Control);
        (self.ui.window()).dispatch_event(WindowEvent::KeyPressed { text: ctrl() });
        self.presser("z");
        (self.ui.window()).dispatch_event(WindowEvent::KeyReleased { text: ctrl() });
    }

    /// Le milieu de la case de la ligne `rang`, la liste en haut.
    fn case_de(&self, rang: usize) -> LogicalPosition {
        let carte = self.ui.global::<Panneaux>().get_place_carte_1();
        let taille = self.ui.window().size();
        let place = |debut: f32, long: f32, fenetre: u32, boite: f32| {
            (debut + (long - boite) / 2.0)
                .min(fenetre as f32 - boite - 8.0)
                .max(8.0)
        };
        let x = place(carte.x, carte.largeur, taille.width, 860.0);
        let y = place(carte.y, carte.hauteur, taille.height, 660.0);
        LogicalPosition::new(x + 41.0, y + 139.0 + 2.0 + 28.0 * rang as f32 + 14.0)
    }

    fn mener_a(&self, position: LogicalPosition) {
        let evenement = WindowEvent::PointerMoved { position };
        self.ui.window().dispatch_event(evenement);
        self.tourner();
    }

    fn cliquer_a(&self, position: LogicalPosition) {
        self.mener_a(position);
        let button = PointerEventButton::Left;
        for evenement in [
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            self.ui.window().dispatch_event(evenement);
        }
        self.tourner();
    }
}

#[test]
fn les_groupes_se_montrent_et_rien_n_est_coche() {
    let e = sur(&DEUX);
    let d = e.doublons();
    assert_eq!(d.get_titre(), "Doublons dans « e »");
    assert_eq!(d.get_etat(), "2 groupes, 35 o à gagner");
    let noms = e.noms_vus();
    assert_eq!((noms.len(), noms[0].as_str()), (7, "3 fichiers de 16 o"));
    assert_eq!(noms[4], "2 fichiers de 3 o");
    assert_eq!(e.ligne("b.txt").dossier, r"e\sous");
    assert_eq!(e.les_coches(), Vec::<String>::new());
    assert_eq!(
        (d.get_bouton().as_str(), d.get_pret()),
        ("Mettre à la corbeille", false)
    );
    assert!(!d.get_occupee() && d.get_avance() < 0.0);
    assert!(d.get_portee().contains("Seuls les contenus"));
    e.jeter();
    assert!(e.demandes().is_empty());
}

#[test]
fn les_regles_puis_la_corbeille_en_une_seule_fois() {
    let e = sur(&DEUX);
    e.garder(false);
    assert_eq!(e.les_coches(), ["b.txt", "c.txt", "e.txt"]);
    e.garder(true);
    assert_eq!(e.les_coches(), ["a.txt", "b.txt", "d.txt"]);
    assert_eq!(
        e.doublons().get_bouton(),
        "Mettre 3 fichiers à la corbeille (35 o)"
    );
    e.jeter();
    assert_eq!(e.jetes(), [["a.txt", "b.txt", "d.txt"]]);
    assert!(e.boite_des_doublons(), "elle reste");
    assert_eq!(e.vues(), []);
    assert_eq!(e.doublons().get_vide(), "Tout est réglé.");
    assert_eq!(
        e.message(),
        "3 fichiers mis à la corbeille. Ferme cette boîte, et Ctrl+Z les rend."
    );
    // Un seul Ctrl+Z, la boîte fermée, les rend tous.
    e.oublier();
    e.presser(Key::Escape);
    assert!(!e.boite_ouverte());
    e.ctrl_z();
    assert_eq!(e.demandes().len(), 1);
    e.ctrl_z();
    assert_eq!(e.demandes().len(), 1, "plus rien à annuler");
}

/// Ce que l'utilisateur peut faire dans la boîte, dans n'importe quel ordre.
#[derive(Debug, Clone)]
enum Geste {
    Case(prop::sample::Index),
    Garder(bool),
    ToutDecocher,
    CtrlZ,
    Arrivee,
    Tenir(bool),
    Jeter,
}

#[test]
fn un_exemplaire_reste_toujours() {
    let geste = prop_oneof![
        8 => any::<prop::sample::Index>().prop_map(Geste::Case),
        2 => any::<bool>().prop_map(Geste::Garder),
        1 => Just(Geste::ToutDecocher),
        1 => Just(Geste::CtrlZ),
        2 => Just(Geste::Arrivee),
        1 => any::<bool>().prop_map(Geste::Tenir),
        1 => Just(Geste::Jeter),
    ];
    let e = dans_un_dossier(&DEUX);
    proptest!(reglages(60), |(gestes in vec(geste, 1..25))| {
        e.oublier();
        e.action(Action::TrouverLesDoublons);
        let mut arrives = 0;
        for geste in gestes {
            let vues = e.vues();
            match geste {
                Geste::Case(ou) if !vues.is_empty() => {
                    e.doublons().invoke_basculer(ou.get(&vues).clone());
                }
                Geste::Case(_) => {}
                Geste::Garder(recents) => e.doublons().invoke_garder(recents),
                Geste::ToutDecocher => e.doublons().invoke_tout_decocher(),
                Geste::CtrlZ => e.ctrl_z(),
                Geste::Arrivee => {
                    arrives += 1;
                    trouver_pour_un_essai(e.numero, vec![inconnu(arrives, arrives)]);
                }
                Geste::Tenir(tenue) => e.doublons().invoke_tenir(tenue),
                Geste::Jeter => e.doublons().invoke_jeter(),
            }
            e.tourner();
            let vues = e.vues();
            for titre in vues.iter().filter(|l| l.genre == GenreDeLigne::Groupe) {
                let siens = vues.iter().filter(|l| l.groupe == titre.groupe);
                let mut fichiers = siens.filter(|l| l.genre == GenreDeLigne::Fichier);
                prop_assert!(fichiers.any(|l| !l.coche));
            }
        }
        // Chaque contenu garde un fichier, tout ce qui est parti compris.
        let partis: Vec<String> = e.jetes().concat();
        for pareils in [&["a.txt", "b.txt", "c.txt"][..], &["d.txt", "e.txt"]] {
            prop_assert!(pareils.iter().any(|nom| !partis.iter().any(|p| p == nom)));
        }
        e.ui.global::<Boites>().invoke_renoncer();
        e.tourner();
        prop_assert!(!e.boite_ouverte());
    });
}

/// Un groupe de deux fichiers qui n'existent pas.
fn inconnu(numero: u64, taille: u64) -> Groupe {
    let un = |rang: u64| Exemplaire {
        chemins: vec![format!(r"C:\nulle part\{numero}-{rang}").into()],
        identite: (0, u128::from(numero * 10 + rang)),
        liens: 1,
        place: taille,
        modifie: rang,
        change: rang,
        date: DateLocale::default(),
    };
    Groupe::nouveau(taille, vec![un(1), un(2)]).unwrap()
}

#[test]
fn le_dernier_ne_se_coche_pas_et_dit_pourquoi() {
    let e = sur(&DEUX);
    e.basculer("d.txt");
    assert!(e.ligne("e.txt").dernier);
    assert_eq!(e.ligne("e.txt").note, "Le dernier : il reste");
    e.basculer("e.txt");
    assert_eq!(e.les_coches(), ["d.txt"]);
    assert_eq!(
        e.message(),
        "C'est le dernier de son groupe : il en reste toujours un."
    );
    e.basculer("d.txt");
    assert!(!e.ligne("e.txt").dernier && e.message().is_empty());
}

/// Celui qui part, puis celui qui reste.
#[test]
fn un_jumeau_change_retire_son_groupe() {
    let e = dans_un_dossier(&DEUX);
    for change in ["d.txt", r"sous\e.txt"] {
        e.oublier();
        e.action(Action::TrouverLesDoublons);
        e.garder(true);
        let chemin = e.banc.chemin("e").join(change);
        let date = fs::metadata(&chemin).unwrap().modified().unwrap();
        fs::write(&chemin, "xyz").unwrap();
        let fichier = fs::File::options().write(true).open(&chemin).unwrap();
        fichier.set_modified(date).unwrap();
        e.jeter();
        assert_eq!(e.jetes(), [["a.txt", "b.txt"]], "{change}");
        assert_eq!(e.vues(), []);
        assert_eq!(
            e.message(),
            "2 fichiers mis à la corbeille. Ferme cette boîte, et Ctrl+Z les rend. 1 groupe retiré de la liste : un de ses \
             fichiers a changé ou ne se lit plus."
        );
        assert!(e.doublons().get_grave());
        assert_eq!(e.doublons().get_vide(), "La liste est vide.");
        e.presser(Key::Escape);
        fs::write(&chemin, PETIT).unwrap();
        e.tourner();
    }
}

#[test]
fn sans_corbeille_rien_ne_part() {
    let e = dans_un_dossier(&DEUX);
    let volume = e.volume();
    let corbeille = &e.fictif.fausse_corbeille;
    corbeille.retirer_le_disque(&volume);
    e.action(Action::TrouverLesDoublons);
    e.garder(true);
    let sans = "Ce disque n'a pas de corbeille : rien ne s'y jette d'ici.";
    assert_eq!(
        (e.message().as_str(), e.doublons().get_pret()),
        (sans, true),
        "le clic le redemande"
    );
    e.jeter();
    assert!(e.demandes().is_empty());
    e.presser(Key::Escape);

    // Elle était là à l'ouverture, et ne l'est plus, ou n'a plus la place.
    e.donner_une_corbeille_ailleurs();
    e.action(Action::TrouverLesDoublons);
    e.garder(true);
    assert!(e.doublons().get_pret());
    let corbeille = &e.fictif.fausse_corbeille;
    corbeille.regler(&volume, Some(34));
    e.jeter();
    assert!(
        e.message()
            .starts_with("Trop pour la corbeille de ce disque, qui garde 34 o")
    );
    corbeille.regler(&volume, None);
    e.jeter();
    assert!(
        e.message()
            .starts_with("La corbeille de ce disque est coupée")
    );
    corbeille.retirer_le_disque(&volume);
    e.jeter();
    assert_eq!(e.message(), sans);
    assert!(e.demandes().is_empty());
    assert_eq!(e.les_coches().len(), 3, "ce qui est coché le reste");
}

impl Essai {
    fn donner_une_corbeille_ailleurs(&self) {
        let ou = self.banc.chemin("autre corbeille");
        (self
            .fictif
            .fausse_corbeille
            .poser_un_disque(&self.volume(), &ou))
        .unwrap();
    }
}

#[test]
fn arreter_repond_aussitot_et_garde_ce_qui_est_la() {
    let e = dans_un_dossier(&DEUX);
    e.ui.invoke_choisir_action(vers_ui(Action::TrouverLesDoublons));
    let d = e.doublons();
    assert!(d.get_occupee() && d.get_etat().starts_with("Recherche…"));
    d.invoke_arreter();
    assert!(!d.get_occupee());
    assert_eq!(d.get_etat(), "Recherche arrêtée");
    // Ce qu'elle dit encore ne va nulle part.
    e.tourner();
    assert_eq!(
        (d.get_etat().as_str(), e.vues()),
        ("Recherche arrêtée", vec![])
    );
    e.presser(Key::Escape);

    // De même de la dernière vérification.
    e.action(Action::TrouverLesDoublons);
    e.garder(true);
    d.invoke_jeter();
    assert!(d.get_fige() && !d.get_pret());
    d.invoke_garder(false);
    d.invoke_basculer(e.ligne("c.txt"));
    assert_eq!(e.les_coches(), ["a.txt", "b.txt", "d.txt"], "figés");
    d.invoke_arreter();
    assert!(!d.get_fige() && d.get_pret());
    e.tourner();
    assert!(e.demandes().is_empty());
    assert_eq!(e.message(), "Vérification arrêtée : rien n'a été jeté.");
    e.jeter();
    assert_eq!(e.jetes(), [["a.txt", "b.txt", "d.txt"]]);
}

#[test]
fn fermer_arrete_tout() {
    let e = dans_un_dossier(&DEUX);
    let d = e.doublons();
    e.ui.invoke_choisir_action(vers_ui(Action::TrouverLesDoublons));
    e.ui.global::<Boites>().invoke_renoncer();
    // Une autre recherche : les réponses de la première ne s'y mêlent pas.
    e.action(Action::TrouverLesDoublons);
    assert_eq!(e.vues().len(), 7);
    e.garder(true);
    d.invoke_jeter();
    e.ui.global::<Boites>().invoke_renoncer();
    e.tourner();
    assert!(!e.boite_ouverte() && e.demandes().is_empty());
    assert_eq!(e.vues(), []);
    // Rien n'est resté pris.
    e.action(Action::TrouverLesDoublons);
    e.garder(true);
    e.jeter();
    assert_eq!(e.jetes().len(), 1);
}

/// Deux boîtes ne jettent jamais en même temps : chacune pourrait jeter ce que l'autre garde.
#[test]
fn rien_ne_part_pendant_une_autre_operation() {
    let e = sur(&DEUX);
    e.garder(true);
    let ailleurs = verifier_ailleurs_pour_un_essai();
    e.jeter();
    assert_eq!(
        e.message(),
        "Une autre fenêtre vérifie déjà des doublons : attends sa fin."
    );
    drop(ailleurs);
    e.fictif.retenir.set(true);
    let autre = e.banc.chemin(SEUL);
    crate::actions::chantier::agir_au_chantier({
        let fenetre = e.numero;
        move |c| c.supprimer(fenetre, vec![autre], false)
    });
    e.oublier();
    e.jeter();
    let occupe = "Une opération est en cours : attends sa fin, puis recommence.";
    assert_eq!(e.message(), occupe);
    assert!(e.demandes().is_empty() && e.les_coches().len() == 3);
}

#[test]
fn les_noms_d_un_meme_fichier_vont_ensemble() {
    let e = dans_un_dossier(&[("a.txt", GRAND), ("b.txt", GRAND), ("c.txt", GRAND)]);
    let dans = |nom: &str| e.banc.chemin("e").join(nom);
    fs::hard_link(dans("a.txt"), dans("a bis.txt")).unwrap();
    // `b.txt` garde un nom hors du dossier.
    fs::hard_link(dans("b.txt"), e.banc.chemin("b ailleurs.txt")).unwrap();
    e.action(Action::TrouverLesDoublons);
    assert_eq!(e.noms_vus()[0], "3 fichiers (4 noms) de 16 o");
    assert_eq!(e.vues()[0].note, "32 o à gagner");
    let autres: Vec<_> = e
        .vues()
        .into_iter()
        .filter(|l| l.genre == GenreDeLigne::AutreNom)
        .collect();
    assert_eq!(autres.len(), 1);
    assert_eq!(autres[0].note, "Même fichier, autre nom");
    // La règle ne propose pas celui qui ne rend rien ; à la main, il le dit.
    e.garder(true);
    assert_eq!(
        e.doublons().get_bouton(),
        "Mettre 1 fichier (2 noms) à la corbeille (16 o)"
    );
    assert!(!e.ligne("b.txt").coche);
    e.basculer("b.txt");
    assert_eq!(
        e.doublons().get_bouton(),
        "Mettre 2 fichiers (3 noms) à la corbeille (16 o)"
    );
    assert!(e.message().ends_with("le jeter ne libère aucune place."));
    e.basculer("b.txt");
    e.jeter();
    assert_eq!(e.jetes(), [["a bis.txt", "a.txt"]]);
}

#[test]
fn ce_qui_a_ete_saute_se_dit() {
    let e = dans_un_dossier(&DEUX);
    for nom in ["a.txt", "c.txt"] {
        let chemin = e.banc.chemin("e").join(nom);
        recif_sys::attributs::poser(&chemin, attr::HORS_LIGNE).unwrap();
    }
    e.action(Action::TrouverLesDoublons);
    let dit = "2 fichiers OneDrive pas encore téléchargés n'ont pas été lus.";
    assert_eq!(e.doublons().get_sautes(), dit);
    assert_eq!(e.vues().len(), 3);
}

#[test]
fn un_dossier_sans_doublon_le_dit() {
    let e = sur(&[("a.txt", "a"), ("b.txt", "bb")]);
    assert_eq!(e.doublons().get_vide(), "Aucun doublon parmi 2 fichiers.");
    assert!(!e.doublons().get_des_groupes());
}

#[test]
fn un_clic_sur_un_chemin_l_ouvre_derriere_la_boite() {
    let e = sur(&DEUX);
    let onglets = || {
        e.ui.global::<Panneaux>()
            .get_onglets_1()
            .onglets
            .row_count()
    };
    let avant = onglets();
    // Dans le dossier déjà montré, l'élément s'y choisit.
    e.doublons().invoke_ouvrir(e.ligne("c.txt"));
    e.tourner();
    assert_eq!((onglets(), e.boite_des_doublons()), (avant, true));
    assert!(chemins_choisis(e.numero)[0].ends_with("c.txt"));
    e.doublons().invoke_ouvrir(e.ligne("b.txt"));
    e.tourner();
    assert_eq!((onglets(), e.boite_des_doublons()), (avant + 1, true));
    let choisis = chemins_choisis(e.numero);
    assert!(
        choisis.len() == 1 && choisis[0].ends_with(r"sous\b.txt"),
        "{choisis:?}"
    );
    // La boîte garde le clavier, et sa recherche.
    e.presser(Key::DownArrow);
    e.presser(Key::Space);
    assert_eq!(e.les_coches().len(), 1);
    e.presser(Key::Escape);
    assert!(!e.boite_ouverte());
}

/// Un dossier choisi seul passe avant celui de la liste.
#[test]
fn la_recherche_va_dans_le_dossier_choisi() {
    let e = dans_un_dossier(&[
        (r"sous\a.txt", GRAND),
        (r"sous\b.txt", GRAND),
        ("c.txt", GRAND),
    ]);
    e.choisir(&[0]);
    e.action(Action::TrouverLesDoublons);
    assert_eq!(e.doublons().get_titre(), "Doublons dans « sous »");
    assert_eq!(e.vues().len(), 3);
}

#[test]
fn le_clavier_fait_tout_et_entree_seule_ne_jette_rien() {
    let e = sur(&DEUX);
    e.presser(Key::Return);
    e.presser(Key::Space);
    assert!(e.demandes().is_empty() && e.les_coches().is_empty());
    // Les flèches sautent les titres.
    e.presser(Key::DownArrow);
    e.presser(Key::Space);
    let premier = e.noms_vus()[1].clone();
    assert_eq!(e.les_coches(), [premier.as_str()]);
    for _ in 0..3 {
        e.presser(Key::DownArrow);
    }
    e.presser(Key::Space);
    assert!(e.vues()[5].coche, "la première ligne du second groupe");
    e.presser(Key::UpArrow);
    e.presser(Key::Space);
    assert!(e.vues()[3].coche);
    // Une touche tenue ne coche qu'une fois.
    e.presser(Key::Home);
    e.presser(Key::Space);
    assert!(!e.vues()[1].coche);
    e.tenir(Key::Space);
    assert!(e.vues()[1].coche);
    // « Fermer », puis la corbeille, puis « Garder les plus récents ».
    e.presser(Key::Tab);
    e.presser(Key::Tab);
    e.presser(Key::Tab);
    e.presser(Key::Return);
    assert_eq!(e.les_coches(), ["a.txt", "b.txt", "d.txt"]);
    e.presser(Key::Backtab);
    e.presser(Key::Return);
    assert_eq!(e.jetes(), [["a.txt", "b.txt", "d.txt"]]);
    // La corbeille s'est éteinte : le clavier est revenu à la liste.
    e.presser(Key::Tab);
    e.presser(Key::Return);
    assert!(!e.boite_ouverte());
}

/// Le vrai pointeur : ce qui est dessous ne bouge pas quand des groupes arrivent ; dès qu'il s'en va, ils se rangent.
#[test]
fn rien_ne_bouge_sous_le_pointeur() {
    let e = sur(&DEUX);
    let avant = e.noms_vus();
    e.mener_a(e.case_de(2));
    trouver_pour_un_essai(e.numero, vec![inconnu(1, 5_000)]);
    e.tourner();
    assert_eq!(e.noms_vus()[..avant.len()], avant);
    assert_eq!(e.vues().len(), avant.len() + 3);
    e.cliquer_a(e.case_de(2));
    assert_eq!(e.les_coches(), [avant[2].as_str()]);
    e.mener_a(LogicalPosition::new(2.0, 2.0));
    assert_eq!(e.noms_vus()[0], "2 fichiers de 4,9 Ko");
    assert_eq!(e.les_coches(), [avant[2].as_str()]);
    // Il n'y est plus : ce qui arrive se range aussitôt.
    trouver_pour_un_essai(e.numero, vec![inconnu(2, 9_000)]);
    e.tourner();
    assert_eq!(e.noms_vus()[0], "2 fichiers de 8,8 Ko");
}
