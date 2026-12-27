//! La page Jeux d'un onglet : les jeux du dernier relevé, ceux que l'utilisateur a ajoutés, et quand le relevé se
//! refait.

use std::cell::Cell;

use recif_core::magasins::Presence;
use recif_core::pages::Reglage;

use super::*;
use crate::exterieur::Relu;
use crate::incidents::boucle_d_essai::{self, Travail};
use crate::jeux;

struct Jeux {
    b: Banc,
    boucle: Receiver<Travail>,
    heure: Rc<Cell<Duration>>,
}

impl Drop for Jeux {
    fn drop(&mut self) {
        jeux::lacher();
    }
}

/// Un onglet dont la page Jeux vient de s'ouvrir, sur un PC où ces jeux sont installés ; leur relevé est en route.
fn jeux(ids: &[&str]) -> Jeux {
    let heure = horloge_posee();
    let boucle = boucle_d_essai::tenir();
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["1", "2", "3", "4", "ailleurs"], &[]);
    let fictif = Rc::new(Fictif::default());
    exterieur::poser(Exterieur::Fictif(fictif.clone()));
    let (p, rx) = panneau();
    let b = Banc { tmp, p, rx, fictif };
    let mut j = Jeux { b, boucle, heure };
    j.installer(ids);
    j.b.p.aller_a(Lieu::page(IdPage::jeux()));
    j
}

impl Jeux {
    fn installer(&self, ids: &[&str]) {
        let installes: Vec<_> = ids.iter().map(|id| (*id, *id)).collect();
        self.installer_dans(&installes, Presence::Presente);
    }

    /// Ces jeux, chacun dans son dossier.
    fn installer_dans(&self, installes: &[(&str, &str)], presence: Presence) {
        let installes: Vec<_> = (installes.iter())
            .map(|(id, dossier)| (*id, self.b.t(dossier)))
            .collect();
        self.b.fictif.jeux.installer(&installes, presence);
    }

    /// La recherche répond, les fenêtres suivent, puis les disques répondent.
    fn repondre(&mut self) {
        self.suivre();
        self.b.recevoir();
    }

    /// La recherche répond, et les fenêtres suivent.
    fn suivre(&mut self) {
        self.boucle.try_iter().for_each(|travail| travail());
        self.b.p.pages_changees();
    }

    fn masquer(&mut self, dossier: &str) {
        let masques = [self.b.t(dossier)];
        self.b.changer(|p| {
            jeux::avec(|releve| p.ecarter_des_jeux(releve, &masques)).unwrap();
        });
    }

    fn demandes(&self) -> usize {
        self.b.fictif.jeux.demandes.get()
    }

    fn passer(&self, secondes: u64) {
        self.heure
            .set(self.heure.get() + Duration::from_secs(secondes));
    }

    fn noms(&self) -> Vec<String> {
        self.b.fiches().into_iter().map(|(nom, _)| nom).collect()
    }

    fn message(&self) -> String {
        crate::liste::message(&self.b.p)
    }
}

#[test]
fn la_page_jeux_montre_les_jeux_trouves_et_les_ajoutes() {
    let mut j = jeux(&["2", "1"]);
    assert_eq!(j.demandes(), 1, "la page s'ouvre");
    assert!(j.noms().is_empty());
    assert_eq!(j.message(), "Recherche des jeux…");
    j.repondre();
    assert_eq!(j.noms(), ["Phare 1", "Phare 2"]);
    assert_eq!(j.b.etats(), [Presente; 2]);
    assert_eq!(j.message(), "");

    // Un jeu ajouté à la main ; un autre, déjà trouvé, garde sa seule fiche.
    let ajoutes = [
        Element::nouveau(j.b.t("ailleurs"), true),
        Element::nouveau(j.b.t("2"), true),
    ];
    j.b.changer(|p| {
        jeux::avec(|releve| p.ajouter_des_jeux(releve, ajoutes)).unwrap();
    });
    assert_eq!(j.noms(), ["ailleurs", "Phare 1", "Phare 2"]);
    // Un jeu n'est jamais un projet, et rien n'y lit un dossier.
    assert!(j.b.fictif.projets_regardes.borrow().is_empty());
    assert!(j.b.fictif.dossiers_lus.borrow().is_empty());
}

#[test]
fn le_releve_se_refait_quand_il_faut() {
    let mut j = jeux(&["1"]);
    j.repondre();
    j.b.p.relancer_au_retour();
    j.passer(60);
    j.b.p.relancer_au_retour();
    assert_eq!(j.demandes(), 1, "il n'a pas plus d'une minute");
    j.b.p.actualiser();
    assert_eq!(j.demandes(), 2, "F5, même tout neuf");
    j.repondre();
    j.passer(61);
    j.b.p.relancer_au_retour();
    assert_eq!(j.demandes(), 3, "la fenêtre revient");
    j.repondre();

    // Cachée ou endormie, la page ne demande rien ; elle le fait en se montrant.
    j.b.p.se_montrer(false);
    j.passer(61);
    j.b.p.relancer_au_retour();
    j.b.p.actualiser();
    assert_eq!(j.demandes(), 3);
    j.b.p.se_montrer(true);
    assert_eq!(j.demandes(), 4);
    j.repondre();
    j.b.p.endormir();
    j.passer(61);
    j.b.p.relancer_au_retour();
    assert_eq!(j.demandes(), 4);
    j.b.p.reveiller();
    assert_eq!(j.demandes(), 5);
}

#[test]
fn une_autre_page_ne_cherche_pas_les_jeux() {
    let b = banc();
    assert_eq!(b.fictif.jeux.demandes.get(), 0);
}

#[test]
fn un_jeu_desinstalle_part_sans_toucher_au_choix_ni_au_defilement() {
    let mut j = jeux(&["1", "2", "3"]);
    j.repondre();
    j.b.choisir(2);
    j.b.p.partage().borrow_mut().defilement.haut = 40.0;
    j.installer(&["1", "3", "4"]);
    j.b.p.actualiser();
    assert_eq!(j.noms().len(), 3, "le dernier relevé reste montré");
    j.repondre();
    assert_eq!(j.noms(), ["Phare 1", "Phare 3", "Phare 4"]);
    assert_eq!(j.b.choisi(), Some(j.b.t("3")));
    assert!(j.b.p.contenu().defilement.haut > 0.0);
}

#[test]
fn un_jeu_qui_change_de_dossier_reste_choisi() {
    let mut j = jeux(&["1", "2"]);
    j.repondre();
    j.b.choisir(1);
    j.installer_dans(&[("1", "1"), ("2", "ailleurs")], Presence::Presente);
    j.b.p.actualiser();
    j.repondre();
    assert_eq!(j.noms(), ["Phare 1", "Phare 2"]);
    assert_eq!(j.b.choisi(), Some(j.b.t("ailleurs")));
}

/// L'essai décisif du brief : ce qui est sous la souris ne change pas entre deux appuis.
#[test]
fn un_releve_qui_arrive_pendant_un_clic_ne_change_pas_la_cible() {
    let mut j = jeux(&["2", "3"]);
    j.repondre();
    j.installer(&["1", "2", "3"]);
    j.b.p.actualiser();
    j.b.p.retenir_le_choix();
    j.repondre();
    let avant = ["Phare 2", "Phare 3"];
    assert_eq!(j.noms(), avant, "bouton tenu");
    // La minuterie sonne, bouton toujours tenu.
    j.passer(2);
    j.b.p.recevoir(Lecture::PrendreLeReleve);
    assert_eq!(j.noms(), avant);

    j.b.p.oublier_le_choix_retenu();
    j.b.p.retenir_le_choix();
    j.b.p.oublier_le_choix_retenu();
    j.suivre();
    assert_eq!(
        j.noms(),
        avant,
        "le second appui d'un double-clic peut venir"
    );
    // Ce que l'utilisateur fait se montre, lui, aussitôt.
    j.masquer("3");
    assert_eq!(j.noms(), ["Phare 2"]);

    j.passer(1);
    assert!(j.b.p.recevoir(Lecture::PrendreLeReleve));
    assert_eq!(j.noms(), ["Phare 1", "Phare 2"]);
}

#[test]
fn un_disque_muet_garde_ses_jeux_eteints() {
    let mut j = jeux(&["1", "2"]);
    j.repondre();
    j.b.fictif.retenir_les_relectures.set(true);
    let ici = [("1", "1"), ("2", "2")];
    j.installer_dans(&ici, Presence::PasSue);
    j.b.p.endormir();
    j.b.p.reveiller();
    j.b.p.actualiser();
    j.suivre();
    assert_eq!(j.noms(), ["Phare 1", "Phare 2"]);
    assert_eq!(
        j.b.etats(),
        [EnAttente; 2],
        "avant même que le disque se taise"
    );
    // Son disque finit par répondre.
    j.b.fictif.finir_les_relectures(true);
    j.b.recevoir();
    assert_eq!(j.b.etats(), [Presente; 2]);
}

/// Une image choisie sur un partage éteint, où aucun jeu n'est : la lire tiendrait un ouvrier de la liste.
#[test]
fn une_image_sur_un_disque_sans_fiche_attend_qu_il_reponde() {
    const IMAGE: &str = r"\\muet\partage\phare.png";
    let mut j = jeux(&["1", "2"]);
    j.repondre();
    j.b.verifies();
    let jeu = j.b.t("1");
    j.b.changer(|p| {
        let image = Reglage::Image(Some(IMAGE.into()));
        jeux::avec(|releve| p.regler_un_jeu(releve, &jeu, image)).unwrap();
    });
    let repond = |j: &Jeux| (j.b.p.contenu()).son_disque_repond(Path::new(IMAGE));
    assert!(!repond(&j), "avant sa réponse");
    assert_eq!(j.b.verifies(), [[PathBuf::from(IMAGE)]]);
    j.b.recevoir();
    assert!(!repond(&j), "il s'est tu");
    assert_eq!(j.b.etats(), [Presente; 2], "les jeux n'y sont pas");
    j.passer(AVANT_DE_REDEMANDER.as_secs() + 1);
    assert_eq!(j.b.sonne(), [PathBuf::from(IMAGE)]);
    // Il répond enfin, quoi qu'il dise de l'image : la liste a de quoi la demander.
    let mut change = false;
    while let Ok(lecture) = j.b.rx.try_recv() {
        let Lecture::Fiches { numero, mut relus } = lecture else {
            continue;
        };
        relus.iter_mut().for_each(|(_, relu)| *relu = Relu::Absent);
        change |= j.b.p.recevoir(Lecture::Fiches { numero, relus });
    }
    assert!(change);
    assert!(repond(&j));
}

#[test]
fn les_jeux_masques_se_montrent_a_la_demande() {
    let mut j = jeux(&["1", "2"]);
    j.repondre();
    j.masquer("1");
    assert_eq!(j.noms(), ["Phare 2"]);
    assert_eq!(j.b.p.jeux_masques(), 1);
    assert!(j.b.p.montrer_les_masques(true));
    assert_eq!(j.noms(), ["Phare 1", "Phare 2"]);
    // L'onglet s'en souvient jusqu'à ce qu'il aille ailleurs.
    j.b.p.actualiser();
    assert_eq!(j.noms().len(), 2);
    j.b.p.aller_a(Lieu::page(IdPage::projets()));
    j.b.p.aller_a(Lieu::page(IdPage::jeux()));
    assert_eq!(j.noms(), ["Phare 2"]);
}

#[test]
fn une_page_jeux_vide_dit_pourquoi() {
    let mut j = jeux(&[]);
    j.repondre();
    assert_eq!(
        j.message(),
        "Aucun jeu trouvé sur ce PC. « Ajouter un jeu », au-dessus, en ajoute un par son dossier."
    );
    j.installer(&["1"]);
    j.b.p.actualiser();
    assert_eq!(j.message(), "Recherche des jeux…");
    j.repondre();
    j.masquer("1");
    assert_eq!(j.message(), "Tous les jeux de cette page sont masqués.");
}
