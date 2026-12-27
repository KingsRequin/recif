//! Les demandes de la porte : où elles s'ouvrent, et quand la porte l'apprend.

use recif_core::historique::Lieu;
use recif_core::pages::IdPage;
use recif_lien::choix::DossierDAilleurs;
use recif_sys::instance::{Choix, DepuisWindows, POUR_MONTRER, Quoi, unites_du_chemin};
use recif_sys::signal::Signal;
use recif_ui::{Boites, CoteUi, Panneaux, SectionPages};

use super::fiches;
use super::session::Banc;
use super::*;
use crate::incidents::boucle_d_essai;
use crate::liaison::essais;
use crate::vie::depuis_windows::activee;
use crate::vie::fenetres::{ATTENTE_NAISSANCE, TOUR_DE_PLUS};

const LONGTEMPS: Duration = Duration::from_secs(60);

impl Banc {
    fn dossier(&self, nom: &str) -> Quoi {
        Quoi::Dossier(unites_du_chemin(&self.chemin(nom)))
    }

    /// La porte demande `quoi`, et attend.
    fn demande(&self, quoi: Quoi, conduite: DossierDAilleurs) -> Signal {
        let signal = Signal::nouveau().unwrap();
        let demande = DepuisWindows::nouvelle(quoi, signal.nom(), LONGTEMPS);
        self.vie(move |vie| vie.montrer_d_ailleurs(demande, Instant::now(), conduite));
        signal
    }

    /// Windows a créé chaque fenêtre montrée, sans rien y peindre encore.
    fn nees(&self) {
        self.vie(|vie| {
            vie.fenetres.iter_mut().for_each(|f| f.sans_barre = true);
            vie.relancer_les_demandes();
        });
    }

    /// Windows a créé chaque fenêtre montrée, et elle s'est peinte.
    fn creees(&self) {
        self.nees();
        for numero in self.montrees() {
            self.vie(move |vie| vie.peinte(numero));
        }
    }

    /// Les lieux des onglets de chaque fenêtre montrée, panneau par panneau.
    fn lieux(&self) -> Vec<Vec<Vec<Lieu>>> {
        let panneaux = |n| liaison::emplacements(n).unwrap().into_iter();
        let montrees = self.montrees().into_iter();
        montrees
            .map(|n| panneaux(n).map(|p| p.onglets).collect())
            .collect()
    }

    fn sur(&self, nom: &str) -> Lieu {
        Lieu::sur(self.chemin(nom))
    }
}

fn leve(signal: &Signal) -> bool {
    signal.attendre(Duration::ZERO)
}

use DossierDAilleurs::{Fenetre as EnFenetre, Onglet as EnOnglet};

#[test]
fn sans_fenetre_un_dossier_ouvre_la_sienne_et_la_porte_l_apprend_une_fois_nee() {
    let b = Banc::vide();
    let signal = b.demande(b.dossier("a"), EnOnglet);
    assert_eq!(b.lieux(), [[[b.sur("a")]]]);
    assert!(!leve(&signal), "Windows ne l'a pas encore créée");
    b.creees();
    assert!(leve(&signal));
}

#[test]
fn la_porte_apprend_la_fenetre_une_fois_peinte() {
    let b = Banc::vide();
    let signal = b.demande(b.dossier("a"), EnOnglet);
    b.nees();
    assert!(!leve(&signal), "encore vide");
    b.creees();
    assert!(leve(&signal));
    // Déjà peinte, elle ne se fait plus attendre.
    assert!(leve(&b.demande(b.dossier("b"), EnOnglet)));
}

/// Une fenêtre qui se voit, même vide, vaut mieux que deux.
#[test]
fn a_l_heure_limite_la_fenetre_nee_se_dit_sans_sa_peinture() {
    let b = Banc::vide();
    let signal = b.demande(b.dossier("a"), EnOnglet);
    b.nees();
    b.vivre(LONGTEMPS);
    assert!(leve(&signal));
}

#[test]
fn une_fenetre_qui_ne_nait_pas_ne_laisse_aucune_porte_en_attente() {
    let b = Banc::vide();
    let signal = b.demande(b.dossier("a"), EnOnglet);
    assert_eq!(b.vie(|vie| vie.ailleurs.attentes()), 1);
    b.passer(ATTENTE_NAISSANCE);
    b.passer(TOUR_DE_PLUS);
    assert!(b.montrees().is_empty() && !leve(&signal));
    assert_eq!(b.vie(|vie| vie.ailleurs.attentes()), 0);
}

#[test]
fn un_dossier_s_ouvre_dans_la_derniere_fenetre_utilisee() {
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.ouvrir(Some("b"));
    b.naitre();
    b.creees();
    let [une, deux] = b.montrees()[..] else {
        panic!()
    };
    activee(deux);
    activee(une);
    let signal = b.demande(b.dossier("c"), EnOnglet);
    assert_eq!(
        b.lieux(),
        [[vec![b.sur("a"), b.sur("c")]], [vec![b.sur("b")]]]
    );
    assert!(leve(&signal));
    activee(deux);
    b.demande(b.dossier("d"), EnOnglet);
    assert_eq!(b.lieux()[1], [[b.sur("b"), b.sur("d")]]);
    // Fermée, elle ne compte plus.
    b.vie(move |vie| vie.fermer(deux));
    b.demande(b.dossier("e"), EnOnglet);
    assert_eq!(b.lieux(), [[[b.sur("a"), b.sur("c"), b.sur("e")]]]);
}

#[test]
fn cachee_la_derniere_fenetre_ne_recoit_pas_d_onglet() {
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.creees();
    let numero = b.montrees()[0];
    activee(numero);
    b.vie(move |vie| vie.fermer(numero));
    b.demande(b.dossier("c"), EnOnglet);
    b.naitre();
    assert_eq!(b.lieux(), [[[b.sur("c")]]]);
}

#[test]
fn l_onglet_s_ouvre_dans_le_panneau_actif() {
    let b = Banc::vide();
    let (a, c) = (b.chemin("a"), b.chemin("b"));
    b.vie(|vie| vie.ouvrir_fenetre(Depart::sur(a, Some(c)), Instant::now()));
    b.creees();
    b.fenetre()
        .global::<Panneaux>()
        .invoke_prendre(CoteUi::Second);
    b.demande(b.dossier("d"), EnOnglet);
    assert_eq!(
        b.lieux(),
        [[vec![b.sur("a")], vec![b.sur("b"), b.sur("d")]]]
    );
}

#[test]
fn en_fenetre_chaque_dossier_a_la_sienne() {
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.creees();
    b.demande(b.dossier("b"), EnFenetre);
    b.naitre();
    assert_eq!(b.lieux(), [[[b.sur("a")]], [[b.sur("b")]]]);
}

#[test]
fn la_corbeille_et_ce_pc() {
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.creees();
    b.demande(Quoi::Corbeille, EnOnglet);
    b.demande(Quoi::Depart, EnOnglet);
    let corbeille = Lieu::page(IdPage::corbeille());
    let onglets = vec![b.sur("a"), corbeille.clone(), b.sur("f")];
    assert_eq!(b.lieux(), [[onglets.clone()]]);
    b.demande(Quoi::Corbeille, EnFenetre);
    b.naitre();
    assert_eq!(b.lieux(), [[onglets], [vec![corbeille]]]);
}

#[test]
fn une_demande_que_la_porte_n_attend_plus_ne_fait_rien() {
    let b = Banc::vide();
    let signal = Signal::nouveau().unwrap();
    let envoyer = |demande| b.vie(move |vie| vie.montrer_depuis_windows(demande, Instant::now()));
    // Il lui reste juste le temps de montrer : lue maintenant, elle le serait trop tard.
    envoyer(DepuisWindows::nouvelle(
        b.dossier("a"),
        signal.nom(),
        POUR_MONTRER,
    ));
    // Un nom qui n'est pas celui d'une porte.
    envoyer(DepuisWindows::nouvelle(
        b.dossier("a"),
        "Local\\autre",
        LONGTEMPS,
    ));
    let partie = DepuisWindows::nouvelle(b.dossier("a"), signal.nom(), LONGTEMPS);
    drop(signal);
    envoyer(partie);
    assert!(b.montrees().is_empty());
}

#[test]
fn un_chemin_relatif_ne_s_ouvre_pas() {
    let b = Banc::vide();
    let relatif = Quoi::Dossier(unites_du_chemin("a".as_ref()));
    let signal = b.demande(relatif, EnOnglet);
    assert!(b.montrees().is_empty() && !leve(&signal));
}

#[test]
fn trois_dossiers_d_un_coup_s_ouvrent_tous_dans_une_fenetre() {
    let b = Banc::vide();
    let signaux = ["a", "b", "c"].map(|nom| b.demande(b.dossier(nom), EnOnglet));
    assert_eq!(b.lieux(), [[[b.sur("a"), b.sur("b"), b.sur("c")]]]);
    assert!(!signaux.iter().any(leve));
    b.creees();
    assert!(signaux.iter().all(leve));
}

/// Récif n'était pas lancé : la porte l'a démarré, et il prépare sa fenêtre en fond quand les dossiers arrivent.
#[test]
fn pendant_une_naissance_en_fond_trois_dossiers_font_trois_onglets() {
    let b = Banc::vide();
    b.vie(|vie| vie.preparer_en_fond(Instant::now()));
    let signaux = ["a", "b", "c"].map(|nom| b.demande(b.dossier(nom), EnOnglet));
    assert!(b.montrees().is_empty());
    b.vivre(Duration::from_secs(3));
    b.creees();
    assert_eq!(b.lieux(), [[[b.sur("a"), b.sur("b"), b.sur("c")]]]);
    assert!(signaux.iter().all(leve));
}

#[test]
fn en_file_une_demande_que_la_porte_n_attend_plus_ne_s_ouvre_pas() {
    let b = Banc::vide();
    b.vie(|vie| vie.preparer_en_fond(Instant::now()));
    // Le délai passé, l'Explorateur s'est ouvert.
    drop(b.demande(b.dossier("a"), EnOnglet));
    let signal = b.demande(b.dossier("b"), EnOnglet);
    b.vivre(Duration::from_secs(3));
    assert_eq!(b.lieux(), [[[b.sur("b")]]]);
    b.creees();
    assert!(leve(&signal));
}

#[test]
fn une_boite_ouverte_envoie_le_dossier_dans_une_autre_fenetre() {
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.creees();
    b.fenetre().global::<SectionPages>().invoke_nouvelle();
    assert!(b.fenetre().global::<Boites>().get_ouverte());
    b.demande(b.dossier("b"), EnOnglet);
    b.naitre();
    assert_eq!(b.lieux(), [[[b.sur("a")]], [[b.sur("b")]]]);
}

impl Banc {
    /// Le dossier `nom`, qu'une autre appli vient d'ouvrir, avec les fichiers `x.txt` et `y.txt`.
    fn montrer_pour_choisir(&self, nom: &str) -> u64 {
        for fichier in ["x.txt", "y.txt"] {
            std::fs::write(self.chemin(nom).join(fichier), "").unwrap();
        }
        self.demande(self.dossier(nom), EnOnglet);
        self.creees();
        self.montrees()[0]
    }

    /// Ce que la porte apprend : vrai si l'élément se choisit.
    fn choisir_d_ailleurs(&self, dossier: &str, nom: &str) -> bool {
        let choix = Choix::nouveau(&self.chemin(dossier), nom.as_ref(), LONGTEMPS);
        let (choix, verdict) = choix.unwrap();
        self.vie(move |vie| vie.choisir_d_ailleurs(&choix));
        verdict
            .attendre(Duration::ZERO)
            .expect("la porte attend une réponse")
    }

    /// Ce qui attend d'être lu pour se choisir dans l'onglet montré.
    fn attendus(&self, numero: u64) -> Vec<std::ffi::OsString> {
        essais::attendus_de(numero)
    }
}

#[test]
fn l_element_qu_une_autre_appli_nomme_se_choisit() {
    let b = Banc::vide();
    let numero = b.montrer_pour_choisir("a");
    assert!(b.choisir_d_ailleurs("a", "x.txt"));
    assert_eq!(b.attendus(numero), ["x.txt"]);
    assert_eq!(b.lieux()[0][0].len(), 1, "sans onglet ni pas de plus");
    // Une fois par ouverture : un second choix n'y a plus droit.
    assert!(!b.choisir_d_ailleurs("a", "y.txt"));
    assert_eq!(b.attendus(numero), ["x.txt"]);
}

#[test]
fn un_choix_tardif_ne_choisit_rien() {
    // Un autre onglet s'est ouvert, puis le même dossier dans un autre onglet que celui de la demande.
    let b = Banc::vide();
    let numero = b.montrer_pour_choisir("a");
    assert!(liaison::ouvrir_d_ailleurs(numero, Some(b.sur("b"))));
    assert!(!b.choisir_d_ailleurs("a", "x.txt"));
    assert!(b.attendus(numero).is_empty());
    b.montrer_pour_choisir("a");
    assert!(liaison::ouvrir_d_ailleurs(numero, Some(b.sur("a"))));
    assert!(!b.choisir_d_ailleurs("a", "x.txt"));
    assert!(b.attendus(numero).is_empty());
    // Le même onglet est parti ailleurs, puis revenu : la demande est passée.
    b.montrer_pour_choisir("a");
    essais::aller_pour_un_essai(numero, b.sur("c"));
    assert!(!b.choisir_d_ailleurs("a", "x.txt"));
    assert!(b.attendus(numero).is_empty());
    essais::aller_pour_un_essai(numero, b.sur("a"));
    assert!(!b.choisir_d_ailleurs("a", "x.txt"));
    assert!(b.attendus(numero).is_empty());
    // Dix secondes ont passé.
    b.montrer_pour_choisir("d");
    b.vie(|vie| vie.ailleurs.vieillir_les_montres());
    assert!(!b.choisir_d_ailleurs("d", "x.txt"));
    assert!(b.attendus(numero).is_empty());
}

#[test]
fn un_choix_pour_un_dossier_que_personne_n_a_demande_ne_fait_rien() {
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.creees();
    let numero = b.montrees()[0];
    assert!(!b.choisir_d_ailleurs("a", "x.txt"));
    assert!(b.attendus(numero).is_empty());
    // Une fenêtre fermée entre-temps ne revient pas.
    b.montrer_pour_choisir("b");
    b.vie(move |vie| vie.fermer(numero));
    assert!(!b.choisir_d_ailleurs("b", "x.txt"));
    assert!(b.montrees().is_empty());
}

/// Un clic dans la liste, puis une appli nomme un autre élément : la porte rouvre le dossier, où il se choisit, et
/// l'onglet d'origine garde le choix du clic.
#[test]
fn le_choix_de_l_utilisateur_reste() {
    let boucle = boucle_d_essai::tenir();
    let b = Banc::vide();
    let numero = b.montrer_pour_choisir("a");
    fiches::tourner(&boucle, numero);
    let choisi = |nom: &str| {
        let choisis = essais::chemins_choisis(numero);
        assert!(
            matches!(&choisis[..], [c] if c.ends_with(nom)),
            "{choisis:?}"
        );
    };
    let ui = b.fenetre();
    let panneaux = ui.global::<Panneaux>();
    panneaux.invoke_cliquer_ligne(CoteUi::Premier, 0, false, false);
    choisi("x.txt");
    assert!(!b.choisir_d_ailleurs("a", "y.txt"));
    choisi("x.txt");

    b.montrer_pour_choisir("a");
    assert!(b.choisir_d_ailleurs("a", "y.txt"));
    fiches::tourner(&boucle, numero);
    choisi("y.txt");
    assert_eq!(b.lieux()[0][0].len(), 2);
    panneaux.invoke_activer_onglet(CoteUi::Premier, 0);
    fiches::tourner(&boucle, numero);
    choisi("x.txt");
}

/// On est parti ailleurs avant qu'une appli nomme un élément : la porte l'apprend, redemande le dossier, et il s'y
/// choisit.
#[test]
fn un_choix_refuse_se_reprend_une_fois_le_dossier_rouvert() {
    let b = Banc::vide();
    let numero = b.montrer_pour_choisir("a");
    essais::aller_pour_un_essai(numero, b.sur("c"));
    assert!(!b.choisir_d_ailleurs("a", "x.txt"));
    b.montrer_pour_choisir("a");
    assert_eq!(b.lieux(), [[vec![b.sur("c"), b.sur("a")]]]);
    assert!(b.choisir_d_ailleurs("a", "x.txt"));
    assert_eq!(b.attendus(numero), ["x.txt"]);
}

/// Réduite, elle ne se rouvre pas pour un choix : c'est la porte qui redemande le dossier.
#[test]
fn une_fenetre_reduite_ne_prend_pas_de_choix() {
    let b = Banc::vide();
    let numero = b.montrer_pour_choisir("a");
    b.fenetre().window().set_minimized(true);
    assert!(b.fenetre().window().is_minimized());
    assert!(!b.choisir_d_ailleurs("a", "x.txt"));
    assert!(b.fenetre().window().is_minimized());
    assert!(b.attendus(numero).is_empty());
}

#[test]
fn le_dossier_d_un_choix_se_lit_comme_celui_de_la_demande() {
    let b = Banc::vide();
    b.montrer_pour_choisir("a");
    assert!(b.choisir_d_ailleurs(r".\b\..\a\", "x.txt"));
}

#[test]
fn les_dossiers_montres_il_y_a_longtemps_s_oublient() {
    let b = Banc::vide();
    for _ in 0..3 {
        b.montrer_pour_choisir("a");
        b.vie(|vie| vie.ailleurs.vieillir_les_montres());
    }
    b.montrer_pour_choisir("b");
    assert_eq!(b.vie(|vie| vie.ailleurs.montres()), 1);
}

/// Lu avant que sa fenêtre se peigne, le dossier demandé sous un nom court a déjà pris son vrai nom (le dossier
/// temporaire de Windows se nomme souvent ainsi).
#[test]
fn un_dossier_lu_avant_sa_premiere_image_prend_un_choix() {
    let boucle = boucle_d_essai::tenir();
    let b = Banc::vide();
    let signal = b.demande(b.dossier("a"), EnOnglet);
    fiches::tourner(&boucle, b.montrees()[0]);
    b.creees();
    assert!(leve(&signal));
    assert!(b.choisir_d_ailleurs("a", "x.txt"));
}

/// Le dossier se lit pour de vrai : l'élément finit choisi, et lui seul.
#[test]
fn l_element_nomme_finit_selectionne() {
    let boucle = boucle_d_essai::tenir();
    let b = Banc::vide();
    // L'élément arrive avant la lecture du dossier, puis après.
    for (dossier, lu) in [("a", false), ("b", true)] {
        let numero = b.montrer_pour_choisir(dossier);
        if lu {
            fiches::tourner(&boucle, numero);
        }
        assert!(b.choisir_d_ailleurs(dossier, "y.txt"), "{dossier}");
        fiches::tourner(&boucle, numero);
        let choisis = essais::chemins_choisis(numero);
        let [choisi] = &choisis[..] else {
            panic!("{choisis:?}")
        };
        // Le dossier temporaire peut se nommer en court, puis en long.
        assert!(choisi.ends_with(PathBuf::from(dossier).join("y.txt")));
        assert!(b.attendus(numero).is_empty());
    }
}
