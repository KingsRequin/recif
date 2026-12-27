//! La sorte et la branche des projets d'une page, lues sur l'ouvrier.

use recif_core::projet::{Sorte, Tete};

use super::*;
use crate::contenu::Ecart;

impl Banc {
    fn ecrire(&self, chemin: &str, contenu: &str) {
        let chemin = self.t(chemin);
        fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        fs::write(chemin, contenu).unwrap();
    }

    /// La sorte et la branche de chaque fiche, `None` pour ce qui n'est pas un projet.
    fn projets(&self) -> Vec<Option<(Option<Sorte>, Option<Tete>)>> {
        let contenu = self.p.contenu();
        let fiche = |e: &Entree| contenu.fiche(&e.nom).unwrap().projet.clone();
        (contenu.entrees().iter())
            .map(|e| fiche(e).map(|projet| (projet.sorte, projet.tete)))
            .collect()
    }

    /// Les dossiers regardés depuis le dernier appel, une liste par demande.
    fn regardes(&self) -> Vec<Vec<PathBuf>> {
        self.fictif.projets_regardes.take()
    }

    fn ecarts(&self) -> Vec<Ecart> {
        self.p.partage().borrow_mut().prendre_ecarts()
    }
}

fn branche(nom: &str) -> Option<Tete> {
    Some(Tete::Branche(nom.into()))
}

#[test]
fn la_fiche_d_un_projet_dit_sa_sorte_et_sa_branche() {
    let mut b = banc();
    b.ecrire(r"z\Cargo.toml", "");
    b.ecrire(r"z\.git\HEAD", "ref: refs/heads/carte\n");
    // Sur la page Projets, un dossier est un projet avant même que son disque réponde ; un fichier, jamais.
    let rien = Some((None, None));
    assert_eq!(b.projets(), [rien.clone(), None, None, rien.clone()]);
    assert!(b.recevoir());
    let z = Some((Some(Sorte::Rust), branche("carte")));
    assert_eq!(b.projets(), [z.clone(), None, None, rien.clone()]);
    // Un seul regard, au seul dossier présent.
    assert_eq!(b.regardes(), [[b.t("z")]]);

    // Au retour sur la page, tout se relit ; seule la fiche qui change se refait.
    // Windows n'écrit la date d'un dossier dans son parent qu'une fois ce dossier ouvert puis refermé.
    b.p.actualiser();
    b.recevoir();
    b.ecarts();
    b.ecrire(r"z\.git\HEAD", "ref: refs/heads/main\n");
    b.p.relancer_au_retour();
    assert_eq!(b.projets()[0], z, "ce qu'on savait reste montré");
    assert!(b.recevoir());
    let z = Some((Some(Sorte::Rust), branche("main")));
    assert_eq!(b.projets()[0], z);
    assert_eq!(b.ecarts(), [Ecart::Change(0)]);
    b.p.actualiser();
    assert!(!b.recevoir(), "rien de neuf");
    assert!(b.ecarts().is_empty());

    // Parti, on n'en sait plus rien.
    fs::remove_dir_all(b.t("z")).unwrap();
    b.p.actualiser();
    b.recevoir();
    assert_eq!(b.projets()[0], rien);
}

#[test]
fn un_regard_depasse_est_jete() {
    let mut b = banc();
    b.ecrire(r"z\Cargo.toml", "");
    b.fictif.retenir_les_regards.set(true);
    b.recevoir();
    // Le dossier change, un second regard part : le premier revient après lui.
    fs::remove_file(b.t(r"z\Cargo.toml")).unwrap();
    b.ecrire(r"z\go.mod", "");
    b.fictif.retenir_les_regards.set(false);
    b.p.actualiser();
    b.recevoir();
    let go = Some((Some(Sorte::Go), None));
    assert_eq!(b.projets()[0], go);
    b.fictif.finir_les_regards();
    assert!(!b.recevoir());
    assert_eq!(b.projets()[0], go);
}

/// Le dossier disparaît, ou devient un fichier, pendant le regard : la réponse n'est plus pour personne.
#[test]
fn un_regard_ne_rend_pas_sa_sorte_a_un_absent() {
    let mut b = banc();
    b.ecrire(r"z\Cargo.toml", "");
    b.fictif.retenir_les_regards.set(true);
    b.recevoir();
    fs::remove_dir_all(b.t("z")).unwrap();
    b.p.actualiser();
    b.recevoir();
    b.fictif.finir_les_regards();
    assert!(!b.recevoir());
    assert_eq!(b.projets()[0], Some((None, None)));

    b.ecrire(r"z\Cargo.toml", "");
    b.p.actualiser();
    b.recevoir();
    fs::remove_dir_all(b.t("z")).unwrap();
    fs::write(b.t("z"), "").unwrap();
    b.p.actualiser();
    b.recevoir();
    b.fictif.finir_les_regards();
    assert!(!b.recevoir());
    assert_eq!(b.projets()[0], None);
}

/// Un disque qui se tait pendant le regard : ce qu'on savait reste.
#[test]
fn une_racine_illisible_garde_ce_qu_on_savait() {
    let mut b = banc();
    b.ecrire(r"z\Cargo.toml", "");
    b.recevoir();
    b.fictif.retenir_les_regards.set(true);
    b.p.actualiser();
    b.recevoir();
    let numero = {
        let page = b.p.page_montree().unwrap();
        page.numero_du_regard(&b.t("z")).expect("un regard attend")
    };
    let vus = vec![(b.t("z").into_os_string(), None)];
    assert!(!b.p.recevoir(Lecture::Projets { numero, vus }));
    assert_eq!(b.projets()[0], Some((Some(Sorte::Rust), None)));
}

/// Hors de Projets, un dossier n'est un projet que si sa racine le dit ; sur Jeux, jamais, et rien ne s'y lit.
#[test]
fn ailleurs_seule_la_racine_dit_un_projet() {
    let mut b = banc();
    b.ecrire(r"autre\index.html", "");
    b.recevoir();
    b.regardes();
    let elements = |b: &Banc| ["z", "autre"].map(|nom| Element::nouveau(b.t(nom), true));
    let page = pages::changer(|p| {
        let page = p.creer("Clients", Picto::Travail, Couleur::Ciel).unwrap();
        p.ajouter(&page, elements(&b));
        p.ajouter(&IdPage::jeux(), elements(&b));
        page
    });
    b.p.aller_a(Lieu::page(page.unwrap()));
    b.recevoir();
    assert_eq!(b.projets(), [None, Some((Some(Sorte::Web), None))]);
    assert_eq!(b.regardes().concat().len(), 2);
    b.p.aller_a(Lieu::page(IdPage::jeux()));
    b.recevoir();
    assert_eq!(b.projets(), [None, None]);
    assert!(b.regardes().is_empty());
}

/// « Partout », ouvert depuis la page pendant un regard : la réponse ne touche pas ses résultats, et la page
/// la montre à son retour.
#[test]
fn un_regard_revenu_en_partout_attend_la_page() {
    let mut b = banc();
    b.ecrire(r"z\Cargo.toml", "");
    b.fictif.retenir_les_regards.set(true);
    b.recevoir();
    b.p.filtrer("z");
    b.p.porter_la_recherche(Portee::Partout);
    b.recevoir();
    b.ecarts();
    b.fictif.finir_les_regards();
    b.recevoir();
    assert!(!b.p.contenu().d_une_page() && b.ecarts().is_empty());
    b.p.fermer_recherche();
    assert_eq!(b.projets()[0], Some((Some(Sorte::Rust), None)));
}
