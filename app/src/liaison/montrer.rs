//! Ce que la fenêtre montre de sa navigation : onglets, adresse, chemin, menu, liste et barre
//! d'état. Seul ce qui a changé est réécrit dans les modèles.

use recif_core::chemin::lettre_du_chemin;
use recif_core::disposition::Cote;
use recif_core::format::{self, HorsDeLaVueAPlat};
use recif_ui::{Famille, FenetrePrincipale, LigneMenu, Panneaux};
use slint::{ComponentHandle, SharedString};

use super::note::{montrer_la_note, note_de};
use super::vue::{cote_ui, famille_de_la_racine, signe_de_la_racine};
use super::{Liaison, agir, corbeille, outils, recents};
use crate::barre_bas::{Attente, Etat};
use crate::modeles::poser;
use crate::ouvriers::limite_a_plat;
use crate::panneau::{BoutonDAilleurs, Panneau};
use crate::sous_dossiers::{Ancre, Destination, Menu};

/// Combien de noms le menu du chemin mesure pour prendre sa largeur.
const NOMS_MESURES: usize = 8;

impl Liaison {
    /// Tout l'état de l'actif, après une action. Le panneau d'en face, qu'elle n'a pas touché, reste
    /// tel quel.
    pub(super) fn montrer(&mut self) {
        let actif = self.nav.actif();
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<Panneaux>().set_actif(cote_ui(actif));
            self.montrer_menu(&ui);
        }
        self.montrer_panneau(actif);
    }

    /// Tout l'état des deux panneaux, après ce qui a pu les changer tous les deux.
    pub(super) fn montrer_les_panneaux(&mut self) {
        self.montrer_panneau(self.nav.actif().autre());
        self.montrer();
    }

    /// Tout l'état du panneau de ce côté, s'il est là. Il a pu changer de dossier ou d'onglet :
    /// l'espace de son disque se relit alors.
    pub(super) fn montrer_panneau(&mut self, cote: Cote) {
        self.suivre_espace(cote, false);
        let Some(ui) = self.ui.upgrade().filter(|_| self.vue(cote).is_some()) else {
            return;
        };
        self.montrer_onglets(&ui, cote);
        self.montrer_adresse(&ui, cote);
        self.montrer_segments(cote);
        self.montrer_liste(&ui, cote);
    }

    /// Relit l'espace du disque du dossier que montre ce côté s'il a changé de dossier ou
    /// d'onglet, ou après une `salve` de sa surveillance (un fichier qui grossit le change).
    pub(super) fn suivre_espace(&mut self, cote: Cote, salve: bool) {
        if let Some(rangee) = self.nav.rangee(cote) {
            match rangee.panneau().dossier_de_l_onglet() {
                Some(dossier) => {
                    (self.barre).suivre_espace(cote, rangee.numero_onglet(), dossier, salve);
                }
                None => self.barre.oublier_le_dossier(cote),
            }
        }
    }

    pub(super) fn montrer_liste(&mut self, ui: &FenetrePrincipale, cote: Cote) {
        let actif = cote == self.nav.actif();
        let Some(rangee) = self.nav.rangee_mut(cote) else {
            return;
        };
        let mut haut = 0.0;
        if let Some(vue) = &mut self.vues[cote.rang()] {
            haut = vue.liste.haut();
            vue.montrer_liste(ui, rangee.panneau());
        }
        // Le dossier quitté en remontant, ou les éléments collés ou créés, choisis dès leur
        // arrivée : ils se font voir. L'appli a choisi, pas l'utilisateur : l'avis de
        // l'opération (« 2 éléments copiés ici. ») tient avec ce nouveau choix.
        if rangee.panneau_mut().prendre_voir_curseur() {
            let curseur = rangee.panneau().contenu().curseur();
            if let Some(i) = curseur {
                self.montrer_la_ligne(ui, cote, i);
            }
            if let Some(avis) = self.avis.as_mut().filter(|_| actif) {
                avis.regard.reprendre_le_choix(&self.nav);
            }
        }
        if actif {
            self.suivre_le_renommage(ui);
        } else if let Some(rangee) = self.nav.rangee_mut(cote) {
            // Le champ ne s'ouvre que dans l'actif (R611) : l'élément créé reste choisi.
            rangee.panneau_mut().prendre_renommage();
        }
        self.suivre_la_liste(cote, haut);
        self.attendre_la_connexion(cote);
        self.montrer_etat(ui, cote);
    }

    /// Le champ de renommage après un changement de la liste de l'actif.
    fn suivre_le_renommage(&mut self, ui: &FenetrePrincipale) {
        // Un élément créé vient d'arriver, choisi : son nom passe en renommage, sauf si le focus
        // est ailleurs (recherche, adresse, menu, boîte) : le champ le lui prendrait en pleine
        // frappe (R165). Sinon le champ suit sa ligne, ou se ferme avec le renommage (autre
        // dossier, autre choix, élément parti).
        let arrive = self.nav.panneau_mut().prendre_renommage().is_some();
        if arrive && !ui.get_focus_ailleurs() {
            self.commencer_renommage();
        } else {
            self.montrer_renommage(ui);
        }
        // L'élément en renommage est parti ou a changé de nom sur le disque : le champ s'est
        // fermé sans rien écrire, la barre d'état le dit (R166).
        if let Some(nom) = self.nav.panneau_mut().prendre_renommage_perdu() {
            self.dire(format::renommage_perdu(&nom));
        }
    }

    /// La barre d'état de ce côté : la sélection, les éléments, l'espace libre du disque du
    /// dossier, le pont et les outils. La liste n'est pas touchée. Pour l'actif, aussi l'avis tant que rien
    /// n'a changé et les actions possibles, puis le sujet de l'aperçu ; la boîte de confirmation se
    /// ferme si ce qu'elle confirme a changé. Tant qu'un rectangle se tire, les actions et l'aperçu
    /// attendent (R833).
    pub(super) fn montrer_etat(&mut self, ui: &FenetrePrincipale, cote: Cote) {
        if let Some(rangee) = self.nav.rangee(cote) {
            let panneau = rangee.panneau();
            let (attente, reste) = Self::attente_de(panneau);
            let (etat, a_plat) = (self.etat_de(panneau, attente), panneau.a_plat());
            let (numero, note) = (self.numero, note_de(panneau));
            let entetes = (corbeille::entete(panneau), recents::entete(panneau));
            if let Some(vue) = self.vue_mut(cote) {
                vue.montrer_etat(ui, etat, a_plat, entetes);
                montrer_la_note(ui, cote, note);
                vue.attente.armer(reste, move || {
                    agir(numero, move |l| {
                        if let Some(ui) = l.ui.upgrade() {
                            l.montrer_etat(&ui, cote);
                        }
                    });
                });
            }
        }
        self.suivre_le_pont();
        outils::suivre(self, cote);
        if cote != self.nav.actif() {
            return;
        }
        self.marquer_la_page_ouverte(ui);
        self.marquer_l_hote_ouvert(ui);
        self.garder_la_confirmation();
        if self
            .avis
            .as_ref()
            .is_some_and(|avis| !avis.regard.tient_malgre_le_chemin(&self.nav))
        {
            self.oublier_l_avis();
        }
        self.suivre_la_question_de_docker();
        if self.tirage.is_some() {
            return;
        }
        // Ce que les boutons et le menu d'actions peuvent faire suit la sélection.
        self.montrer_actions();
        self.montrer_apercu();
    }

    fn etat_de(&self, panneau: &Panneau, attente: Attente) -> Etat {
        let etat = self.etat_de_la_liste(panneau, attente);
        match panneau.ailleurs() {
            Some(_) => {
                let bouton = panneau.bouton_d_ailleurs();
                let bouton = bouton.map(BoutonDAilleurs::texte).unwrap_or_default();
                if panneau.docker().is_some() {
                    return etat.des_conteneurs(panneau.note_d_ailleurs(), bouton);
                }
                etat.ailleurs(panneau.lu_a(), panneau.note_d_ailleurs(), bouton)
            }
            None => match panneau.gardee() {
                Some(gardee) => etat.muet(gardee.lu_a),
                None => etat,
            },
        }
    }

    fn etat_de_la_liste(&self, panneau: &Panneau, attente: Attente) -> Etat {
        let lettre = panneau.dossier().and_then(lettre_du_chemin);
        let libre = match panneau.place_d_ailleurs() {
            Some(place) => Some(format::libre_lisible(place.libre)),
            None => lettre.and_then(|l| self.barre.libre(l)),
        };
        let contenu = panneau.contenu();
        let (montres, total) = (contenu.entrees().len(), panneau.total_du_dossier());
        // Un lieu distant dont rien n'est lu dit pourquoi à la place de sa liste.
        let lisible = panneau.erreur_montree().is_none() && panneau.message_d_ailleurs().is_none();
        let choisis = contenu.selection.bilan();
        let etat = Etat::new(choisis, montres, total, lisible, libre);
        if !panneau.a_plat() || panneau.en_partout() {
            let Some(resultats) = panneau.resultats().filter(|r| r.actifs()) else {
                return etat;
            };
            let etat = etat.trouves(montres, total, resultats.restants(), attente);
            let etat = match resultats.parcouru() {
                Some(bilan) => etat.parcouru(montres, bilan),
                None => etat,
            };
            return etat.situe(panneau.dossier_du_resultat_choisi(), choisis.1);
        }
        let bilan = panneau.bilan_a_plat();
        let dehors = bilan.map_or_else(HorsDeLaVueAPlat::default, |bilan| HorsDeLaVueAPlat {
            illisibles: bilan.illisibles,
            limite: bilan.limite_atteinte.then(limite_a_plat),
        });
        etat.a_plat(montres, total, dehors, panneau.lit_encore())
    }

    /// Les onglets du panneau de ce côté, et le titre de la fenêtre s'il est l'actif.
    pub(super) fn montrer_onglets(&self, ui: &FenetrePrincipale, cote: Cote) {
        if let (Some(vue), Some(rangee)) = (self.vue(cote), self.nav.rangee(cote)) {
            vue.montrer_onglets(ui, rangee);
        }
        if cote == self.nav.actif() {
            self.montrer_titre(ui);
        }
        self.suivre_la_session();
    }

    /// Le titre de la fenêtre : le dossier du panneau actif.
    pub(super) fn montrer_titre(&self, ui: &FenetrePrincipale) {
        let nom = self.nav.panneau().titre();
        ui.set_titre_fenetre(format!("{nom} — Récif").into());
    }

    pub(super) fn montrer_adresse(&self, ui: &FenetrePrincipale, cote: Cote) {
        if let (Some(vue), Some(rangee)) = (self.vue(cote), self.nav.rangee(cote)) {
            vue.montrer_adresse(ui, rangee, self.appels[cote.rang()]);
        }
    }

    pub(super) fn montrer_segments(&mut self, cote: Cote) {
        if let (Some(vue), Some(rangee)) = (&mut self.vues[cote.rang()], self.nav.rangee(cote)) {
            vue.montrer_segments(rangee);
        }
    }

    pub(super) fn montrer_menu(&self, ui: &FenetrePrincipale) {
        let Some(menu) = self.nav.menu() else {
            ui.set_menu_ouvert(false);
            poser(&self.modele_menu, Vec::new());
            poser(&self.modele_noms_larges, Vec::new());
            return;
        };
        let racine = famille_de_la_racine(self.nav.segments());
        let (lignes, message) = match &menu.destinations {
            None => (Vec::new(), "Lecture…".to_owned()),
            Some(Err(e)) => (Vec::new(), e.clone()),
            Some(Ok(d)) if d.is_empty() => (Vec::new(), "Aucun sous-dossier".to_owned()),
            Some(Ok(d)) => (
                d.iter()
                    .map(|d| ligne_menu(menu, d, self.nav.segments(), racine))
                    .collect(),
                String::new(),
            ),
        };
        let ici = lignes.iter().position(|l: &LigneMenu| l.ici);
        let noms = lignes.iter().map(|l| l.nom.as_str());
        let larges = noms_les_plus_longs(noms, NOMS_MESURES);
        poser(
            &self.modele_noms_larges,
            larges.into_iter().map(SharedString::from).collect(),
        );
        poser(&self.modele_menu, lignes);
        ui.set_menu_message(message.into());
        ui.set_menu_ici(ici.map_or(-1, |i| i as i32));
        ui.set_menu_x(self.nav.menu_x());
        ui.set_menu_segment(match menu.ancre {
            Ancre::Fleche(i) => i as i32,
            Ancre::Plis => -1,
        });
        ui.set_menu_plis(menu.ancre == Ancre::Plis);
        ui.set_menu_ouvert(true);
    }
}

fn ligne_menu(
    menu: &Menu,
    destination: &Destination,
    segments: &[Destination],
    racine: Famille,
) -> LigneMenu {
    let disque = menu.ancre == Ancre::Plis && segments.first() == Some(destination);
    LigneMenu {
        nom: destination.nom.as_str().into(),
        ici: menu.est_ici(&destination.lieu),
        disque,
        signe: signe_de_la_racine(&destination.lieu, disque),
        famille: if disque { racine } else { Famille::Dossier },
    }
}

/// Les `n` noms aux plus de caractères : à peu de frais, ceux dont l'un est le plus large à
/// l'écran.
fn noms_les_plus_longs<'a>(noms: impl Iterator<Item = &'a str>, n: usize) -> Vec<&'a str> {
    let mut noms: Vec<&str> = noms.collect();
    noms.sort_by_key(|nom| std::cmp::Reverse(nom.chars().count()));
    noms.truncate(n);
    noms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_les_plus_longs_pour_mesurer_le_menu() {
        let noms = ["a", "Téléchargements", "bb", "Images", "ccc"];
        assert_eq!(
            noms_les_plus_longs(noms.iter().copied(), 2),
            ["Téléchargements", "Images"]
        );
        assert_eq!(noms_les_plus_longs(["x"].into_iter(), 8), ["x"]);
        assert!(noms_les_plus_longs(std::iter::empty(), 8).is_empty());
    }
}
