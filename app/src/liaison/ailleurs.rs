//! Les lieux distants d'une fenêtre : la section « Ailleurs » de sa barre latérale, et ce qu'un onglet distant montre à la
//! place de sa liste.

pub(super) mod coller;
mod envoyer;
pub(super) mod ouvrir;
pub(super) mod preparer;
pub(super) mod rapporter;
pub(super) mod supprimer;
pub(super) mod terminal;

use recif_core::citation::citer;
use recif_core::disposition::Cote;
use recif_core::distant::LieuDistant;
use recif_core::grille::Sens;
use recif_core::historique::Lieu;
use recif_ui::{FenetrePrincipale, ListeUi, SectionAilleurs, TelephoneUi};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{Liaison, agir};
use crate::ailleurs::adresse::{hote_cite, nom_de_l_hote};
use crate::clavier::Touche;
use crate::exterieur::{self, Exterieur};
use crate::panneau::{BoutonDAilleurs, Panneau};

/// Rien n'est montré où chercher.
const RIEN_A_CHERCHER: &str = "Rien à chercher tant qu'aucun dossier n'est montré";
/// Des conteneurs ne sont pas des fichiers.
const RIEN_ICI: &str = "Rien à chercher ici";

/// Un dossier distant, tel qu'une phrase le nomme : son nom, ou celui de son hôte à la racine.
pub(super) fn nom_du_lieu(lieu: &LieuDistant) -> String {
    let nom = lieu.chemin.nom().map(|nom| nom.affiche());
    nom.unwrap_or_else(|| nom_de_l_hote(&lieu.hote).to_owned())
}

/// « « app » sur « alpha » » ; à la racine, l'hôte seul.
fn nom_et_hote(lieu: &LieuDistant) -> String {
    let hote = citer(&hote_cite(&lieu.hote)).to_string();
    match lieu.chemin.nom() {
        Some(nom) => format!("{} sur {hote}", citer(&nom.affiche())),
        None => hote,
    }
}

/// Pourquoi la recherche de ce panneau est éteinte ; vide si elle s'ouvre.
pub(super) fn refus_de_chercher(panneau: &Panneau) -> &'static str {
    if panneau.docker().is_some() {
        return RIEN_ICI;
    }
    match panneau.message_d_ailleurs() {
        Some(dit) if !dit.is_empty() => RIEN_A_CHERCHER,
        _ => "",
    }
}

/// Pose dans `vue` ce que ce panneau propose sous sa phrase, et ce qu'il ne peut pas ; rien sur ce PC.
pub(super) fn poser_les_boutons(vue: &mut ListeUi, panneau: &Panneau) {
    vue.refus_de_chercher = refus_de_chercher(panneau).into();
    let bouton = panneau.bouton_d_ailleurs();
    vue.bouton = bouton
        .map(BoutonDAilleurs::texte)
        .unwrap_or_default()
        .into();
    let vise = panneau.telephone_vise();
    let telephones = panneau.telephones().iter().enumerate();
    let telephones = telephones.map(|(rang, telephone)| TelephoneUi {
        nom: telephone.nom.as_str().into(),
        vise: rang == vise,
        panne: telephone
            .panne
            .map(|p| p.phrase())
            .unwrap_or_default()
            .into(),
    });
    vue.telephones = ModelRc::new(VecModel::from_iter(telephones));
}

impl Liaison {
    /// Le téléphone, un serveur ou ses conteneurs, dans la barre latérale : dans l'onglet, ou dans un nouvel onglet.
    pub(super) fn ouvrir_l_hote(&mut self, rang: usize, nouvel_onglet: bool) {
        if let Some(lieu) = self.barre.hotes().lieu(rang) {
            if matches!(lieu, recif_core::distant::Ailleurs::QuelTelephone)
                && !self.barre.hotes().telephone()
            {
                self.ajouter_telephone();
                return;
            }
            self.ouvrir_le_lieu(Lieu::ailleurs(lieu), nouvel_onglet);
        } else if let Some(dossier) = self.barre.ouvrir_reseau(rang) {
            self.ouvrir_le_lieu(Lieu::sur(dossier), nouvel_onglet);
        } else if let Some(ui) = self.ui.upgrade() {
            self.marquer_l_hote_ouvert(&ui);
        }
    }

    /// La barre latérale marque l'hôte où est l'actif.
    pub(super) fn marquer_l_hote_ouvert(&self, ui: &FenetrePrincipale) {
        let ailleurs = self.nav.panneau().ailleurs();
        let rang = ailleurs
            .and_then(|ailleurs| self.barre.hotes().rang(ailleurs))
            .or_else(|| {
                self.nav
                    .panneau()
                    .dossier()
                    .and_then(|d| self.barre.hotes().rang_reseau(d))
            });
        let rang = rang.and_then(|rang| i32::try_from(rang).ok());
        ui.global::<SectionAilleurs>()
            .set_ouvert(rang.unwrap_or(-1));
    }

    /// Le bouton de l'actif, `montre` à l'appui. Rien si un autre a pris sa place depuis : l'échec d'une connexion
    /// qu'on arrête ne la relance pas.
    pub(super) fn agir_ailleurs(&mut self, montre: &str) {
        let bouton = self.nav.panneau().bouton_d_ailleurs();
        if let Some(bouton) = bouton.filter(|bouton| bouton.texte() == montre) {
            self.presser_ailleurs(bouton);
        }
    }

    /// Entrée sans rien de choisi fait ce que dit le bouton (R2631) : l'onglet se connecte, réessaie, ou ouvre le terminal
    /// où OpenSSH pose sa question. Elle n'arrête rien.
    pub(super) fn connecter_au_clavier(&mut self) {
        let bouton = self.nav.panneau().bouton_d_ailleurs();
        if let Some(bouton) = bouton.filter(|bouton| *bouton != BoutonDAilleurs::Arreter) {
            self.presser_ailleurs(bouton);
        }
    }

    fn presser_ailleurs(&mut self, bouton: BoutonDAilleurs) {
        match bouton {
            BoutonDAilleurs::AjouterTelephone => self.ajouter_telephone(),
            BoutonDAilleurs::Arreter => self.faire(|nav| nav.panneau_mut().arreter_ailleurs()),
            BoutonDAilleurs::SeConnecter | BoutonDAilleurs::Reessayer => {
                if let Some(alias) = self.nav.panneau().docker() {
                    exterieur::avec(Exterieur::lieux).docker().reessayer(alias);
                }
                self.faire(|nav| nav.panneau_mut().actualiser());
            }
            BoutonDAilleurs::OuvrirUnTerminal => self.ouvrir_la_connexion(),
        }
    }

    /// Double-clic, Entrée ou « Ouvrir » sur la ligne `i` : un dossier s'ouvre dans l'onglet, un fichier avec son appli.
    pub(super) fn ouvrir_l_element_distant(&mut self, i: usize) {
        match self.nav.panneau().dossier_distant_de(i) {
            Some(lieu) => self.faire(|nav| nav.aller_a(lieu)),
            None => self.ouvrir_le_fichier_distant(i),
        }
    }

    pub(super) fn choisir_le_telephone(&mut self, rang: usize) {
        self.faire(|nav| {
            nav.panneau_mut().choisir_le_telephone(rang);
        });
    }

    /// « Quel téléphone ? » : les flèches en visent un, Entrée l'ouvre. Vrai si la touche était pour cette question.
    pub(super) fn touche_des_telephones(&mut self, touche: Touche) -> bool {
        let panneau = self.nav.panneau();
        if panneau.telephones().is_empty() {
            return false;
        }
        let pas = match touche {
            Touche::Fleche {
                sens: Sens::Haut, ..
            } => -1,
            Touche::Fleche {
                sens: Sens::Bas, ..
            } => 1,
            Touche::Debut { .. } => isize::MIN,
            Touche::Fin { .. } => isize::MAX,
            Touche::Ouvrir => {
                let vise = panneau.telephone_vise();
                self.choisir_le_telephone(vise);
                return true;
            }
            _ => return false,
        };
        self.faire(|nav| nav.panneau_mut().viser_un_telephone(pas));
        true
    }

    /// Une connexion en cours se dira à son heure, si elle dure jusque-là.
    pub(super) fn attendre_la_connexion(&self, cote: Cote) {
        let (Some(vue), Some(rangee)) = (self.vue(cote), self.nav.rangee(cote)) else {
            return;
        };
        let reste = rangee.panneau().attente_d_ailleurs();
        let numero = self.numero;
        (vue.connexion).armer(reste.filter(|reste| !reste.is_zero()), move || {
            agir(numero, move |l| {
                if let Some(ui) = l.ui.upgrade() {
                    l.montrer_liste(&ui, cote);
                }
            });
        });
    }
}
