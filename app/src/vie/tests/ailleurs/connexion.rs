//! Quand un hôte se joint, et ce qui se passe pendant qu'il se tait.

use std::time::Instant;

use recif_core::distant::{Alias, Panne};
use recif_ui::ListeUi;
use slint::Model;

use super::*;
use crate::journal::essai::lignes_avec;

const DEUX: CoteUi = CoteUi::Second;
/// Les lignes de la section « Ailleurs ».
const TELEPHONE: i32 = 0;
const ALPHA: i32 = 1;
const BETA: i32 = 3;

fn serveur(alias: &str) -> Hote {
    Hote::Serveur(Alias::new(alias).unwrap())
}

impl Essai {
    fn sur_ce_pc() -> Self {
        let e = Self::rouvrant(Vec::new());
        assert!(e.fictif.lieux.gestes().is_empty());
        e
    }

    fn hote(&self, rang: i32, nouvel_onglet: bool) {
        (self.ui.global::<SectionAilleurs>()).invoke_ouvrir(rang, nouvel_onglet);
        self.tourner();
    }

    fn liste(&self) -> ListeUi {
        self.ui.global::<Panneaux>().get_liste_1()
    }

    /// Ce qui se dit à la place de la liste, et son bouton.
    fn dit(&self) -> (String, String) {
        let liste = self.liste();
        (liste.message.into(), liste.bouton.into())
    }

    fn titres(&self) -> Vec<String> {
        let onglets = self.ui.global::<Panneaux>().get_onglets_1().onglets;
        onglets.iter().map(|o| o.titre.to_string()).collect()
    }

    /// Attend que les hôtes aient reçu ce nombre de demandes de connexion : leurs fils n'ont pas de rendez-vous.
    fn attendre_les_connexions(&self, combien: usize) {
        let debut = Instant::now();
        while self.fictif.lieux.compte(Geste::Ouvrir) < combien {
            assert!(debut.elapsed() < Duration::from_secs(60), "{combien}");
            std::thread::yield_now();
        }
        assert_eq!(self.fictif.lieux.compte(Geste::Ouvrir), combien);
    }

    fn taper_l_adresse(&self, adresse: &str) {
        self.geste(|p| p.invoke_saisir(UN));
        self.geste(|p| p.invoke_valider_saisie(UN, adresse.into()));
    }
}

#[test]
fn ailleurs_affiche_le_serveur_multimedia_et_ouvre_ses_dossiers() {
    let e = Essai::sur_ce_pc();
    let hote = e.fictif.lieux.multimedia("Box du salon");
    e.fictif.lieux.dossier(&hote, "/Fichiers/Disque");
    e.texte(&char::from(Key::F5).to_string(), false, false);
    let section = e.ui.global::<SectionAilleurs>();
    let rang = section
        .get_hotes()
        .iter()
        .position(|h| h.nom == "Box du salon")
        .unwrap() as i32;
    assert!(e.fictif.lieux.gestes().is_empty());
    let avant = e.titres().len();
    e.hote(rang, true);
    assert_eq!(e.titres().len(), avant + 1);
    assert_eq!(section.get_ouvert(), rang);
    assert_eq!(e.noms(Cote::Premier), ["Fichiers"]);
    e.geste(|p| p.invoke_ouvrir_ligne(UN, 0));
    assert_eq!(e.noms(Cote::Premier), ["Disque"]);
    assert_eq!(section.get_ouvert(), rang);
}

#[test]
fn depuis_ce_pc_un_serveur_multimedia_se_parcourt_comme_dans_windows() {
    let e = Essai::sur_ce_pc();
    let hote = e.fictif.lieux.multimedia("Maison");
    e.fictif
        .lieux
        .fichier(&hote, "/Fichiers/Photos/Été/notes.md", "abc");
    e.taper_l_adresse(r"Ce PC\Maison\Fichiers\Photos");
    assert_eq!(e.noms(Cote::Premier), ["Été"]);
    e.geste(|p| p.invoke_ouvrir_ligne(UN, 0));
    assert_eq!(e.noms(Cote::Premier), ["notes.md"]);
    let segments = e.ui.global::<Panneaux>().get_adresse_1().segments;
    let noms: Vec<_> = segments.iter().map(|s| s.nom.to_string()).collect();
    assert_eq!(noms, ["Maison", "Fichiers", "Photos", "Été"]);
    e.geste(|p| p.invoke_precedent(UN));
    assert_eq!(e.noms(Cote::Premier), ["Été"]);
}

/// Ni l'ouverture, ni le temps qui passe, ni les onglets et le second panneau qu'on regarde. Un geste en joint un, et un seul.
#[test]
fn ouvrir_recif_ne_connecte_rien() {
    let telephone = recif_distant::Faux::default().telephone("SERIE-1", "Téléphone d'essai");
    let e = Essai::rouvrant(vec![
        retenus(vec![app(), lieu(serveur("beta"), "/root")]),
        retenus(vec![lieu(telephone, "/sdcard")]),
    ]);
    let panneaux = e.ui.global::<Panneaux>();
    assert!(panneaux.get_double());
    let hotes = e.ui.global::<SectionAilleurs>().get_hotes();
    let hotes: Vec<_> = hotes.iter().map(|hote| hote.nom.to_string()).collect();
    assert_eq!(hotes, ["Téléphone", "alpha", "Docker", "beta", "Docker"]);
    let pas_connecte = ("Pas connecté".to_owned(), "Se connecter".to_owned());
    let personne = |quoi: &str| assert_eq!(e.fictif.lieux.gestes(), [], "{quoi}");
    assert_eq!(e.dit(), pas_connecte);
    e.banc.vivre(Duration::from_secs(600));
    e.tourner();
    personne("au repos");
    e.geste(|p| p.invoke_activer_onglet(UN, 1));
    e.geste(|p| p.invoke_nouvel_onglet(UN));
    assert_eq!(e.dit(), pas_connecte);
    e.geste(|p| p.invoke_basculer_double());
    e.geste(|p| p.invoke_basculer_double());
    e.geste(|p| p.invoke_filtrer(UN, "a".into()));
    e.geste(|p| p.invoke_fermer_recherche(UN));
    personne("onglets, second panneau, recherche");

    // Un clic sur le bouton : son hôte, et lui seul.
    e.geste(|p| p.invoke_activer_onglet(UN, 1));
    e.geste(|p| p.invoke_agir_ailleurs(UN, "Se connecter".into()));
    assert_eq!(e.noms(Cote::Premier), ["b.txt"]);
    let joints = e.fictif.lieux.gestes();
    assert!(joints.iter().all(|(hote, _)| *hote == serveur("beta")));
    assert_eq!(e.fictif.lieux.compte(Geste::Ouvrir), 1);
    assert_eq!(panneaux.get_liste_2().bouton, "Se connecter");
}

/// Entrée et F5 connectent aussi (R2223).
fn cette_touche_connecte(touche: Key) {
    let e = Essai::nouveau();
    e.texte(&char::from(touche).to_string(), false, false);
    assert_eq!(e.noms(Cote::Premier), NOMS);
}

#[test]
fn entree_connecte() {
    cette_touche_connecte(Key::Return);
}

#[test]
fn f5_connecte() {
    cette_touche_connecte(Key::F5);
}

#[test]
fn quitter_pendant_la_connexion_ne_fige_rien() {
    let e = Essai::sur_ce_pc();
    let alpha = serveur("alpha");
    e.fictif.lieux.taire(&alpha, true);
    e.hote(ALPHA, false);
    e.attendre_les_connexions(1);
    assert_eq!(e.dit(), (String::new(), String::new()));
    assert_eq!(e.ui.global::<SectionAilleurs>().get_ouvert(), ALPHA);
    e.banc.vivre(Duration::from_millis(400));
    e.tourner();
    let attente = ("Connexion à alpha…".to_owned(), "Arrêter".to_owned());
    assert_eq!(e.dit(), attente);

    // L'onglet va sur ce PC : son dossier se lit, et la demande est laissée tomber sans attendre l'hôte.
    std::fs::write(e.banc.chemin(r"a\ici.txt"), "ici").unwrap();
    e.taper_l_adresse(e.banc.chemin("a").to_str().unwrap());
    assert_eq!(e.noms(Cote::Premier), ["ici.txt"]);
    assert_eq!(e.ui.global::<SectionAilleurs>().get_ouvert(), -1);
    // Son fil est libre : une autre demande arrive jusqu'à l'hôte, qui se tait toujours.
    e.hote(ALPHA, true);
    e.attendre_les_connexions(2);
    assert_eq!(e.fictif.lieux.sessions_ouvertes(), 0);

    // « Arrêter », puis l'hôte reparle : rien de ce qui a été quitté ne revient.
    e.banc.vivre(Duration::from_millis(400));
    e.tourner();
    e.geste(|p| p.invoke_agir_ailleurs(UN, "Arrêter".into()));
    let arrete = (Panne::Arretee.phrase().to_owned(), "Réessayer".to_owned());
    assert_eq!(e.dit(), arrete);
    // Un second relâché d'« Arrêter », alors que « Réessayer » a pris sa place, ne relance rien.
    e.geste(|p| p.invoke_agir_ailleurs(UN, "Arrêter".into()));
    assert_eq!(e.dit(), arrete);
    e.fictif.lieux.taire(&alpha, false);
    e.banc.vivre(Duration::from_secs(1));
    e.tourner();
    assert_eq!(e.dit(), arrete);
    e.geste(|p| p.invoke_agir_ailleurs(UN, "Réessayer".into()));
    assert_eq!(e.noms(Cote::Premier), ["jeux"]);
    e.geste(|p| p.invoke_activer_onglet(UN, 0));
    assert_eq!(e.noms(Cote::Premier), ["ici.txt"]);
}

/// Un dossier déjà montré qui se relit chez un hôte devenu muet se dit dans la barre d'état, élément choisi ou non, et s'y
/// arrête ; la liste reste.
#[test]
fn une_relecture_qui_dure_s_arrete_depuis_la_barre() {
    let e = Essai::nouveau();
    e.dans_app();
    e.choisir(FICHIER);
    let alpha = serveur("alpha");
    let barre = || {
        let etat = e.ui.global::<Panneaux>().get_etat_1();
        (etat.chemin.texte.to_string(), etat.bouton.to_string())
    };
    assert_eq!(barre(), (String::new(), String::new()));
    e.fictif.lieux.taire(&alpha, true);
    let f5 = char::from(Key::F5).to_string();
    let relire = || {
        e.texte(&f5, false, false);
        e.banc.vivre(Duration::from_millis(400));
        e.tourner();
    };
    relire();
    // L'hôte est joint : ce n'est plus la connexion qui dure.
    let attente = |phrase: &str| (phrase.to_owned(), "Arrêter".to_owned());
    assert_eq!(barre(), attente("Lecture chez alpha…"));
    e.geste(|p| p.invoke_agir_ailleurs(UN, "Arrêter".into()));
    assert_eq!(barre(), (Panne::Arretee.phrase().to_owned(), String::new()));
    assert_eq!(e.noms(Cote::Premier), NOMS);
    // La session perdue, c'est elle qui se dit.
    tout_oublier();
    relire();
    assert_eq!(barre(), attente("Connexion à alpha…"));
}

/// La session meurt pendant une relecture et se rouvre sans finir : c'est la connexion qui dure, même si la lecture se
/// disait déjà.
#[test]
fn une_session_qui_meurt_en_route_dit_la_connexion() {
    let e = Essai::nouveau();
    e.dans_app();
    let alpha = serveur("alpha");
    let connexions = e.fictif.lieux.compte(Geste::Ouvrir);
    e.fictif.lieux.taire(&alpha, true);
    e.texte(&char::from(Key::F5).to_string(), false, false);
    e.banc.vivre(Duration::from_millis(400));
    e.tourner();
    let dit = || {
        let etat = e.ui.global::<Panneaux>().get_etat_1();
        etat.chemin.texte.to_string()
    };
    assert_eq!(dit(), "Lecture chez alpha…");
    let muet = alpha.clone();
    (e.fictif.lieux).pendant(&alpha, Geste::Lister, move |faux| faux.taire(&muet, true));
    (e.fictif.lieux).rater(&alpha, Geste::Lister, Panne::Coupee);
    e.fictif.lieux.taire(&alpha, false);
    e.attendre_les_connexions(connexions + 1);
    e.tourner();
    assert_eq!(dit(), "Connexion à alpha…");
}

/// Ce qui ne fait rien dans un lieu distant est éteint, et dit pourquoi ; la recherche, tant que rien n'est montré.
#[test]
fn ce_qui_ne_fait_rien_ailleurs_est_eteint() {
    let e = Essai::nouveau();
    assert_ne!(e.liste().refus_de_chercher, "", "pas connecté");
    e.dans_app();
    assert_eq!(e.liste().refus_de_chercher, "");

    // La vue à plat, dernière option du menu : ni au clic, ni à la touche.
    e.geste(|p| p.invoke_ouvrir_options(UN, 600.0, 700.0));
    let options = e.ui.get_menu_options();
    let rang = options.row_count() - 1;
    let a_plat = options.row_data(rang).unwrap();
    assert_eq!(a_plat.libelle, "Vue à plat");
    assert_ne!(a_plat.pourquoi, "");
    assert!((options.iter().take(rang)).all(|option| option.pourquoi.is_empty()));
    e.ui.invoke_choisir_option(rang as i32);
    e.tourner();
    assert!(!e.ui.get_menu_options().row_data(rang).unwrap().coche);

    e.taper_l_adresse(e.banc.chemin("").to_str().unwrap());
    assert_eq!(e.liste().refus_de_chercher, "");
}

/// Éteinte, la recherche ne s'ouvre ni par sa touche, ni en tapant une lettre : la raison se dit.
#[test]
fn la_recherche_eteinte_l_est_aussi_au_clavier() {
    type Geste = fn(&Essai);
    let gestes: [(&str, Geste); 3] = [
        ("Ctrl+F", |e| e.geste(|p| p.invoke_chercher(UN, false))),
        ("Ctrl+Maj+F", |e| e.geste(|p| p.invoke_chercher(UN, true))),
        ("une lettre", |e| e.texte("a", false, false)),
    ];
    let e = Essai::nouveau();
    let cherche = || e.ui.global::<Panneaux>().get_adresse_1().cherche;
    let refus = format!("{}.", e.liste().refus_de_chercher);
    for (nom, geste) in gestes {
        geste(&e);
        assert!(!cherche(), "{nom}");
        assert_eq!(e.ui.get_etat_avis().texte, refus, "{nom}");
    }
    e.dans_app();
    for (nom, geste) in gestes {
        geste(&e);
        assert!(cherche(), "{nom}, un dossier montré");
        e.texte(&char::from(Key::Escape).to_string(), false, false);
        assert!(!cherche(), "{nom}, refermée");
    }
}

#[test]
fn un_hote_muet_ne_retient_pas_les_autres() {
    let e = Essai::sur_ce_pc();
    let alpha = serveur("alpha");
    e.fictif.lieux.taire(&alpha, true);
    e.hote(ALPHA, false);
    e.attendre_les_connexions(1);
    e.hote(BETA, true);
    assert_eq!(e.noms(Cote::Premier), ["b.txt"]);
    e.hote(TELEPHONE, true);
    assert_eq!(e.noms(Cote::Premier), ["DCIM"]);
    e.geste(|p| p.invoke_nouvel_onglet(UN));
    e.taper_l_adresse(e.banc.chemin("").to_str().unwrap());
    assert!(e.noms(Cote::Premier).contains(&"a".to_owned()));
    // Il reparle : son onglet, resté derrière, a sa liste.
    e.fictif.lieux.taire(&alpha, false);
    e.geste(|p| p.invoke_activer_onglet(UN, 0));
    assert_eq!(e.noms(Cote::Premier), ["jeux"]);
}

/// Un dossier s'ouvre dans l'onglet, dans un autre, en face ; il se ferme, se rouvre et se remonte comme un dossier de ce
/// PC. Rien n'en entre dans les Récents.
#[test]
fn un_dossier_distant_s_ouvre_comme_un_dossier() {
    let e = Essai::nouveau();
    crate::recents::charger_pour_un_essai(e.banc.chemin("recents.json"), Vec::new());
    e.dans_app();
    let action = |action: crate::actions::Action| {
        e.choisir(DOSSIER);
        e.ui.invoke_choisir_action(vers_ui(action));
        e.tourner();
    };
    action(crate::actions::Action::Ouvrir);
    assert_eq!(e.noms(Cote::Premier), ["a.txt"]);
    let panneaux = e.ui.global::<Panneaux>();
    let segments = || {
        let segments = panneaux.get_adresse_1().segments;
        segments
            .iter()
            .map(|s| s.nom.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(segments(), ["alpha", "srv", "app", "src"]);
    e.geste(|p| p.invoke_precedent(UN));
    assert_eq!(e.noms(Cote::Premier), NOMS);
    e.geste(|p| p.invoke_aller_segment(UN, 1));
    assert_eq!(e.noms(Cote::Premier), ["app"]);
    e.geste(|p| p.invoke_precedent(UN));

    action(crate::actions::Action::OuvrirNouvelOnglet);
    assert_eq!(e.titres(), ["app", "src"]);
    e.geste(|p| p.invoke_fermer_onglet(UN, 1));
    e.geste(|p| p.invoke_rouvrir_onglet());
    assert_eq!(e.titres(), ["app", "src"]);
    assert_eq!(e.noms(Cote::Premier), ["a.txt"]);
    e.geste(|p| p.invoke_parent(UN));
    assert_eq!(e.noms(Cote::Premier), NOMS);

    action(crate::actions::Action::OuvrirEnFace);
    assert!(panneaux.get_double());
    assert_eq!(e.noms(Cote::Second), ["a.txt"]);
    e.geste(|p| p.invoke_fermer_onglet(DEUX, 0));

    // Sans dossier où garder la copie, un fichier ne s'ouvre pas : rien ne part.
    e.geste(|p| p.invoke_ouvrir_ligne(UN, FICHIER as i32));
    assert_eq!(
        e.ui.get_etat_avis().texte,
        "Windows ne dit pas où garder la copie : le fichier ne s'est pas ouvert."
    );
    e.intact("ouvrir");
    assert!(crate::recents::est_actif());
    crate::recents::avec(|recents| assert!(recents.est_vide()));
    assert_eq!(
        e.fictif.lieux.compte(Geste::Ouvrir),
        1,
        "une session en tout"
    );
}

/// L'adresse se tape, depuis ce PC et depuis l'hôte.
#[test]
fn une_adresse_distante_se_tape() {
    let e = Essai::sur_ce_pc();
    e.taper_l_adresse("alpha:/srv/app");
    assert_eq!(e.noms(Cote::Premier), NOMS);
    e.taper_l_adresse("/srv");
    assert_eq!(e.noms(Cote::Premier), ["app"]);
    e.taper_l_adresse("sftp://beta/root");
    assert_eq!(e.noms(Cote::Premier), ["b.txt"]);
    e.taper_l_adresse("beta:/nulle part");
    let introuvable = Panne::Introuvable.phrase().to_owned();
    assert_eq!(e.dit(), (introuvable, "Réessayer".to_owned()));
}

/// « Quel téléphone ? » au clavier : d'office le premier qui est prêt ; les flèches en visent un autre, Entrée l'ouvre.
#[test]
fn un_telephone_se_choisit_au_clavier() {
    let e = Essai::sur_ce_pc();
    let lieux = &e.fictif.lieux;
    let un = lieux.telephone("SERIE-1", "Téléphone d'essai");
    let deux = lieux.telephone("SERIE-2", "Autre téléphone");
    lieux.dossier(&deux, "/sdcard/Autre");
    lieux.fermer(&un, Some(Panne::NonAutorise));
    let touche = |touche: Key| e.texte(&char::from(touche).to_string(), false, false);
    let vises = || -> Vec<bool> {
        let liste = e.ui.global::<Panneaux>().get_liste_1();
        liste.telephones.iter().map(|t| t.vise).collect()
    };
    e.hote(TELEPHONE, false);
    assert_eq!(vises(), [false, true, false]);
    touche(Key::UpArrow);
    assert_eq!(vises(), [true, false, false]);
    touche(Key::UpArrow);
    assert_eq!(vises(), [true, false, false]);
    touche(Key::End);
    touche(Key::DownArrow);
    assert_eq!(vises(), [false, false, true]);
    touche(Key::Return);
    assert_eq!(e.noms(Cote::Premier), ["Autre"]);
    assert_eq!(vises(), [false; 0]);
}

/// Ni alias, ni dossier, ni fichier, ni numéro de série : rien que des nombres et le genre de l'hôte.
#[test]
fn le_journal_ne_nomme_rien() {
    const SECRET: &str = "nejamaisdire";
    let e = Essai::sur_ce_pc();
    let lieux = &e.fictif.lieux;
    let hote = lieux.serveur(&format!("{SECRET}-hote"));
    let ici = format!("/root/{SECRET}-dossier");
    lieux.fichier(&hote, format!("{ici}/{SECRET}.txt"), SECRET);
    let telephone = lieux.telephone(&format!("{SECRET}1"), &format!("{SECRET} appareil"));
    lieux.dossier(&telephone, format!("/sdcard/{SECRET}"));
    // Le nouvel hôte paraît dans la section à F5.
    e.texte(&char::from(Key::F5).to_string(), false, false);
    e.hote(BETA + 2, false);
    e.geste(|p| p.invoke_ouvrir_ligne(UN, 0));
    assert_eq!(e.noms(Cote::Premier), [format!("{SECRET}.txt")]);
    e.geste(|p| p.invoke_cliquer_ligne(UN, 0, false, false));
    e.geste(|p| p.invoke_ouvrir_ligne(UN, 0));
    e.geste(|p| p.invoke_derouler(UN, 1, 100.0));
    e.ui.invoke_fermer_menu();
    e.geste(|p| p.invoke_filtrer(UN, SECRET.into()));
    for panne in [Panne::Coupee, Panne::DroitRefuse] {
        lieux.rater(&hote, Geste::Lister, panne);
        e.geste(|p| p.invoke_nouvel_onglet(UN));
    }
    lieux.fermer(&hote, Some(Panne::Refuse));
    tout_oublier();
    e.geste(|p| p.invoke_nouvel_onglet(UN));
    e.hote(TELEPHONE, true);
    e.geste(|p| p.invoke_choisir_telephone(UN, 1));
    assert_eq!(e.noms(Cote::Premier), [SECRET]);
    assert_eq!(lignes_avec(SECRET), Vec::<String>::new());
    assert!(!lignes_avec("Lecture chez un serveur").is_empty());
    assert!(!lignes_avec("Connexion à un téléphone").is_empty());
}
