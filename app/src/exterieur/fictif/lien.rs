//! L'interrupteur « Ouvrir les dossiers de Windows dans Récif », sans registre.

use std::fmt;

use recif_lien::pose::Etat;

use super::Fictif;
use crate::lien;
use crate::ouvriers::Retour;

/// Une demande sans réponse encore.
pub struct DemandeRetenue {
    pub quoi: lien::Demande,
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "seuls les tests lâchent les demandes")
    )]
    pub retour: Retour<lien::Reponse>,
}

impl fmt::Debug for DemandeRetenue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.quoi.fmt(f)
    }
}

impl Fictif {
    pub(in crate::exterieur) fn demander_au_lien(
        &self,
        quoi: lien::Demande,
        retour: Retour<lien::Reponse>,
    ) {
        if self.lien_retenu.get() {
            self.demandes_au_lien
                .borrow_mut()
                .push(DemandeRetenue { quoi, retour });
        } else {
            self.repondre_du_lien(quoi, retour);
        }
    }

    fn repondre_du_lien(&self, quoi: lien::Demande, retour: Retour<lien::Reponse>) {
        let etat = self.lien.get();
        let sans_porte = etat == Some(Etat::SansPorte);
        let voulu = match quoi {
            lien::Demande::Relire => None,
            lien::Demande::Allumer => Some(Etat::Allume),
            lien::Demande::Eteindre => Some(Etat::Eteint),
            lien::Demande::Verifier => sans_porte.then_some(Etat::Eteint),
        };
        let muet = self.lien_illisible.get();
        let en_panne = voulu.is_some() && self.lien_en_panne.get();
        if voulu.is_some() && !en_panne {
            self.lien.set(voulu);
        }
        retour(lien::Reponse {
            etat: self.lien.get().filter(|_| !muet),
            porte: !self.lien_sans_porte.get(),
            echec: (muet || en_panne).then(|| lien::Echec {
                // Comme Windows le dirait.
                detail: std::io::Error::from_raw_os_error(5).to_string(),
                sans_porte: self.lien_sans_porte.get(),
            }),
            porte_partie: quoi == lien::Demande::Verifier && voulu.is_some() && !en_panne,
        });
    }

    /// Les demandes retenues obtiennent leur réponse, dans l'ordre.
    #[cfg(test)]
    pub fn lacher_le_lien(&self) {
        self.lien_retenu.set(false);
        for DemandeRetenue { quoi, retour } in self.demandes_au_lien.take() {
            self.repondre_du_lien(quoi, retour);
        }
    }
}
