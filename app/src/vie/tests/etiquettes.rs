//! Les étiquettes par les vrais rappels de l'interface, d'une fenêtre que rien ne montre, sur de vrais fichiers. Le
//! vrai `etiquettes.json` n'est jamais lu : ici, elles ne vivent qu'en mémoire.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use recif_core::disposition::Cote;
use recif_core::entree::Entree;
use recif_core::etiquettes::Couleur;
use recif_sys::liste::vraie_casse;
use recif_ui::{ApercuUi, CoteUi, EtiquettesDuMenu, FenetrePrincipale, Panneaux};
use slint::platform::Key;
use slint::{Model, PhysicalSize};

use super::fiches::tourner;
use super::session::Banc;
use super::*;
use crate::actions::Action;
use crate::etiquettes;
use crate::exterieur::{self, Exterieur, Fictif};
use crate::incidents::boucle_d_essai::{self, Travail};
use crate::liaison::essais::{
    a_cherche_des_etiquettes, basculer_la_vue_a_plat, chemins_choisis, lecture_et_defilement,
    lignes_de, rang_de, vers_ui,
};

struct Essai {
    banc: Banc,
    fictif: Rc<Fictif>,
    ui: FenetrePrincipale,
    numero: u64,
    boucle: Receiver<Travail>,
    /// Le dossier montré, écrit comme la liste l'écrit.
    dossier: PathBuf,
}

impl Drop for Essai {
    fn drop(&mut self) {
        etiquettes::lacher();
    }
}

impl Essai {
    /// Une fenêtre sur le dossier `a`, qui contient `x` et `y`.
    fn nouveau() -> Self {
        let boucle = boucle_d_essai::tenir();
        let fictif = Rc::new(Fictif::default());
        exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
        let banc = Banc::vide();
        for nom in ["x", "y"] {
            std::fs::write(banc.chemin("a").join(nom), nom).unwrap();
        }
        banc.ouvrir(Some("a"));
        let dossier = vraie_casse(&banc.chemin("a")).unwrap();
        let essai = Self {
            ui: banc.fenetre(),
            numero: banc.montrees()[0],
            banc,
            fictif,
            boucle,
            dossier,
        };
        // Une fenêtre en mémoire doit pouvoir montrer les deux panneaux, même sur un petit écran.
        essai.ui.window().set_size(PhysicalSize::new(1600, 900));
        essai.tourner();
        essai
    }

    fn tourner(&self) {
        tourner(&self.boucle, self.numero);
    }

    fn choisir(&self, noms: &[&str]) {
        for (n, nom) in noms.iter().enumerate() {
            let rang = rang_de(self.numero, &self.dossier.join(nom)).unwrap();
            let panneaux = self.ui.global::<Panneaux>();
            panneaux.invoke_cliquer_ligne(CoteUi::Premier, rang, n > 0, false);
            self.tourner();
        }
        assert_eq!(chemins_choisis(self.numero).len(), noms.len());
    }

    /// Le seul `nom` de `dossier`, que montre le panneau.
    fn choisir_dans(&self, dossier: &std::path::Path, nom: &str) {
        let rang = rang_de(self.numero, &vraie_casse(dossier).unwrap().join(nom)).unwrap();
        self.geste(|p| p.invoke_cliquer_ligne(CoteUi::Premier, rang, false, false));
    }

    fn etiqueter(&self, numero: i32) {
        self.ui.global::<EtiquettesDuMenu>().invoke_choisir(numero);
        self.tourner();
    }

    fn annuler(&self) {
        self.ui.invoke_choisir_action(vers_ui(Action::Annuler));
        self.tourner();
    }

    fn avis(&self) -> String {
        self.ui.get_etat_avis().texte.to_string()
    }

    fn couleurs(&self) -> HashMap<OsString, Couleur> {
        let Some(recherche) = etiquettes::chercher(&self.dossier) else {
            return HashMap::new();
        };
        let releve = recherche.lire();
        releve.map_or_else(HashMap::new, |releve| {
            etiquettes::rapprocher(&releve).unwrap()
        })
    }
}

impl Essai {
    /// Ce que montre ce côté : les noms étiquetés, et le numéro et le nom de leur couleur.
    fn bandes(&self, cote: Cote) -> Vec<(String, i32, String)> {
        bandes_de(self.numero, cote)
    }

    fn geste(&self, geste: impl FnOnce(Panneaux)) {
        geste(self.ui.global::<Panneaux>());
        self.tourner();
    }

    /// Le panneau actif va dans ce dossier du banc.
    fn aller(&self, cote: CoteUi, nom: &str) {
        let chemin = self.banc.chemin(nom).display().to_string();
        self.geste(|p| {
            p.invoke_saisir(cote);
            p.invoke_valider_saisie(cote, chemin.into());
        });
    }

    /// Les lignes « Étiquette » de l'aperçu : la couleur de la bande, et le nom.
    fn dans_l_apercu(&self) -> Vec<(i32, String)> {
        let infos = self.ui.global::<ApercuUi>().get_vue().infos;
        let lignes = infos.iter().filter(|info| info.libelle == "Étiquette");
        lignes
            .map(|info| (info.etiquette, info.abreges.row_data(0).unwrap().into()))
            .collect()
    }

    /// Le menu du clic droit sur ce qui est choisi, et ce que son sous-menu coche.
    fn cochee(&self) -> Option<String> {
        let rang = rang_de(self.numero, &chemins_choisis(self.numero)[0]).unwrap();
        self.geste(|p| p.invoke_menu_ligne(CoteUi::Premier, rang, 300.0, 200.0, false));
        let menu = self.ui.global::<EtiquettesDuMenu>();
        let cochee = menu.get_cochee();
        let ligne = menu.get_etiquettes().iter().find(|e| e.numero == cochee);
        ligne.map(|ligne| ligne.nom.into())
    }
}

fn bandes_de(numero: u64, cote: Cote) -> Vec<(String, i32, String)> {
    let lignes = lignes_de(numero, cote).into_iter();
    let etiquetees = lignes.filter(|l| l.etiquette != 0 || !l.nom_etiquette.is_empty());
    etiquetees
        .map(|l| (l.nom.into(), l.etiquette, l.nom_etiquette.into()))
        .collect()
}

fn bande(nom: &str, couleur: Couleur) -> (String, i32, String) {
    (nom.into(), couleur.numero(), couleur.libelle().into())
}

/// Une couleur ne parle jamais seule : sa ligne la nomme, le sous-menu et l'aperçu aussi.
#[test]
fn la_couleur_a_toujours_son_nom() {
    let e = Essai::nouveau();
    e.choisir(&["x"]);
    assert_eq!(e.dans_l_apercu(), []);
    assert_eq!(e.cochee().as_deref(), Some("Aucune"));
    for &couleur in Couleur::TOUS.iter() {
        e.etiqueter(couleur.numero());
        assert_eq!(e.bandes(Cote::Premier), [bande("x", couleur)]);
        let attendue = (couleur.numero(), couleur.libelle().to_owned());
        assert_eq!(e.dans_l_apercu(), [attendue]);
        assert_eq!(e.cochee().as_deref(), Some(couleur.libelle()));
    }
    let lignes = e.ui.global::<EtiquettesDuMenu>().get_etiquettes();
    let mut attendues: Vec<_> = Couleur::TOUS
        .iter()
        .map(|c| (c.numero(), c.libelle()))
        .collect();
    attendues.push((0, "Aucune"));
    let lignes: Vec<_> = lignes.iter().map(|l| (l.numero, l.nom)).collect();
    assert_eq!(lignes.len(), attendues.len());
    for (ligne, attendue) in lignes.iter().zip(attendues) {
        assert_eq!((ligne.0, ligne.1.as_str()), attendue);
    }
    e.etiqueter(0);
    assert_eq!(e.bandes(Cote::Premier), []);
    assert_eq!(e.dans_l_apercu(), []);
}

/// Un clic ne relit pas le dossier, qu'une étiquette y soit ou non.
#[test]
fn un_choix_ne_relit_rien() {
    let e = Essai::nouveau();
    e.choisir(&["x"]);
    e.etiqueter(Couleur::Bleu.numero());
    let rang = rang_de(e.numero, &e.dossier.join("y")).unwrap();
    (e.ui.global::<Panneaux>()).invoke_cliquer_ligne(CoteUi::Premier, rang, false, false);
    assert!(!crate::liaison::essais::cherche_des_etiquettes(e.numero));
}

#[test]
fn un_melange_n_a_pas_de_coche() {
    let e = Essai::nouveau();
    e.choisir(&["x"]);
    e.etiqueter(Couleur::Rose.numero());
    e.choisir(&["x", "y"]);
    assert_eq!(e.cochee(), None);
    e.etiqueter(Couleur::Bleu.numero());
    assert!(
        e.ui.get_menu_genre() == recif_ui::GenreMenuUi::Aucun,
        "le menu s'est fermé"
    );
    assert_eq!(e.cochee().as_deref(), Some("Bleu"));
}

/// Elles arrivent après les lignes : rien ne se relit, la liste ne bouge pas.
#[test]
fn les_bandes_ne_deplacent_rien() {
    let e = Essai::nouveau();
    for n in 0..200 {
        std::fs::write(e.banc.chemin("c").join(format!("f{n:03}")), "f").unwrap();
    }
    e.aller(CoteUi::Premier, "c");
    e.ui.invoke_touche_liste(
        char::from(Key::End).to_string().into(),
        false,
        false,
        false,
        false,
        false,
    );
    e.tourner();
    let avant = lecture_et_defilement(e.numero);
    assert!(avant.1 > 0.0, "la liste a défilé");
    e.etiqueter(Couleur::Vert.numero());
    assert_eq!(e.bandes(Cote::Premier), [bande("f199", Couleur::Vert)]);
    assert_eq!(lecture_et_defilement(e.numero), avant);
}

/// La réponse d'un dossier quitté pendant sa lecture n'étiquette pas les mêmes noms du suivant.
#[test]
fn une_reponse_perimee_se_jette() {
    let e = Essai::nouveau();
    std::fs::write(e.banc.chemin("c").join("x"), "autre").unwrap();
    e.choisir(&["x"]);
    e.etiqueter(Couleur::Jaune.numero());
    assert_eq!(e.bandes(Cote::Premier), [bande("x", Couleur::Jaune)]);
    e.aller(CoteUi::Premier, "c");
    assert_eq!(e.bandes(Cote::Premier), []);
    // De retour, la réponse arrive après un autre départ.
    let retour = e.banc.chemin("a").display().to_string();
    let ailleurs = e.banc.chemin("c").display().to_string();
    let panneaux = || e.ui.global::<Panneaux>();
    panneaux().invoke_saisir(CoteUi::Premier);
    panneaux().invoke_valider_saisie(CoteUi::Premier, retour.into());
    while !crate::liaison::essais::cherche_des_etiquettes(e.numero) {
        e.boucle
            .recv_timeout(std::time::Duration::from_secs(60))
            .unwrap()();
    }
    panneaux().invoke_saisir(CoteUi::Premier);
    panneaux().invoke_valider_saisie(CoteUi::Premier, ailleurs.into());
    e.tourner();
    assert_eq!(e.bandes(Cote::Premier), []);
    e.aller(CoteUi::Premier, "a");
    assert_eq!(e.bandes(Cote::Premier), [bande("x", Couleur::Jaune)]);
}

/// Un geste pendant une lecture : c'est sa couleur qui reste, pas celle d'avant.
#[test]
fn un_geste_pendant_une_lecture_l_emporte() {
    let e = Essai::nouveau();
    e.choisir(&["x"]);
    e.etiqueter(Couleur::Jaune.numero());
    e.aller(CoteUi::Premier, "c");
    let retour = e.dossier.display().to_string();
    e.ui.global::<Panneaux>().invoke_saisir(CoteUi::Premier);
    (e.ui.global::<Panneaux>()).invoke_valider_saisie(CoteUi::Premier, retour.into());
    while !crate::liaison::essais::cherche_des_etiquettes(e.numero) {
        let limite = std::time::Duration::from_secs(60);
        e.boucle.recv_timeout(limite).unwrap()();
    }
    let cible = recif_sys::etiquettes::cible_de(&e.dossier.join("x")).unwrap();
    etiquettes::poser(&[cible], Some(Couleur::Bleu)).unwrap();
    e.tourner();
    assert_eq!(e.bandes(Cote::Premier), [bande("x", Couleur::Bleu)]);
}

/// Un geste ne relit pas un dossier dont le disque dort : sa couleur se montre, les autres restent. En y revenant, sa
/// liste vient de se lire, et ses couleurs aussi.
#[test]
fn un_geste_ne_reveille_pas_un_disque() {
    let e = Essai::nouveau();
    e.choisir(&["y"]);
    e.etiqueter(Couleur::Vert.numero());
    etiquettes::essais::endormir(&e.dossier);
    let avant = etiquettes::essais::lectures(&e.dossier);
    assert!(avant > 0);
    e.choisir(&["x"]);
    e.etiqueter(Couleur::Rouge.numero());
    let attendues = [bande("x", Couleur::Rouge), bande("y", Couleur::Vert)];
    assert_eq!(e.bandes(Cote::Premier), attendues);
    assert_eq!(etiquettes::essais::lectures(&e.dossier), avant);
    e.aller(CoteUi::Premier, "c");
    e.aller(CoteUi::Premier, "a");
    assert_eq!(e.bandes(Cote::Premier), attendues);
    assert!(etiquettes::essais::lectures(&e.dossier) > avant);
}

#[test]
fn toutes_les_fenetres_suivent() {
    let e = Essai::nouveau();
    e.banc.ouvrir(Some("a"));
    e.banc.naitre();
    let autre = e.banc.montrees()[1];
    tourner(&e.boucle, autre);
    e.choisir(&["y"]);
    e.etiqueter(Couleur::Violet.numero());
    tourner(&e.boucle, autre);
    assert_eq!(
        bandes_de(autre, Cote::Premier),
        [bande("y", Couleur::Violet)]
    );
    e.annuler();
    tourner(&e.boucle, autre);
    assert_eq!(bandes_de(autre, Cote::Premier), []);
}

/// Dans les deux panneaux, l'inactif compris ; échangés, chacun garde ses couleurs.
#[test]
fn les_deux_panneaux_ont_leurs_couleurs() {
    let e = Essai::nouveau();
    e.choisir(&["x"]);
    e.etiqueter(Couleur::Orange.numero());
    e.geste(|p| p.invoke_basculer_double());
    assert!(e.ui.global::<Panneaux>().get_double());
    e.aller(CoteUi::Second, "c");
    e.aller(CoteUi::Premier, "a");
    let orange = [bande("x", Couleur::Orange)];
    assert_eq!(e.bandes(Cote::Premier), orange);
    assert_eq!(e.bandes(Cote::Second), []);
    e.geste(|p| p.invoke_echanger());
    assert_eq!(e.bandes(Cote::Premier), []);
    assert_eq!(e.bandes(Cote::Second), orange);
}

/// À plat, un nom est un chemin depuis le dossier.
#[test]
fn une_vue_a_plat_a_ses_couleurs() {
    let e = Essai::nouveau();
    let dessous = e.banc.chemin("a").join("d");
    std::fs::create_dir(&dessous).unwrap();
    std::fs::write(dessous.join("z"), "z").unwrap();
    e.aller(CoteUi::Premier, r"a\d");
    e.choisir_dans(&dessous, "z");
    e.etiqueter(Couleur::Turquoise.numero());
    e.aller(CoteUi::Premier, "a");
    assert_eq!(e.bandes(Cote::Premier), []);
    basculer_la_vue_a_plat(e.numero);
    e.tourner();
    assert_eq!(e.bandes(Cote::Premier), [bande("z", Couleur::Turquoise)]);
}

fn sont(couleurs: &[(&str, Couleur)]) -> HashMap<OsString, Couleur> {
    let couleurs = couleurs.iter();
    couleurs.map(|(nom, c)| (OsString::from(nom), *c)).collect()
}

#[test]
fn ctrl_z_rend_la_couleur_d_avant() {
    let e = Essai::nouveau();
    let [rouge, bleu] = [Couleur::Rouge, Couleur::Bleu];
    e.choisir(&["x"]);
    e.etiqueter(rouge.numero());
    assert_eq!(e.avis(), "Étiquette « rouge » posée sur 1 élément.");
    e.choisir(&["x", "y"]);
    e.etiqueter(bleu.numero());
    assert_eq!(e.couleurs(), sont(&[("x", bleu), ("y", bleu)]));
    e.etiqueter(0);
    assert_eq!(e.avis(), "Étiquette ôtée de 2 éléments.");
    assert_eq!(e.couleurs(), HashMap::new());

    e.annuler();
    assert_eq!(e.couleurs(), sont(&[("x", bleu), ("y", bleu)]));
    assert_eq!(e.avis(), "", "l'avis du geste défait s'en va");
    e.annuler();
    assert_eq!(e.couleurs(), sont(&[("x", rouge)]));
    e.annuler();
    assert_eq!(e.couleurs(), HashMap::new());
}

#[test]
fn l_annuler_de_l_avis_rend_son_geste() {
    let e = Essai::nouveau();
    e.choisir(&["y"]);
    e.etiqueter(Couleur::Vert.numero());
    let panneaux = || e.ui.global::<Panneaux>();
    assert_eq!(panneaux().get_avis_bouton(), "Annuler");
    panneaux().invoke_agir_sur_l_avis();
    e.tourner();
    assert_eq!(e.couleurs(), HashMap::new());
    assert_eq!(panneaux().get_avis_bouton(), "");
}

#[test]
fn un_element_disparu_ne_s_etiquette_pas() {
    let e = Essai::nouveau();
    e.choisir(&["x"]);
    std::fs::remove_file(e.dossier.join("x")).unwrap();
    e.etiqueter(1);
    assert!(e.avis().starts_with("Rien à étiqueter"), "{}", e.avis());
    assert_eq!(e.couleurs(), HashMap::new());
}

/// Un programme vient d'enregistrer par-dessus, et rien ne s'est relu depuis.
#[test]
fn oter_d_un_fichier_remplace_a_l_instant_se_fait_et_se_defait() {
    let e = Essai::nouveau();
    e.choisir(&["x"]);
    e.etiqueter(Couleur::Rouge.numero());
    std::fs::rename(e.dossier.join("y"), e.dossier.join("x")).unwrap();
    e.etiqueter(0);
    assert_eq!(e.avis(), "Étiquette ôtée de 1 élément.");
    assert_eq!(e.couleurs(), HashMap::new());
    e.annuler();
    assert_eq!(e.couleurs(), sont(&[("x", Couleur::Rouge)]));
}

/// Chercher dans le dossier n'éteint pas ce qui y reste montré, ni à la première lettre, ni ensuite.
#[test]
fn une_recherche_garde_les_bandes_et_trouve_les_siennes() {
    let e = Essai::nouveau();
    let dessous = e.banc.chemin("a").join("d");
    std::fs::create_dir(&dessous).unwrap();
    std::fs::write(dessous.join("xz"), "xz").unwrap();
    e.fictif.indexes.replace(vec![Entree {
        nom: e.dossier.join(r"d\xz").into(),
        ..Entree::default()
    }]);
    e.aller(CoteUi::Premier, r"a\d");
    e.choisir_dans(&dessous, "xz");
    e.etiqueter(Couleur::Turquoise.numero());
    e.aller(CoteUi::Premier, "a");
    e.choisir(&["x"]);
    e.etiqueter(Couleur::Rouge.numero());
    e.geste(|p| p.invoke_chercher(CoteUi::Premier, false));
    (e.ui.global::<Panneaux>()).invoke_filtrer(CoteUi::Premier, "x".into());
    let rouge = bande("x", Couleur::Rouge);
    let x_montre = || {
        let lignes = lignes_de(e.numero, Cote::Premier);
        lignes.iter().any(|l| l.nom == "x")
    };
    assert!(x_montre());
    assert_eq!(e.bandes(Cote::Premier), std::slice::from_ref(&rouge));
    while e.bandes(Cote::Premier).len() < 2 {
        assert!(!x_montre() || e.bandes(Cote::Premier).contains(&rouge));
        e.boucle
            .recv_timeout(std::time::Duration::from_secs(60))
            .expect("la bande du sous-dossier")();
    }
    e.tourner();
    let mut bandes = e.bandes(Cote::Premier);
    bandes.sort();
    assert_eq!(bandes, [rouge.clone(), bande("xz", Couleur::Turquoise)]);
    // La recherche se ferme : le dossier a de nouveau les siennes.
    e.geste(|p| p.invoke_fermer_recherche(CoteUi::Premier));
    assert_eq!(e.bandes(Cote::Premier), [rouge]);
}

/// Un tri ne change pas ce que contient le dossier : chaque bande suit sa ligne, et rien ne se cherche.
#[test]
fn un_tri_garde_les_bandes() {
    let e = Essai::nouveau();
    e.choisir(&["x"]);
    e.etiqueter(Couleur::Vert.numero());
    let noms = || -> Vec<String> {
        let lignes = lignes_de(e.numero, Cote::Premier).into_iter();
        lignes.map(|l| l.nom.into()).collect()
    };
    let avant = noms();
    (e.ui.global::<Panneaux>()).invoke_trier(CoteUi::Premier, 0);
    assert!(!crate::liaison::essais::cherche_des_etiquettes(e.numero));
    e.tourner();
    assert_ne!(noms(), avant, "l'ordre a changé");
    assert_eq!(e.bandes(Cote::Premier), [bande("x", Couleur::Vert)]);
}

/// Tant que les couleurs se cherchent, le sous-menu ne dit pas « Aucune ».
#[test]
fn aucune_n_est_pas_cochee_pendant_une_recherche() {
    let e = Essai::nouveau();
    e.choisir(&["x"]);
    e.etiqueter(Couleur::Jaune.numero());
    e.aller(CoteUi::Premier, "c");
    let retour = e.dossier.display().to_string();
    let panneaux = || e.ui.global::<Panneaux>();
    panneaux().invoke_saisir(CoteUi::Premier);
    panneaux().invoke_valider_saisie(CoteUi::Premier, retour.into());
    while !crate::liaison::essais::cherche_des_etiquettes(e.numero) {
        let limite = std::time::Duration::from_secs(60);
        e.boucle.recv_timeout(limite).unwrap()();
    }
    let rang = rang_de(e.numero, &e.dossier.join("x")).unwrap();
    panneaux().invoke_cliquer_ligne(CoteUi::Premier, rang, false, false);
    panneaux().invoke_menu_ligne(CoteUi::Premier, rang, 300.0, 200.0, false);
    let cochee = || e.ui.global::<EtiquettesDuMenu>().get_cochee();
    assert!(crate::liaison::essais::cherche_des_etiquettes(e.numero));
    assert_eq!(cochee(), -1);
    e.tourner();
    assert_eq!(cochee(), Couleur::Jaune.numero());
}

/// Un dossier qui change sans arrêt se cherche sans arrêt : la couleur que montre la bande reste cochée.
#[test]
fn une_couleur_montree_reste_cochee_pendant_une_recherche() {
    let e = Essai::nouveau();
    e.choisir(&["x"]);
    e.etiqueter(Couleur::Jaune.numero());
    std::fs::write(e.dossier.join("z"), "z").unwrap();
    crate::liaison::essais::relire(e.numero, Cote::Premier);
    while !crate::liaison::essais::cherche_des_etiquettes(e.numero) {
        slint::platform::update_timers_and_animations();
        if let Ok(travail) = e.boucle.recv_timeout(std::time::Duration::from_millis(20)) {
            travail();
        }
    }
    let rang = rang_de(e.numero, &e.dossier.join("x")).unwrap();
    let panneaux = e.ui.global::<Panneaux>();
    panneaux.invoke_menu_ligne(CoteUi::Premier, rang, 300.0, 200.0, false);
    assert!(crate::liaison::essais::cherche_des_etiquettes(e.numero));
    let cochee = e.ui.global::<EtiquettesDuMenu>().get_cochee();
    assert_eq!(cochee, Couleur::Jaune.numero());
    e.tourner();
}

/// Une liste encore vide ne fait pas attendre la recherche de ce qui y arrive.
#[test]
fn une_recherche_sans_element_ne_compte_pas() {
    let e = Essai::nouveau();
    e.choisir(&["x"]);
    e.etiqueter(Couleur::Jaune.numero());
    e.aller(CoteUi::Premier, "c");
    basculer_la_vue_a_plat(e.numero);
    e.tourner();
    assert!(!a_cherche_des_etiquettes(e.numero));
    e.aller(CoteUi::Premier, "a");
    basculer_la_vue_a_plat(e.numero);
    e.tourner();
    assert!(a_cherche_des_etiquettes(e.numero));
}
