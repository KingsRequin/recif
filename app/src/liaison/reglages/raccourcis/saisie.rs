//! La touche qu'une commande attend : ce qui est tenu, pourquoi la précédente ne va pas, et à qui la prendre. Tout le
//! clavier y passe : Échap renonce, Suppr retire le raccourci, et rien d'autre n'agit.

use recif_core::raccourcis::{Commande, Refus};
use recif_core::reglages::Changement;
use recif_sys::clavier::touche_du_signe;
use recif_ui::{FrappeDeReglages, LigneDeReglage};
use slint::SharedString;
use slint::platform::Key;

use super::super::lignes::gestes;
use crate::exterieur::{self, Exterieur};
use crate::raccourcis::{Frappe, Voulue};

/// Ce que Slint dit de chaque modificateur, à gauche et à droite. AltGr n'en est pas un pour lui.
const TENUES: [(Key, &str); 8] = [
    (Key::Control, "Ctrl"),
    (Key::ControlR, "Ctrl"),
    (Key::Alt, "Alt"),
    (Key::AltGr, "AltGr"),
    (Key::Shift, "Maj"),
    (Key::ShiftR, "Maj"),
    (Key::Meta, "Win"),
    (Key::MetaR, "Win"),
];

/// Tout le reste du clavier va à la saisie, Tab compris.
const AIDE: &str = "Échap : ne rien changer. Suppr : aucun raccourci.";

pub(in super::super) struct Attendue {
    commande: Commande,
    tenues: String,
    refus: &'static str,
    /// La touche pressée, déjà à une autre commande : Entrée la prend quand même.
    disputee: Option<Voulue>,
}

impl Attendue {
    pub(super) fn neuve(commande: Commande) -> Self {
        Self {
            commande,
            tenues: String::new(),
            refus: "",
            disputee: None,
        }
    }

    /// Celle-ci, tout de suite si elle est libre ; sinon, on attend de savoir s'il faut la prendre.
    pub(super) fn vouloir(voulue: Voulue) -> Option<Self> {
        if voulue.dispute().is_none() {
            super::changer(voulue.changements());
            return None;
        }
        Some(Self {
            disputee: Some(voulue.clone()),
            ..Self::neuve(voulue.commande())
        })
    }

    /// Prend la touche disputée ; faux s'il n'y en a pas, ou plus : une autre fenêtre ou le fichier a pu la libérer.
    pub(in super::super) fn prendre_quand_meme(&mut self) -> bool {
        let disputee = self.disputee.take();
        let Some(voulue) = disputee.filter(|voulue| voulue.dispute().is_some()) else {
            return false;
        };
        super::changer(voulue.changements());
        true
    }

    /// Ce que montre la ligne qui attend.
    pub(in super::super) fn montrer(&self, ligne: &mut LigneDeReglage) {
        ligne.en_saisie = true;
        ligne.change = false;
        ligne.note = match self.refus {
            "" => AIDE.into(),
            refus => refus.into(),
        };
        ligne.touche = match self.tenues.as_str() {
            "" => "Appuie sur la nouvelle touche".into(),
            tenues => tenues.into(),
        };
        if let Some((touche, autres)) = self.disputee.as_ref().and_then(Voulue::dispute) {
            let noms: Vec<_> = (autres.into_iter())
                .map(|commande| format!("« {} »", commande.nom()))
                .collect();
            let noms = noms.join(" et ");
            ligne.touche = touche.into();
            ligne.note = format!("Déjà prise par {noms}. Entrée pour la prendre.").into();
            ligne.gestes = gestes(&[("La prendre quand même", "")]);
        }
    }

    /// Une touche pressée, ou `relachee` ; vrai si la ligne n'attend plus rien.
    pub(in super::super) fn frapper(&mut self, frappe: &FrappeDeReglages, relachee: bool) -> bool {
        // Tenue, elle a déjà dit ce qu'elle avait à dire.
        if frappe.repetee {
            return false;
        }
        let est = |touche: Key| frappe.texte == SharedString::from(touche);
        if est(Key::Escape) {
            return !relachee;
        }
        // Slint dit l'état d'avant la touche.
        let tenue = |nom: &str| {
            let avant = match nom {
                "Ctrl" => frappe.ctrl,
                "Alt" => frappe.alt,
                "Maj" => frappe.maj,
                "Win" => frappe.windows,
                _ => false,
            };
            match TENUES.iter().any(|(touche, n)| *n == nom && est(*touche)) {
                true => !relachee,
                false => avant,
            }
        };
        let noms = ["Ctrl", "Alt", "AltGr", "Maj", "Win"];
        let tenues = noms.into_iter().filter(|nom| tenue(nom));
        self.tenues = tenues.map(|nom| format!("{nom}+")).collect();
        // Le refus se lit jusqu'à la touche suivante.
        if relachee {
            return false;
        }
        self.refus = "";
        if self.tenues.is_empty() && est(Key::Return) && self.prendre_quand_meme() {
            return true;
        }
        self.disputee = None;
        if TENUES.iter().any(|(touche, _)| est(*touche)) {
            return false;
        }
        if self.tenues.is_empty() && est(Key::Delete) {
            super::changer([Changement::Raccourci(
                self.commande.cle().to_owned(),
                Some(String::new()),
            )]);
            return true;
        }
        match self.lire(frappe) {
            Err(refus) => self.refus = refus,
            Ok(voulue) => match Self::vouloir(voulue) {
                None => return true,
                Some(disputee) => self.disputee = disputee.disputee,
            },
        }
        false
    }

    fn lire(&self, frappe: &FrappeDeReglages) -> Result<Voulue, &'static str> {
        if frappe.windows {
            return Err(raison(Refus::DeWindows));
        }
        // Slint ne dit rien d'AltGr, sinon le signe qu'elle écrit.
        if !frappe.alt && exterieur::avec(Exterieur::alt_tenu) {
            return Err(raison(Refus::AltGr));
        }
        let frappe = Frappe {
            texte: &frappe.texte,
            ctrl: frappe.ctrl,
            maj: frappe.maj,
            alt: frappe.alt,
        };
        let touche = frappe.touche(touche_du_signe).ok_or(Refus::PasSurCeClavier);
        let voulue = touche.and_then(|touche| Voulue::touche(self.commande, touche));
        voulue.map_err(raison)
    }
}

/// Pourquoi une touche ne se donne pas (R2820).
fn raison(refus: Refus) -> &'static str {
    match refus {
        Refus::Fixe => "Cette touche est fixe : elle garde son rôle.",
        Refus::SansCtrlNiAlt => "Il faut Ctrl ou Alt avec cette touche.",
        Refus::AltGr => "Ctrl et Alt ensemble font AltGr : choisis l'une des deux.",
        Refus::DeWindows => "Windows garde cette touche pour lui.",
        Refus::PasSurCeClavier => "Récif ne reconnaît pas cette touche.",
    }
}
