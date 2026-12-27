//! « Comparer » entre un dossier de ce PC et un lieu distant : ce que disent les deux listes, sans rien lire de plus.

use std::fs::File;
use std::time::{Duration, UNIX_EPOCH};

use recif_core::distant::Hote;
use recif_core::entree::attr;
use recif_distant::faux::Geste;

use super::rapporter::Copie;
use super::*;
use crate::liaison::essais::relire;
use recif_ui::ComparaisonProfonde;

/// Il y a longtemps, en secondes : rien ici ne dépend de l'heure.
const DATE: u64 = 1_700_000_000;

impl Copie {
    /// Un fichier d'`/srv/app`, à cette date.
    fn la_bas(&self, nom: &str, contenu: &str, modifie: Option<u64>) {
        let (hote, chemin) = (app().hote, format!("/srv/app/{nom}"));
        let lieux = &self.e.fictif.lieux;
        lieux.fichier(&hote, &chemin, contenu);
        lieux.regler(&hote, &chemin, |etat| {
            etat.modifie = modifie.map(|s| s as i64);
        });
    }

    /// Un fichier de `b`, à cette date, en millisecondes.
    fn ici(&self, nom: &str, contenu: &str, modifie: u64) {
        let chemin = self.e.banc.chemin("b").join(nom);
        std::fs::write(&chemin, contenu).unwrap();
        let fichier = File::options().write(true).open(chemin).unwrap();
        let date = UNIX_EPOCH + Duration::from_millis(modifie);
        fichier.set_modified(date).unwrap();
    }

    fn relire_les_deux(&self) {
        relire(self.e.numero, Cote::Premier);
        relire(self.e.numero, Cote::Second);
        self.tourner();
    }

    fn refus_de_comparer(&self) -> String {
        self.e
            .ui
            .global::<Panneaux>()
            .get_refus_de_comparer()
            .into()
    }

    /// Le nom de chaque élément marqué de ce côté, et sa marque (`Difference::numero`).
    fn marques(&self, cote: Cote) -> Vec<(String, i32)> {
        let lignes = lignes_de(self.e.numero, cote).into_iter();
        let marquees = lignes.filter(|l| l.difference != 0);
        marquees
            .map(|l| (l.nom.to_string(), l.difference))
            .collect()
    }
}

fn dites(marques: &[(&str, i32)]) -> Vec<(String, i32)> {
    let marques = marques.iter();
    marques.map(|(nom, n)| ((*nom).to_owned(), *n)).collect()
}

/// Les noms à la casse près, les tailles, les dates à deux secondes près.
#[test]
fn une_seconde_d_ecart_n_est_pas_une_difference() {
    let c = Copie::nouvelle();
    let ms = DATE * 1000;
    c.la_bas("pareil.txt", "abc", Some(DATE));
    c.ici("PAREIL.txt", "abc", ms + 999);
    c.la_bas("presque.txt", "abc", Some(DATE + 1));
    c.ici("presque.txt", "abc", ms);
    c.la_bas("date.txt", "abc", Some(DATE + 60));
    c.ici("date.txt", "abc", ms);
    c.la_bas("taille.txt", "abcd", Some(DATE));
    c.ici("taille.txt", "abc", ms);
    c.la_bas("sans date.txt", "abc", None);
    c.ici("sans date.txt", "abc", ms);
    c.ici("seul.txt", "abc", ms);
    // Caché là-bas, il est quand même en face.
    c.la_bas(".env", "abc", Some(DATE));
    c.ici(".env", "abc", ms);
    c.relire_les_deux();
    assert_eq!(c.refus_de_comparer(), "");
    let lus = c.e.fictif.lieux.gestes().len();
    c.e.geste(|p| p.invoke_comparer());
    assert!(c.e.ui.global::<Panneaux>().get_comparaison());
    let mut la_bas = c.marques(Cote::Premier);
    la_bas.sort();
    assert_eq!(
        la_bas,
        dites(&[
            ("Cargo.toml", 1),
            ("date.txt", 3),
            ("sans date.txt", 7),
            ("src", 1),
            ("taille.txt", 2),
        ])
    );
    let mut ici = c.marques(Cote::Second);
    ici.sort();
    assert_eq!(
        ici,
        dites(&[
            ("date.txt", 3),
            ("sans date.txt", 7),
            ("seul.txt", 1),
            ("taille.txt", 2),
        ])
    );
    let gestes = c.e.fictif.lieux.gestes();
    assert_eq!(gestes.len(), lus, "les listes déjà lues suffisent");

    // Relu, le lieu distant refait la comparaison.
    c.la_bas("seul.txt", "abc", Some(DATE));
    relire(c.e.numero, Cote::Premier);
    c.e.banc.vivre(Duration::from_millis(1100));
    c.tourner();
    let ici = c.marques(Cote::Second);
    assert!(!ici.iter().any(|(nom, _)| nom == "seul.txt"), "{ici:?}");
}

/// Ce que dit le bandeau sous les panneaux, et s'il se montre.
fn bandeau(c: &Copie) -> String {
    let bandeau = c.e.ui.global::<ComparaisonProfonde>();
    let dit = bandeau.get_bilan().to_string();
    assert_eq!(bandeau.get_place().hauteur > 0.0, !dit.is_empty(), "{dit}");
    dit
}

/// Caché ici, il est quand même en face ; ce qui diffère sans se montrer se compte dans le bandeau.
#[test]
fn les_elements_caches_comptent_des_deux_cotes() {
    let c = Copie::nouvelle();
    let ms = DATE * 1000;
    let cacher = |nom: &str, attributs| {
        recif_sys::attributs::poser(&c.e.banc.chemin("b").join(nom), attributs).unwrap();
    };
    c.la_bas("reglages.ini", "abc", Some(DATE));
    c.ici("reglages.ini", "abc", ms);
    cacher("reglages.ini", attr::CACHE);
    c.la_bas("desktop.ini", "abc", Some(DATE));
    c.ici("desktop.ini", "abc", ms);
    cacher("desktop.ini", attr::CACHE | attr::SYSTEME);
    c.la_bas("taille.txt", "abcd", Some(DATE));
    c.ici("taille.txt", "abc", ms);
    cacher("taille.txt", attr::CACHE);
    // Un élément protégé de Windows, seul ici, n'est l'affaire de personne.
    c.ici("ntuser.ini", "abc", ms);
    cacher("ntuser.ini", attr::CACHE | attr::SYSTEME);
    c.relire_les_deux();
    c.e.geste(|p| p.invoke_comparer());
    let mut la_bas = c.marques(Cote::Premier);
    la_bas.sort();
    assert_eq!(
        la_bas,
        dites(&[("Cargo.toml", 1), ("src", 1), ("taille.txt", 2)])
    );
    assert_eq!(bandeau(&c), "Éléments cachés : 1 différence");
    // Caché ici et absent là-bas, ou l'inverse : cela se dit aussi.
    c.ici("secret.txt", "abc", ms);
    cacher("secret.txt", attr::CACHE);
    c.la_bas(".env", "abc", Some(DATE));
    c.la_bas(".sans-date", "abc", None);
    c.ici(".sans-date", "abc", ms);
    c.relire_les_deux();
    c.e.banc.vivre(Duration::from_millis(1100));
    c.tourner();
    assert_eq!(
        bandeau(&c),
        "Éléments cachés : 3 différences, 1 pas comparé"
    );
    c.e.geste(|p| p.invoke_comparer());
    assert_eq!(bandeau(&c), "");
}

/// L'autre panneau va chez cet hôte.
fn en_face(c: &Copie, hote: &Hote, chemin: &str) {
    c.e.geste(|p| p.invoke_prendre(CoteUi::Second));
    aller(c.e.numero, Lieu::ailleurs(lieu(hote.clone(), chemin)));
    c.tourner();
}

/// Deux accès au même dossier : le bouton est éteint, et dit pourquoi.
#[test]
fn le_meme_dossier_par_deux_acces_ne_se_compare_pas() {
    const MEME: &str = "C'est le même dossier des deux côtés";
    let c = Copie::nouvelle();
    let lieux = &c.e.fictif.lieux;
    let bis = lieux.serveur("alpha-bis");
    lieux.fichier(&bis, "/srv/app/a", "abc");
    lieux.lien(&bis, "/tmp/lien", "/srv/app");
    lieux.dossier(&bis, "/srv/autre");
    let jumeau = lieux.serveur("jumeau");
    lieux.dossier(&jumeau, "/srv/app");
    lieux.aussi_nomme(&app().hote, &["alpha-bis"]);
    lieux.identifier(&app().hote, "essai", "cle-1");
    lieux.identifier(&jumeau, "essai", "cle-1");
    c.presser(Key::F5);
    for (hote, chemin) in [
        (&app().hote, "/srv/app"),
        (&bis, "/srv/app"),
        (&jumeau, "/srv/app"),
    ] {
        en_face(&c, hote, chemin);
        assert_eq!(c.refus_de_comparer(), MEME);
        c.e.geste(|p| p.invoke_comparer());
        assert!(!c.e.ui.global::<Panneaux>().get_comparaison());
    }
    // Un lien y mène : l'hôte seul le sait.
    en_face(&c, &bis, "/tmp/lien");
    assert_eq!(c.refus_de_comparer(), "");
    c.e.geste(|p| p.invoke_comparer());
    assert!(!c.e.ui.global::<Panneaux>().get_comparaison());
    assert_eq!(c.passager(), format!("{MEME}."));
    assert!(c.marques(Cote::Second).is_empty());
    // Un autre dossier du même hôte se compare, sans réserve.
    en_face(&c, &bis, "/srv/autre");
    c.e.geste(|p| p.invoke_comparer());
    assert!(c.e.ui.global::<Panneaux>().get_comparaison());
    assert_eq!(bandeau(&c), "");
}

/// Un téléphone par le câble et en Wi-Fi ; et deux fois le même dossier de ce PC.
#[test]
fn le_meme_dossier_d_un_telephone_ou_de_ce_pc_non_plus() {
    let c = Copie::nouvelle();
    let lieux = &c.e.fictif.lieux;
    let cable = lieux.telephone("ESSAI-01", "Essai");
    let wifi = lieux.telephone("adb-ESSAI-01-a1B2c3._adb-tls-connect._tcp", "Essai");
    let adresse = lieux.telephone("192.0.2.7:5555", "Essai");
    for hote in [&cable, &wifi, &adresse] {
        lieux.fichier(hote, "/sdcard/DCIM/a.jpg", "abc");
    }
    c.e.geste(|p| p.invoke_prendre(UN));
    aller(c.e.numero, Lieu::ailleurs(lieu(cable, "/sdcard/DCIM")));
    en_face(&c, &wifi, "/sdcard/dcim");
    assert!(c.refus_de_comparer().starts_with("C'est le même dossier"));
    // Joint par une adresse tapée, il ne dit pas qui il est.
    en_face(&c, &adresse, "/sdcard/DCIM");
    assert_eq!(c.refus_de_comparer(), "");
    c.e.geste(|p| p.invoke_comparer());
    assert!(bandeau(&c).starts_with("Rien ne dit que ce sont deux dossiers différents"));

    let ici = c.e.banc.chemin("b");
    for cote in [UN, CoteUi::Second] {
        c.e.geste(|p| p.invoke_prendre(cote));
        aller(c.e.numero, Lieu::sur(ici.clone()));
        c.tourner();
    }
    assert!(c.refus_de_comparer().starts_with("C'est le même dossier"));
}

/// Deux serveurs au même chemin : leurs clés disent s'ils sont deux ; sans elles, rien ne le dit.
#[test]
fn deux_serveurs_au_meme_chemin_se_comparent_avec_ce_qui_s_en_sait() {
    const DOUTE: &str = "Rien ne dit que ce sont deux dossiers différents : vérifie leurs chemins";
    let c = Copie::nouvelle();
    let lieux = &c.e.fictif.lieux;
    lieux.identifier(&app().hote, "essai", "cle-1");
    for (nom, compte, cle, attendu) in [
        ("inconnu", None, None, DOUTE),
        ("autre-compte", Some("deux"), Some("cle-1"), DOUTE),
        ("autre", Some("essai"), Some("cle-2"), ""),
    ] {
        let hote = lieux.serveur(nom);
        lieux.fichier(&hote, "/srv/app/a", "abc");
        if let (Some(compte), Some(cle)) = (compte, cle) {
            lieux.identifier(&hote, compte, cle);
        }
        c.presser(Key::F5);
        en_face(&c, &hote, "/srv/app");
        assert_eq!(c.refus_de_comparer(), "", "{nom}");
        c.e.geste(|p| p.invoke_comparer());
        assert_eq!(bandeau(&c), attendu, "{nom}");
        c.e.geste(|p| p.invoke_comparer());
        // Un autre compte peut être enfermé dans son dossier : deux chemins ne font pas deux dossiers.
        lieux.fichier(&hote, "/app/a", "abc");
        en_face(&c, &hote, "/app");
        c.e.geste(|p| p.invoke_comparer());
        assert_eq!(bandeau(&c), attendu, "{nom}, autre chemin");
        c.e.geste(|p| p.invoke_comparer());
    }
}

/// Une liste coupée ne se compare pas : ce qui y manque passerait pour seul en face. Rallumée, la comparaison attend.
#[test]
fn une_liste_incomplete_ne_se_compare_pas() {
    let c = Copie::nouvelle();
    let hote = app().hote;
    c.e.geste(|p| p.invoke_comparer());
    assert!(!c.marques(Cote::Premier).is_empty());
    (c.e.fictif.lieux).couper_la_liste_apres(&hote, 1, recif_core::distant::Panne::Coupee);
    aller(
        c.e.numero,
        Lieu::ailleurs(app().avec(CheminDistant::new("/srv").unwrap())),
    );
    c.tourner();
    assert!(
        !c.e.ui.global::<Panneaux>().get_comparaison(),
        "un autre dossier"
    );
    assert!(
        c.refus_de_comparer().contains("incomplète"),
        "{}",
        c.refus_de_comparer()
    );
    c.e.geste(|p| p.invoke_comparer());
    assert!(!c.e.ui.global::<Panneaux>().get_comparaison());
    assert!(c.marques(Cote::Second).is_empty());
}

/// En profondeur, non, et la raison se lit des deux côtés.
#[test]
fn en_profondeur_se_refuse_avec_la_raison() {
    let c = Copie::nouvelle();
    let lus = c.e.fictif.lieux.compte(Geste::Lister);
    // Le bouton du pont est éteint, sa bulle dit pourquoi ; « Comparer », lui, reste allumé.
    let refus = c.e.ui.global::<ComparaisonProfonde>().get_refus();
    assert!(refus.contains("à travers le réseau"), "{refus}");
    assert_eq!(c.refus_de_comparer(), "");
    for cote in [UN, CoteUi::Second] {
        c.e.geste(|p| p.invoke_prendre(cote));
        for action in [Action::ComparerEnProfondeur, Action::ToutLire] {
            c.agir(action);
            let dit = c.passager();
            assert!(dit.contains("à travers le réseau"), "{action:?} : {dit}");
        }
    }
    assert_eq!(c.e.fictif.lieux.compte(Geste::Lister), lus);
}
