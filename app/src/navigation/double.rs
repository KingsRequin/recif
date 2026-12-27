//! Les deux panneaux d'une fenêtre : lequel est actif, le second qui s'ouvre et se referme (F10),
//! et les onglets qui se ferment d'un côté ou de l'autre (R613, R614).

use recif_core::disposition::Cote;
use recif_core::distant::Alias;
use recif_core::distant::docker::Parc;

use super::rangee::{Onglet, Rangee};
use super::{Effets, Navigation};
use crate::ouvriers::Lecture;
use crate::panneau::Panneau;

/// Ce que ferme la fermeture d'un onglet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fermeture {
    /// Lui seul.
    Onglet,
    /// Son panneau, dont il était le dernier : l'autre reste, seul.
    Panneau,
    /// La fenêtre, dont il était le dernier : il reste, et c'est elle qui se cache (R6, voir
    /// `vie.rs`).
    Fenetre,
}

impl Navigation {
    // ---- Les panneaux ----

    /// Vrai si la fenêtre a deux panneaux, même quand elle n'a la place d'en montrer qu'un.
    pub fn double(&self) -> bool {
        self.double
    }

    /// Le côté du panneau actif : celui que visent le clavier, les menus et la barre latérale.
    pub fn actif(&self) -> Cote {
        self.actif
    }

    /// Les onglets et la barre d'adresse du panneau de ce côté, s'il est là ; le second refermé
    /// n'y est plus, même s'il garde ses onglets endormis.
    pub fn rangee(&self, cote: Cote) -> Option<&Rangee> {
        match cote {
            Cote::Premier => Some(&self.premiere),
            Cote::Second => self.seconde.as_ref().filter(|_| self.double),
        }
    }

    pub fn rangee_mut(&mut self, cote: Cote) -> Option<&mut Rangee> {
        match cote {
            Cote::Premier => Some(&mut self.premiere),
            Cote::Second => self.seconde.as_mut().filter(|_| self.double),
        }
    }

    /// Voir [`Rangee::recevoir_le_parc`] ; le panneau fermé aussi.
    pub fn recevoir_le_parc(&mut self, alias: &Alias, parc: &Parc) -> bool {
        let premiere = self.premiere.recevoir_le_parc(alias, parc);
        let seconde = (self.seconde.as_mut()).is_some_and(|r| r.recevoir_le_parc(alias, parc));
        premiere || seconde
    }

    /// La rangée du panneau actif.
    pub(super) fn active(&self) -> &Rangee {
        self.rangee(self.actif).unwrap_or(&self.premiere)
    }

    pub(super) fn active_mut(&mut self) -> &mut Rangee {
        match (self.actif, &mut self.seconde) {
            (Cote::Second, Some(seconde)) => seconde,
            _ => &mut self.premiere,
        }
    }

    /// Chaque rangée, celle d'un second panneau refermé comprise.
    pub(super) fn rangees(&self) -> impl Iterator<Item = &Rangee> {
        std::iter::once(&self.premiere).chain(&self.seconde)
    }

    pub(super) fn rangees_mut(&mut self) -> impl Iterator<Item = &mut Rangee> {
        std::iter::once(&mut self.premiere).chain(&mut self.seconde)
    }

    /// Ceux qu'on voit, un par côté.
    pub fn panneaux_montres(&self) -> impl Iterator<Item = &Panneau> {
        self.rangees().map(Rangee::panneau)
    }

    /// Le panneau d'en face : celui que montre l'autre côté, s'il est là.
    pub fn en_face(&self) -> Option<&Panneau> {
        self.rangee(self.actif.autre()).map(Rangee::panneau)
    }

    /// Les panneaux de tous les onglets des deux côtés, sauf ceux qui dorment.
    pub fn tous_les_panneaux(&self) -> impl Iterator<Item = &Panneau> {
        let rangees = Cote::TOUS.into_iter().filter_map(|cote| self.rangee(cote));
        rangees.flat_map(Rangee::panneaux).filter(|p| !p.dort())
    }

    /// Le second panneau s'ouvre : ses onglets d'avant reviennent, celui qu'il montre réveillé
    /// (R658), sinon un onglet neuf au même endroit que le premier, qui reste actif (R613).
    pub fn ouvrir_le_second(&mut self) {
        if self.double {
            return;
        }
        self.double = true;
        match &mut self.seconde {
            Some(seconde) => seconde.reveiller(),
            None => {
                let onglet = Onglet::au_meme_endroit(self.premiere.panneau(), &self.poste);
                self.seconde = Some(Rangee::nouvelle(onglet));
            }
        }
    }

    /// Le second panneau se referme : ses onglets s'endorment, et le premier est l'actif (R613).
    pub fn fermer_le_second(&mut self) {
        if !self.double {
            return;
        }
        self.double = false;
        self.actif = Cote::Premier;
        if let Some(seconde) = &mut self.seconde {
            seconde.fermer_l_adresse();
            seconde.endormir();
        }
    }

    /// Le panneau de ce côté devient l'actif, s'il est là. La saisie et le menu du chemin du côté
    /// quitté se ferment ; sa recherche reste. Rien ne se relit.
    pub fn activer_cote(&mut self, cote: Cote) {
        if cote == self.actif || self.rangee(cote).is_none() {
            return;
        }
        self.active_mut().fermer_l_adresse();
        self.actif = cote;
    }

    /// Les deux panneaux changent de côté, chacun avec tous ses onglets ; l'actif suit son dossier
    /// (R618). Rien ne se relit.
    pub fn echanger(&mut self) {
        if !self.double {
            return;
        }
        self.active_mut().fermer_l_adresse();
        if let Some(seconde) = &mut self.seconde {
            std::mem::swap(&mut self.premiere, seconde);
            self.premiere.echanger_la_place(seconde);
            self.actif = self.actif.autre();
        }
    }

    /// Ctrl+W, la croix ou le clic du milieu sur l'onglet `i` de ce côté. Le dernier du second
    /// finit le double ; le dernier du premier fait du second l'unique, à sa place (R614).
    pub fn fermer_onglet_de(&mut self, cote: Cote, i: usize) -> Fermeture {
        let dernier = (self.rangee_mut(cote)).is_some_and(|rangee| rangee.fermer_onglet(i));
        if !dernier {
            return Fermeture::Onglet;
        }
        if !self.double {
            return Fermeture::Fenetre;
        }
        self.fermer_le_panneau(cote);
        Fermeture::Panneau
    }

    /// Le panneau de ce côté disparaît, l'autre est l'unique : le second prend au besoin la place du
    /// premier. Rend ses onglets ; `None` s'il n'y a pas de second.
    fn fermer_le_panneau(&mut self, cote: Cote) -> Option<Rangee> {
        self.double = false;
        self.actif = Cote::Premier;
        let mut fermee = self.seconde.take()?;
        if cote == Cote::Premier {
            fermee.prendre_la_place_de(&self.premiere);
            std::mem::swap(&mut self.premiere, &mut fermee);
        }
        Some(fermee)
    }

    /// L'onglet `de` (son côté, son rang) se pose du côté `vers.0`, avant l'onglet de rang `vers.1`,
    /// ou au bout si ce rang est leur nombre ; le panneau d'arrivée est l'actif. Dans sa
    /// rangée, celui qui se montre reste le même ; en face, l'onglet s'y montre, tel qu'il est :
    /// rien ne se relit (R624). Vrai s'il était seul dans son panneau, qui se ferme alors.
    pub fn deplacer_onglet(&mut self, de: (Cote, usize), vers: (Cote, usize)) -> bool {
        let ((depuis, i), (cote, rang)) = (de, vers);
        if cote == depuis {
            if let Some(rangee) = self.rangee_mut(cote) {
                rangee.deplacer(i, if rang > i { rang - 1 } else { rang });
            }
            self.activer_cote(cote);
            return false;
        }
        let combien = (self.rangee(depuis)).map_or(0, |rangee| rangee.panneaux().count());
        if i >= combien || self.rangee(cote).is_none() {
            return false;
        }
        let seul = combien == 1;
        let onglet = if seul {
            (self.fermer_le_panneau(depuis)).map(Rangee::en_onglet_montre)
        } else {
            (self.rangee_mut(depuis)).and_then(|rangee| rangee.detacher(i))
        };
        // Son panneau fermé, celui d'arrivée est l'unique, donc l'actif.
        self.activer_cote(cote);
        if let Some(onglet) = onglet {
            self.active_mut().inserer(rang, onglet);
        }
        seul
    }

    /// Une lecture va à son onglet, de quelque côté qu'il soit ; jetée s'il est fermé.
    pub(super) fn recevoir_lecture(&mut self, onglet: u64, lecture: Lecture) -> Effets {
        let mut cotes = Cote::TOUS.into_iter();
        let Some(cote) =
            cotes.find(|c| self.rangee(*c).is_some_and(|r| r.rang_de(onglet).is_some()))
        else {
            return Effets::default();
        };
        let effets = (self.rangee_mut(cote)).and_then(|r| r.recevoir_lecture(onglet, lecture));
        Effets {
            cote,
            ..effets.unwrap_or_default()
        }
    }
}
