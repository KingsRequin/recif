//! La recherche du dossier, côté liaison : ce qui s'écrit dans son champ, ce qui se tape dans la liste
//! (R836), et le clavier qui passe de l'un à l'autre (R838).

use std::time::Duration;

use recif_core::disposition::Cote;
use recif_core::requete::Recherche;

use super::ailleurs::refus_de_chercher;
use super::corbeille::PAS_PARTOUT;
use super::{FENETRES, Liaison, agir};
use crate::apercu::horloge;
use crate::apercu::lenteur::LECTURE_LONGUE;
use crate::barre_bas::Attente;
use crate::clavier::Touche;
use crate::navigation::Navigation;
use crate::panneau::{Etat, Panneau};

/// L'appel du champ de recherche d'un côté. Il vit autant que la fenêtre, comme la barre d'adresse qui en
/// retient le numéro : celui d'une vue, reparti de zéro avec elle, retomberait sur un appel déjà suivi.
#[derive(Clone, Copy, Default)]
pub(super) struct AppelDuChamp {
    /// Change à chaque appel, sans jamais revenir en arrière.
    pub(super) numero: i32,
    /// Le texte du champ est choisi ; sinon, le curseur va à la fin.
    pub(super) choisit: bool,
}

/// Cherche `recherche` dans l'onglet montré de la fenêtre `numero`.
pub fn chercher(numero: u64, recherche: Recherche) {
    agir(numero, move |liaison| {
        liaison.faire(|nav| nav.panneau_mut().chercher(recherche));
    });
}

/// Où en est une recherche.
pub struct Avancement {
    pub etat: Etat,
    /// Voir [`Resultats::a_repondu`](crate::panneau::Resultats::a_repondu).
    pub a_repondu: bool,
    /// Le nombre d'éléments de la liste.
    pub nombre: usize,
}

/// Où en est la recherche de l'onglet montré ; `None` sans fenêtre, ou sans recherche.
pub fn montree(numero: u64) -> Option<Avancement> {
    let partage = FENETRES.with(|r| r.borrow().trouver(numero))?;
    let liaison = partage.try_borrow().ok()?;
    let panneau = liaison.nav.panneau();
    let resultats = panneau.resultats()?;
    Some(Avancement {
        etat: resultats.etat(),
        a_repondu: resultats.a_repondu(),
        nombre: panneau.contenu().entrees().len(),
    })
}

impl Liaison {
    /// Une frappe dans la recherche de ce côté : son panneau devient l'actif, sans que la liste
    /// prenne le clavier, que le champ garde (R654). Le nom en cours se valide avant ; refusé, le
    /// clavier déjà dans la recherche, il est abandonné (R150).
    pub(super) fn filtrer(&mut self, cote: Cote, texte: &str) {
        if !self.quitter_le_renommage() {
            return;
        }
        self.passer_a(cote);
        self.faire(|nav| nav.filtrer(texte));
    }

    /// Ctrl+F, F3 ou la loupe : la recherche de l'actif s'ouvre, ou reprend le clavier, tout choisi.
    /// Ctrl+Maj+F (`partout`) : sur tous les disques, même déjà ouverte. Éteinte, elle dit pourquoi.
    pub(super) fn chercher(&mut self, partout: bool) {
        if self.refuser_de_chercher() {
            return;
        }
        self.appeler_le_champ(true, |nav| nav.chercher(partout));
        if partout && self.nav.panneau().montre_la_corbeille() {
            self.dire(PAS_PARTOUT.to_owned());
        }
    }

    /// « Ici », « Partout » ou un filtre de l'actif, pressé : le clavier reste où il est, sauf dans un nom,
    /// qui se valide avant.
    pub(super) fn affiner_la_recherche(&mut self, action: impl FnOnce(&mut Panneau)) {
        if self.quitter_le_renommage() {
            self.faire(|nav| action(nav.panneau_mut()));
        }
    }

    /// Ce que la recherche du panneau doit encore, et le temps jusqu'au moment où elle durera, s'il y a à
    /// le dire (R820).
    pub(super) fn attente_de(panneau: &Panneau) -> (Attente, Option<Duration>) {
        let Some(resultats) = panneau.resultats().filter(|r| r.demande()) else {
            return (Attente::SansDemande, None);
        };
        let Some(depuis) = resultats.attente(horloge::maintenant()) else {
            let attente = match resultats.etat() {
                Etat::Finie => Attente::Finie,
                Etat::Echouee(_) => Attente::Echouee,
                // Un onglet qui ne cherche pas encore n'a pas rien trouvé.
                Etat::AFaire | Etat::EnCours => Attente::Courte,
            };
            return (attente, None);
        };
        let reste = LECTURE_LONGUE.saturating_sub(depuis);
        if reste.is_zero() {
            (Attente::Longue, None)
        } else {
            (Attente::Courte, Some(reste))
        }
    }

    /// Une lettre tapée dans la liste : elle va à la recherche de l'actif, le curseur après elle.
    pub(super) fn ecrire(&mut self, c: char) {
        if self.refuser_de_chercher() {
            return;
        }
        self.appeler_le_champ(false, |nav| nav.ecrire_dans_la_recherche(c));
    }

    /// Vrai si la recherche de l'actif est éteinte, comme son bouton : la barre d'état dit pourquoi.
    fn refuser_de_chercher(&mut self) -> bool {
        let refus = refus_de_chercher(self.nav.panneau());
        if !refus.is_empty() {
            self.dire(format!("{refus}."));
        }
        !refus.is_empty()
    }

    /// Fait `action`, qui ouvre la recherche de l'actif : son champ prendra le clavier, son texte repris
    /// d'ici. Un nom refusé garde le sien, et le champ n'est pas appelé.
    fn appeler_le_champ(&mut self, choisit: bool, action: impl FnOnce(&mut Navigation)) {
        if !self.quitter_le_renommage() {
            return;
        }
        let appel = &mut self.appels[self.nav.actif().rang()];
        *appel = AppelDuChamp {
            numero: appel.numero.wrapping_add(1),
            choisit,
        };
        self.faire(action);
    }

    /// ↓ dans le champ de recherche de l'actif, ou Entrée si `ouvrir` : le clavier descend à la liste, sur
    /// le premier résultat. Entrée ouvre celui qui est seul, comme un double-clic : il n'a pas à être
    /// choisi, contrairement à ce qu'elle ouvre depuis la liste (R912). Le champ garde le clavier sans
    /// résultat, ou quand c'est un fichier qui s'est ouvert.
    pub(super) fn descendre_dans_les_resultats(&mut self, ouvrir: bool) {
        let panneau = self.nav.panneau();
        if ouvrir && panneau.un_seul_resultat() {
            self.ouvrir_element(0);
            return;
        }
        if panneau.contenu().entrees().is_empty() {
            return;
        }
        self.touche(Touche::Debut { maj: false });
        if let Some(ui) = self.ui.upgrade() {
            ui.invoke_clavier_a_la_liste(true);
        }
    }

    /// Échap, dans le champ ou dans la liste, ou la croix : tout le dossier revient, et l'élément choisi
    /// parmi les résultats se voit encore.
    pub(super) fn fermer_la_recherche(&mut self) {
        self.faire(Navigation::fermer_recherche);
        let choisi = self.nav.panneau().contenu().a_ouvrir();
        if let (Some(rang), Some(ui)) = (choisi, self.ui.upgrade()) {
            self.montrer_la_ligne(&ui, self.nav.actif(), rang);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, channel};

    use recif_core::entree::Entree;
    use recif_core::requete::{Endroit, Portee};

    use super::*;
    use crate::exterieur::{self, Exterieur, Fictif, RechercheRetenue};
    use crate::ouvriers::Lecture;
    use crate::ouvriers::recherche::Echec;

    /// « x » cherché partout ; l'essai répond à la place d'Everything, et avance l'heure.
    struct Banc {
        p: Panneau,
        rx: Receiver<Lecture>,
        fictif: Rc<Fictif>,
        heure: Rc<Cell<Duration>>,
    }

    impl Banc {
        fn nouveau() -> Self {
            let heure = Rc::new(Cell::new(Duration::from_secs(1)));
            let lue = heure.clone();
            horloge::poser(Rc::new(move || lue.get()));
            let fictif = Rc::new(Fictif::default());
            fictif.retenir_les_recherches.set(true);
            exterieur::poser(Exterieur::Fictif(fictif.clone()));
            let (envoi, rx) = channel();
            let mut p = Panneau::new(Arc::new(move |lecture| {
                let _ = envoi.send(lecture);
            }));
            p.chercher(Recherche {
                texte: "x".into(),
                portee: Portee::Partout,
                ..Recherche::default()
            });
            Self {
                p,
                rx,
                fictif,
                heure,
            }
        }

        fn demande(&self) -> RechercheRetenue {
            self.fictif.recherches.take().pop().unwrap()
        }

        fn recevoir(&mut self) {
            while let Ok(lecture) = self.rx.try_recv() {
                self.p.recevoir(lecture);
            }
        }

        fn attente(&self) -> (Attente, Option<Duration>) {
            Liaison::attente_de(&self.p)
        }
    }

    /// Everything fermé, absent ou refusé : la barre n'affirme pas qu'il n'y a rien (R1026).
    #[test]
    fn un_echec_n_est_pas_une_recherche_finie() {
        let mut b = Banc::nouveau();
        b.demande().echouer(Echec::Everything);
        b.recevoir();
        assert_eq!(b.p.contenu().entrees().len(), 0);
        assert_eq!(b.attente(), (Attente::Echouee, None));

        // Un étage est arrivé avant l'échec : il reste (R1036).
        let mut b = Banc::nouveau();
        let demande = b.demande();
        let trouve = Entree {
            nom: r"C:\x.txt".into(),
            ..Entree::default()
        };
        demande.rendre(Endroit::Courant, 1, vec![trouve], false);
        demande.echouer(Echec::Interne);
        b.recevoir();
        assert_eq!(b.p.contenu().entrees().len(), 1);
        assert_eq!(b.attente(), (Attente::Echouee, None));
    }

    #[test]
    fn une_recherche_est_longue_a_400_ms_juste() {
        let mut b = Banc::nouveau();
        let depart = b.heure.get();
        let ms = Duration::from_millis;
        let attente_a = |t: u64| {
            b.heure.set(depart + ms(t));
            b.attente()
        };
        assert_eq!(attente_a(0), (Attente::Courte, Some(ms(400))));
        assert_eq!(attente_a(150), (Attente::Courte, Some(ms(250))));
        assert_eq!(attente_a(399), (Attente::Courte, Some(ms(1))));
        assert_eq!(attente_a(400), (Attente::Longue, None));
        b.demande().rendre(Endroit::Technique, 0, vec![], true);
        b.recevoir();
        assert_eq!(b.attente(), (Attente::Finie, None));
        // Un onglet caché ne cherche pas : il n'a pas rien trouvé.
        b.p.filtrer("xy");
        b.p.se_montrer(false);
        assert_eq!(b.attente(), (Attente::Courte, None));
        b.p.filtrer("");
        assert_eq!(b.attente(), (Attente::SansDemande, None));
    }
}
