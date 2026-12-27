//! Les serveurs et le téléphone que la barre latérale ne montre plus (R2814), et la rubrique où cela se règle.

use std::fs;

use recif_core::reglages::Changement;
use recif_ui::{LigneDeReglage, ReglagesUi, SorteDeLigne};
use slint::Model;

use super::*;
use crate::reglages;

impl Essai {
    fn de_la_barre(&self) -> Vec<String> {
        let hotes = self.ui.global::<SectionAilleurs>().get_hotes();
        hotes.iter().map(|hote| hote.nom.into()).collect()
    }

    fn ouvert(&self) -> i32 {
        self.ui.global::<SectionAilleurs>().get_ouvert()
    }

    fn cacher(&self, hote: &str, cache: bool) {
        reglages::changer(Changement::Hote(hote.into(), cache));
        self.tourner();
    }

    /// La page de réglages, sur « Barre latérale ».
    fn la_rubrique(&self) {
        let page = self.ui.global::<ReglagesUi>();
        page.invoke_ouvrir();
        self.tourner();
        let rang = (page.get_rubriques().iter()).position(|r| r.libelle == "Barre latérale");
        page.invoke_aller(rang.unwrap() as i32);
        self.tourner();
    }

    fn lignes_de_la_rubrique(&self) -> Vec<LigneDeReglage> {
        self.ui.global::<ReglagesUi>().get_lignes().iter().collect()
    }

    #[track_caller]
    fn rang_du_reglage(&self, cle: &str) -> usize {
        let lignes = self.lignes_de_la_rubrique();
        let rang = lignes.iter().position(|l| l.cle == cle);
        rang.unwrap_or_else(|| panic!("pas de ligne « {cle} »"))
    }

    #[track_caller]
    fn reglage(&self, cle: &str) -> LigneDeReglage {
        self.lignes_de_la_rubrique()
            .swap_remove(self.rang_du_reglage(cle))
    }

    fn basculer(&self, cle: &str) {
        let rang = self.rang_du_reglage(cle) as i32;
        self.ui.global::<ReglagesUi>().invoke_choisir(rang);
        self.tourner();
    }
}

/// Il quitte la barre avec ses conteneurs ; ses onglets restent, et son adresse tapée marche toujours.
#[test]
fn cacher_un_serveur_ne_ferme_rien() {
    let e = Essai::nouveau();
    e.dans_app();
    assert_eq!(e.ouvert(), 1);
    e.cacher("alpha", true);
    assert_eq!(e.de_la_barre(), ["Téléphone", "beta", "Docker"]);
    assert_eq!(e.ouvert(), -1);
    assert_eq!(e.noms(Cote::Premier), NOMS, "son onglet est là, lu");
    // Les autres gardent leur place : le rang mène au bon.
    let section = e.ui.global::<SectionAilleurs>();
    section.invoke_ouvrir(1, false);
    e.tourner();
    assert_eq!(
        (e.noms(Cote::Premier), e.ouvert()),
        (vec!["b.txt".to_owned()], 1)
    );
    e.geste(|p| p.invoke_saisir(UN));
    e.geste(|p| p.invoke_valider_saisie(UN, "alpha:/srv/app".into()));
    assert_eq!(e.noms(Cote::Premier), NOMS);
    e.cacher("alpha", false);
    let tous = ["Téléphone", "alpha", "Docker", "beta", "Docker"];
    assert_eq!(
        (e.de_la_barre(), e.ouvert()),
        (tous.map(String::from).to_vec(), 1)
    );
    // Le téléphone de même, et plus rien : la section ne se montre plus.
    e.cacher("le téléphone", true);
    assert_eq!(e.de_la_barre(), tous[1..]);
    assert_eq!(e.ouvert(), 0);
    e.cacher("alpha", true);
    e.cacher("beta", true);
    assert!(e.de_la_barre().is_empty());
}

/// Caché, puis ôté du fichier des serveurs : il se voit encore ici, et s'y oublie.
#[test]
fn un_serveur_cache_puis_parti_s_oublie_depuis_la_rubrique() {
    let e = Essai::nouveau();
    e.cacher("parti", true);
    e.la_rubrique();
    let ligne = e.reglage("hote.parti");
    assert_eq!((ligne.libelle.as_str(), ligne.allume), ("parti", false));
    assert_eq!(ligne.detail, "Il n'est plus dans ton fichier des serveurs.");
    e.basculer("hote.parti");
    assert!(reglages::avec(|r| r.hotes_caches.is_empty()));
    let reste = e.lignes_de_la_rubrique();
    assert!(reste.iter().all(|l| l.cle != "hote.parti"));
}

/// Caché sous un de ses autres noms, à la main : le remontrer les oublie tous.
#[test]
fn un_serveur_se_cache_et_se_remontre_depuis_la_rubrique() {
    let e = Essai::nouveau();
    let alpha = e.fictif.lieux.nomme("alpha").unwrap();
    e.fictif.lieux.aussi_nomme(&alpha, &["atelier"]);
    e.la_rubrique();
    assert_eq!(e.reglage("hote.alpha").detail, "Aussi : atelier");
    e.cacher("atelier", true);
    let ligne = e.reglage("hote.alpha");
    assert_eq!(
        (ligne.etat.as_str(), ligne.allume, ligne.change),
        ("Caché", false, true)
    );
    assert_eq!(e.de_la_barre(), ["Téléphone", "beta", "Docker"]);
    e.basculer("hote.alpha");
    let ligne = e.reglage("hote.alpha");
    assert_eq!(
        (ligne.etat.as_str(), ligne.allume, ligne.change),
        ("Montré", true, false)
    );
    assert!(reglages::avec(|r| r.hotes_caches.is_empty()));
    e.basculer("hote.beta");
    e.basculer("hote.le téléphone");
    assert_eq!(e.de_la_barre(), ["alpha", "Docker"]);
    assert_eq!(e.fictif.lieux.gestes(), [], "personne n'est joint");
}

/// Récif l'ouvre et le lit, sans jamais l'écrire.
#[test]
fn rien_ne_s_ecrit_dans_ssh_config() {
    let e = Essai::nouveau();
    // Absent : une phrase, aucun bouton.
    let fichier = e.banc.chemin("config");
    e.fictif.fichier_des_serveurs.replace(Some(fichier.clone()));
    e.la_rubrique();
    assert_eq!(e.reglage("titre.hotes").gestes.row_count(), 0);
    assert_eq!(e.reglage("propos.serveurs").sorte, SorteDeLigne::Propos);
    e.ui.global::<Boites>().invoke_renoncer();
    e.tourner();

    let contenu = "# à moi\r\nHost alpha\r\n  HostName exemple.invalid\r\n";
    fs::write(&fichier, contenu).unwrap();
    let ecrit = fs::metadata(&fichier).unwrap().modified().unwrap();
    e.la_rubrique();
    assert!(!(e.lignes_de_la_rubrique().iter()).any(|l| l.cle == "propos.serveurs"));
    e.basculer("hote.alpha");
    e.basculer("hote.alpha");
    let titre = e.rang_du_reglage("titre.hotes") as i32;
    let geste = e.reglage("titre.hotes").gestes.row_data(0).unwrap();
    assert_eq!(geste.libelle, "Ouvrir le fichier des serveurs");
    e.ui.global::<ReglagesUi>().invoke_faire(titre, 0);
    e.tourner();
    assert_eq!(
        e.fictif.lances.take(),
        [Programme::OuvrirTexte(fichier.clone())]
    );
    assert_eq!(fs::read_to_string(&fichier).unwrap(), contenu);
    assert_eq!(fs::metadata(&fichier).unwrap().modified().unwrap(), ecrit);
    assert_eq!(e.fictif.lieux.gestes(), []);
}
