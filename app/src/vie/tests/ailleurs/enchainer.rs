//! Deux gestes vers le même hôte, l'un derrière l'autre : rien ne s'efface là-bas sur la foi d'une copie qui n'a pas abouti, et
//! aucun n'en annule un autre en silence.

use recif_core::distant::Panne;
use slint::Model;

use super::rapporter::{Copie, contient};
use super::*;
use crate::actions::chantier::{agir_au_chantier, avec_chantier};

const CARGO: &str = "/srv/app/Cargo.toml";
const SUPPRIMER: &str = "Supprimer définitivement";

impl Copie {
    /// Une touche de la liste, sans rien attendre de ce qu'elle lance.
    pub(super) fn frapper(&self, touche: Key) {
        let touche = char::from(touche).to_string();
        (self.e.ui).invoke_touche_liste(touche.into(), false, false, false, false, false);
    }

    /// Répond, sans attendre la fin de ce qui part.
    fn repondre_aussitot(&self, bouton: &str) {
        let (_, boutons) = self.question().expect("une question");
        let rang = boutons.iter().position(|b| b == bouton).expect(bouton);
        self.e.ui.global::<Conflit>().invoke_repondre(rang as i32);
        self.e.tourner();
    }

    /// « Arrêter », sur la ligne de la plus ancienne opération.
    pub(super) fn arreter(&self) {
        let numero = self.e.numero;
        let id = avec_chantier(|c| c.en_cours(numero)).flatten().unwrap().id;
        agir_au_chantier(move |c| {
            c.arreter(id);
            Vec::new()
        });
    }

    /// F7 sur le fichier, retenu avant de commencer.
    fn copier_en_retenant(&self) {
        self.e.fictif.retenir.set(true);
        self.e.choisir(FICHIER);
        self.f7();
        assert_eq!(self.e.fictif.tenues.borrow().len(), 1);
    }

    pub(super) fn lacher(&self) {
        self.e.fictif.retenir.set(false);
        self.e.fictif.finir();
        self.tourner();
    }

    fn rater_la_copie(&self) {
        (self.e.fictif.lieux).rater(&app().hote, Geste::Lire, Panne::DroitRefuse);
    }

    #[track_caller]
    fn rien_n_est_efface(&self) {
        assert!(self.a(CARGO), "{:?}", self.chez());
        let lieux = &self.e.fictif.lieux;
        assert_eq!(lieux.compte(Geste::SupprimerFichier), 0);
        assert!(
            self.dits().contains("Suppression abandonnée"),
            "{}",
            self.dits()
        );
        assert_eq!(self.question(), None);
        assert!(!self.occupe());
    }
}

/// R685 vaut là-bas : la copie s'arrête, ou échoue ; la suppression confirmée derrière elle ne part pas.
#[test]
fn une_copie_arretee_retient_la_suppression() {
    une_copie_qui_n_aboutit_pas(Copie::arreter);
}

#[test]
fn une_copie_ratee_retient_la_suppression() {
    une_copie_qui_n_aboutit_pas(Copie::rater_la_copie);
}

fn une_copie_qui_n_aboutit_pas(empecher: impl FnOnce(&Copie)) {
    let c = Copie::nouvelle();
    c.copier_en_retenant();
    c.frapper(Key::Delete);
    c.e.tourner();
    c.repondre_aussitot(SUPPRIMER);
    empecher(&c);
    c.lacher();
    c.rien_n_est_efface();
    assert_eq!(c.arrives(), contient([]));
}

/// R725 : la boîte est ouverte quand la copie échoue. Confirmée ensuite, elle n'efface rien.
#[test]
fn une_copie_ratee_derriere_la_boite_retient_la_suppression() {
    let c = Copie::nouvelle();
    c.copier_en_retenant();
    c.frapper(Key::Delete);
    c.e.tourner();
    c.rater_la_copie();
    c.lacher();
    assert!(c.question().is_some());
    c.repondre(SUPPRIMER);
    c.rien_n_est_efface();
}

/// Un F8 refusé, puis Suppr : ce qui devait partir ailleurs y est encore.
#[test]
fn un_deplacement_refuse_retient_la_suppression() {
    let c = Copie::nouvelle();
    c.e.geste(|p| p.invoke_prendre(CoteUi::Second));
    aller(c.e.numero, Lieu::ailleurs(lieu(app().hote, "/srv/app/src")));
    c.e.geste(|p| p.invoke_prendre(UN));
    (c.e.fictif.lieux).fichier(&app().hote, "/srv/app/src/Cargo.toml", "un autre");
    c.e.choisir(FICHIER);
    c.e.fictif.retenir.set(true);
    c.frapper(Key::F8);
    c.e.tourner();
    c.frapper(Key::Delete);
    c.e.tourner();
    c.repondre_aussitot(SUPPRIMER);
    c.lacher();
    c.rien_n_est_efface();
}

/// La copie aboutit : la suppression part, comme demandé.
#[test]
fn une_copie_entiere_laisse_partir_la_suppression() {
    let c = Copie::nouvelle();
    c.copier_en_retenant();
    c.frapper(Key::Delete);
    c.e.tourner();
    c.repondre_aussitot(SUPPRIMER);
    c.lacher();
    assert!(!c.a(CARGO));
    assert_eq!(c.arrives(), contient([("Cargo.toml", "abc")]));
}

/// « Remplacer » perd l'ancien fichier de l'hôte : si sa copie vers ce PC a raté juste avant, l'envoi ne part pas.
#[test]
fn une_copie_ratee_retient_le_remplacement() {
    let c = Copie::nouvelle();
    std::fs::create_dir(c.e.banc.chemin(r"b\neuf")).unwrap();
    c.poser("Cargo.toml", "le neuf");
    c.e.fictif.retenir.set(true);
    c.e.choisir(FICHIER);
    c.f7();
    c.repondre_aussitot("Garder les deux");
    let rang =
        c.e.noms(Cote::Second)
            .iter()
            .position(|n| n == "Cargo.toml");
    c.choisir_en_face(rang.unwrap());
    c.f7();
    c.repondre_aussitot("Remplacer");
    c.rater_la_copie();
    c.lacher();
    assert_eq!(c.contenu(CARGO), "abc");
    assert!(c.garde().contains("n'a pas tout fait"), "{}", c.dits());
}

/// Deux F7 coup sur coup, vers l'hôte : les deux partent, dans l'ordre.
#[test]
fn un_second_geste_n_annule_pas_le_premier() {
    let c = Copie::nouvelle();
    c.poser("y.txt", "yyy");
    c.poser("z.txt", "zzz");
    c.choisir_en_face(0);
    c.frapper(Key::F7);
    c.e.ui
        .global::<Panneaux>()
        .invoke_cliquer_ligne(CoteUi::Second, 1, false, false);
    c.frapper(Key::F7);
    c.tourner();
    assert_eq!(
        (c.contenu("/srv/app/y.txt"), c.contenu("/srv/app/z.txt")),
        ("yyy".into(), "zzz".into())
    );
}

/// Le compte d'un dossier, puis F7 vers l'hôte : la boîte s'ouvre, puis l'envoi se fait.
#[test]
fn un_envoi_n_annule_pas_un_compte() {
    let c = Copie::nouvelle();
    c.poser("z.txt", "zzz");
    c.e.choisir(DOSSIER);
    c.frapper(Key::Delete);
    c.e.ui
        .global::<Panneaux>()
        .invoke_cliquer_ligne(CoteUi::Second, 0, false, false);
    c.frapper(Key::F7);
    c.e.tourner();
    // La liste sous les yeux a changé : rien ne se demande, et cela se dit.
    let dit = c.dits();
    assert!(
        dit.contains(SUPPRIMER) || dit.contains("pendant le compte"),
        "{dit}"
    );
    if c.question().is_some() {
        c.repondre("Annuler");
    }
    c.tourner();
    assert_eq!(c.contenu("/srv/app/z.txt"), "zzz");
    assert!(c.a("/srv/app/src/a.txt"));
}

/// Dès le geste, la barre dit ce qui se prépare, et « Arrêter » y renonce tout de suite.
#[test]
fn l_attente_se_montre_et_s_arrete() {
    let c = Copie::nouvelle();
    let numero = c.e.numero;
    let avant = c.chez();
    c.poser("z.txt", "zzz");
    for (cote, touche, attendu) in [
        (
            CoteUi::Second,
            Key::F7,
            "Préparation de la copie de 1 élément",
        ),
        (UN, Key::Delete, "Compte de ce qui partirait"),
        (UN, Key::F7, "Préparation de la copie de 1 élément"),
    ] {
        c.e.geste(|p| p.invoke_cliquer_ligne(cote, 0, false, false));
        c.frapper(touche);
        let en_cours = avec_chantier(|c| c.en_cours(numero))
            .flatten()
            .expect(attendu);
        assert_eq!(en_cours.libelle, attendu);
        c.arreter();
        assert_eq!(
            avec_chantier(|c| c.en_cours(numero)).flatten(),
            None,
            "{attendu}"
        );
        c.tourner();
        assert_eq!(c.question(), None);
        assert!(c.dits().contains("rrêté"), "{attendu} : {}", c.dits());
        assert_eq!(c.chez(), avant);
        assert_eq!(c.arrives(), contient([("z.txt", "zzz")]));
    }
}

/// Arrêtée pendant sa question, la copie ne laisse pas partir la suppression demandée derrière elle.
#[test]
fn une_copie_a_qui_l_on_renonce_retient_la_suppression() {
    let c = Copie::nouvelle();
    c.poser("Cargo.toml", "le mien");
    c.e.choisir(FICHIER);
    c.frapper(Key::F7);
    c.frapper(Key::Delete);
    c.e.tourner();
    let (titre, _) = c.question().expect("celle des noms pris");
    assert!(titre.contains("déjà"), "{titre}");
    c.repondre("Annuler");
    // Elle ne se demande même pas.
    c.rien_n_est_efface();
    assert_eq!(c.e.ui.global::<Conflit>().get_boutons().row_count(), 4);
}
