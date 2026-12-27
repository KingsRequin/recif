//! L'état des demandes du pilote : la dernière voulue de chaque sorte, et si sa réponse est déjà
//! montrée (R298).

use super::demandes::{DemandeApercu, Sorte};

/// La dernière demande voulue de chaque sorte, dans l'ordre où elles l'ont été (la plus récente
/// à la fin), et si sa réponse est déjà montrée.
#[derive(Debug, Default)]
pub(super) struct Voulues {
    demandes: Vec<(DemandeApercu, bool)>,
}

impl Voulues {
    /// `demande` remplace la voulue de sa sorte et devient la plus récente.
    pub fn vouloir(&mut self, demande: DemandeApercu) {
        let sorte = demande.quoi.sorte();
        self.demandes.retain(|(d, _)| d.quoi.sorte() != sorte);
        self.demandes.push((demande, false));
    }

    /// Vrai si `demande` est la dernière voulue de sa sorte.
    pub fn est_voulue(&self, demande: &DemandeApercu) -> bool {
        self.demandes.iter().any(|(d, _)| d == demande)
    }

    /// Vrai si une demande de `sorte` est voulue, répondue ou non.
    pub fn a(&self, sorte: Sorte) -> bool {
        self.demandes.iter().any(|(d, _)| d.quoi.sorte() == sorte)
    }

    /// Vrai si la voulue de `sorte` attend encore sa réponse.
    pub fn attend(&self, sorte: Sorte) -> bool {
        self.en_attente(sorte).is_some()
    }

    /// La voulue de `sorte` qui attend encore sa réponse.
    pub fn en_attente(&self, sorte: Sorte) -> Option<&DemandeApercu> {
        self.demandes
            .iter()
            .find(|(d, repondue)| !repondue && d.quoi.sorte() == sorte)
            .map(|(d, _)| d)
    }

    /// La réponse de `demande` est montrée : elle n'est plus à faire.
    pub fn repondue(&mut self, demande: &DemandeApercu) {
        if let Some((_, repondue)) = self.demandes.iter_mut().find(|(d, _)| d == demande) {
            *repondue = true;
        }
    }

    /// Celles qui attendent encore leur réponse, la plus récente à la fin : les travaux la
    /// servent d'abord.
    pub fn a_faire(&self) -> Vec<DemandeApercu> {
        self.demandes
            .iter()
            .filter(|(_, repondue)| !repondue)
            .map(|(d, _)| d.clone())
            .collect()
    }

    /// Tout reste voulu, à la génération `generation` : les réponses d'avant ne comptent plus.
    pub fn dater(&mut self, generation: u64) {
        for (demande, _) in &mut self.demandes {
            demande.generation = generation;
        }
    }

    /// Plus rien n'est voulu de `sorte` (l'image dézoomée ne veut plus de région) : sa
    /// réponse, si elle vient, est jetée.
    pub fn retirer(&mut self, sorte: Sorte) {
        self.demandes.retain(|(d, _)| d.quoi.sorte() != sorte);
    }

    /// Ne veut plus que ce que `garder` garde.
    pub fn garder(&mut self, garder: impl Fn(&DemandeApercu) -> bool) {
        self.demandes.retain(|(d, _)| garder(d));
    }

    /// Plus rien n'est voulu : un autre sujet.
    pub fn oublier(&mut self) {
        self.demandes.clear();
    }
}
