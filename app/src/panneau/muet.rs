//! Un dossier dont le partage ne répond plus : la liste déjà lue reste, et dit de quand elle est (R2224).

use recif_sys::liste::ErreurListe;

use super::Panneau;
use crate::jour;

#[derive(Default)]
pub(super) struct Silence {
    /// L'heure de la dernière lecture entière du dossier montré ; `None` si aucune ne l'a été.
    lu_a: Option<String>,
    /// La dernière lecture n'a pas eu de réponse, et la liste montrée est celle d'avant.
    muet: bool,
    /// L'onglet a déjà lu un dossier en entier, celui-ci ou un autre.
    deja_lu: bool,
    /// Il s'est ouvert sur le dossier de démarrage, sans qu'on le demande.
    du_demarrage: bool,
}

/// Une liste gardée malgré le silence de son partage.
#[derive(Debug, PartialEq, Eq)]
pub struct Gardee<'a> {
    /// De quand elle est ; `None` : lue à demi.
    pub lu_a: Option<&'a str>,
}

impl Panneau {
    /// La liste gardée, si le dossier montré ne répond plus.
    pub fn gardee(&self) -> Option<Gardee<'_>> {
        let montre = self.silence.muet && !self.en_partout();
        montre.then_some(Gardee {
            lu_a: self.silence.lu_a.as_deref(),
        })
    }

    /// Vrai si la dernière lecture du dossier n'a pas eu de réponse, qu'une liste soit gardée ou non.
    pub(super) fn sans_reponse(&self) -> bool {
        self.silence.muet || self.erreur == Some(ErreurListe::NeRepondPas)
    }

    /// Vrai si la liste montrée est celle d'avant le silence du partage.
    pub(super) fn perimee(&self) -> bool {
        self.silence.muet
    }

    /// Le partage a pu revenir : le dossier que l'onglet montre se relit, s'il n'avait pas répondu.
    pub fn reessayer(&mut self) {
        if self.sans_reponse() && !self.est_cache() && !self.dort() && !self.lit_encore() {
            self.relire();
        }
    }

    /// Le dossier vient d'être lu en entier.
    pub(super) fn dossier_lu(&mut self) {
        self.silence = Silence {
            lu_a: Some(jour::heure()),
            muet: false,
            deja_lu: true,
            du_demarrage: false,
        };
    }

    /// Plus rien de lu n'est montré.
    pub(super) fn oublier_la_lecture(&mut self) {
        self.silence = Silence {
            deja_lu: self.silence.deja_lu,
            du_demarrage: self.silence.du_demarrage,
            ..Silence::default()
        };
    }

    /// L'onglet vient de s'ouvrir sur le dossier de démarrage, sans qu'on le demande.
    pub fn venir_du_demarrage(&mut self) {
        self.silence.du_demarrage = true;
    }

    /// Vrai tant qu'il n'en est pas parti, et ne l'a pas lu.
    pub(super) fn attend_le_demarrage(&self) -> bool {
        self.silence.du_demarrage && self.ouvertures == 1 && self.n_a_rien_lu()
    }

    /// Vrai si l'onglet n'a encore rien lu, ni montré, d'un dossier.
    pub(super) fn n_a_rien_lu(&self) -> bool {
        !self.silence.deja_lu && self.dans_le_dossier(<[_]>::is_empty)
    }

    /// La lecture n'a pas eu de réponse : ce qui est lu du dossier reste. Faux si rien ne l'est. Rien ne s'y renomme : le
    /// renommage en cours s'en va.
    pub(super) fn garder_la_liste(&mut self) -> bool {
        let lu = self.silence.lu_a.is_some() || !self.dans_le_dossier(<[_]>::is_empty);
        self.silence.muet = lu;
        if lu {
            self.erreur = None;
            self.renommage = None;
        }
        lu
    }
}
