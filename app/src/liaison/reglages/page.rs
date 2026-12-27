//! La page ouverte : la ligne où est le clavier, ce qui s'y écrit, et ce que fait chaque touche. Elle suit une ligne par
//! sa clé, pas par son rang : un favori qui monte garde le clavier.

use std::rc::Rc;

use recif_core::raccourcis::{Commande, Portee};
use recif_sys::clavier::touche_du_signe;
use recif_ui::{FrappeDeReglages, LigneDeReglage, ReglagesUi, ZoneDeReglages};
use slint::platform::Key;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::lignes::{Endroit, endroits, est_en_liste};
use super::raccourcis::Attendue;
use super::{Acte, RETENUE, Rubrique, Suite, avis, barre};
use crate::choix;
use crate::liaison::Liaison;
use crate::liaison::boites::outil::BoiteDOutil;
use crate::raccourcis;
use crate::reglages::cibles::{Cible, Retire};

/// Ce que « Page suivante » saute.
const LIGNES_D_UNE_PAGE: usize = 8;

/// Ce qui s'écrit dans la ligne visée.
enum Saisie {
    /// Un nouveau nom, dans un champ que Slint tient (`ReglagesUi.saisie`).
    Nom,
    /// La touche voulue.
    Touche(Attendue),
}

pub(super) struct PageDeReglages {
    rubrique: Rubrique,
    zone: ZoneDeReglages,
    /// La ligne visée, et le rang qu'elle avait la dernière fois : si elle part, le clavier va à sa voisine.
    cle: SharedString,
    /// Le favori de cette ligne : sa clé change avec le nom de son dossier.
    favori: Option<Cible>,
    rang: usize,
    geste: usize,
    /// Le clavier a servi en dernier : son anneau se voit.
    au_clavier: bool,
    /// La liste de la ligne visée est ouverte, sur cette valeur.
    liste: Option<usize>,
    saisie: Option<Saisie>,
    /// La touche qui a fini la saisie est peut-être encore tenue : ce qui se répète n'est à personne.
    tenue: bool,
    frappes: i32,
    lignes: Rc<VecModel<LigneDeReglage>>,
    /// Les favoris retirés d'ici depuis que la page est ouverte, le dernier au bout (R2919).
    retires: Vec<Retire>,
}

/// Où était la page qu'une autre boîte a remplacée.
pub(in crate::liaison) struct Reprise {
    rubrique: Rubrique,
    cle: SharedString,
    favori: Option<Cible>,
    geste: usize,
    au_clavier: bool,
    retires: Vec<Retire>,
}

impl PageDeReglages {
    pub(super) fn neuve(liaison: &Liaison) -> Self {
        let mut page = Self {
            rubrique: RETENUE.get().unwrap_or(Rubrique::General),
            zone: ZoneDeReglages::Rubriques,
            cle: SharedString::default(),
            favori: None,
            rang: 0,
            geste: 0,
            au_clavier: false,
            liste: None,
            saisie: None,
            tenue: false,
            frappes: 0,
            lignes: Rc::default(),
            retires: Vec::new(),
        };
        page.poser(page.contenu(liaison));
        page.revenir_au_debut();
        page
    }

    /// Celle qu'on avait laissée, à sa ligne.
    pub(super) fn reprise(liaison: &Liaison, ou: Reprise) -> Self {
        let mut page = Self::neuve(liaison);
        page.retires = ou.retires;
        if page.rubrique == ou.rubrique {
            page.zone = ZoneDeReglages::Contenu;
            page.cle = ou.cle;
            page.favori = ou.favori;
            page.suivre_le_favori();
            page.poser(page.contenu(liaison));
            page.geste = ou.geste;
            page.au_clavier = ou.au_clavier;
            page.retrouver_la_ligne();
        }
        page
    }

    fn reprendre_ici(&self) -> Reprise {
        Reprise {
            rubrique: self.rubrique,
            cle: self.cle.clone(),
            favori: self.favori.clone(),
            geste: self.geste,
            au_clavier: self.au_clavier,
            retires: self.retires.clone(),
        }
    }

    // ---- Ce qu'elle montre ----

    fn contenu(&self, liaison: &Liaison) -> Vec<LigneDeReglage> {
        let mut lignes = Vec::from_iter(avis::avis());
        lignes.extend(self.rubrique.lignes(liaison));
        if self.rubrique == Rubrique::Barre
            && let Some((retire, place)) = self.a_remettre()
        {
            barre::offrir_de_remettre(&mut lignes, &retire.nom(), place);
        }
        for ligne in &mut lignes {
            ligne.en_liste = est_en_liste(ligne);
            if ligne.cle != self.cle {
                continue;
            }
            match &self.saisie {
                Some(Saisie::Nom) => ligne.nomme = true,
                Some(Saisie::Touche(attendue)) => attendue.montrer(ligne),
                None => {}
            }
        }
        lignes
    }

    /// Ne remplace que les lignes qui ont changé : les autres gardent leur survol et leur anneau.
    fn poser(&self, neuves: Vec<LigneDeReglage>) {
        while self.lignes.row_count() > neuves.len() {
            self.lignes.remove(self.lignes.row_count() - 1);
        }
        for (rang, mut neuve) in neuves.into_iter().enumerate() {
            let Some(avant) = self.lignes.row_data(rang) else {
                self.lignes.push(neuve);
                continue;
            };
            if neuve.valeurs.iter().eq(avant.valeurs.iter()) {
                neuve.valeurs = avant.valeurs.clone();
            }
            if neuve.gestes.iter().eq(avant.gestes.iter()) {
                neuve.gestes = avant.gestes.clone();
            }
            if neuve.chemin.iter().eq(avant.chemin.iter()) {
                neuve.chemin = avant.chemin.clone();
            }
            if neuve != avant {
                self.lignes.set_row_data(rang, neuve);
            }
        }
    }

    pub(super) fn montrer(&mut self, liaison: &Liaison) {
        let Some(ui) = liaison.ui.upgrade() else {
            return;
        };
        self.suivre_le_favori();
        self.poser(self.contenu(liaison));
        self.retrouver_la_ligne();
        let reglages = ui.global::<ReglagesUi>();
        let toutes = Rubrique::TOUTES;
        if reglages.get_rubriques().row_count() != toutes.len() {
            let rubriques: Vec<_> = toutes.iter().map(|r| r.ui()).collect();
            reglages.set_rubriques(ModelRc::new(VecModel::from(rubriques)));
        }
        let rubrique = toutes.iter().position(|r| *r == self.rubrique);
        reglages.set_rubrique(rubrique.unwrap_or_default() as i32);
        reglages.set_lignes(ModelRc::from(self.lignes.clone()));
        let du_registre = matches!(self.rubrique, Rubrique::Assistants | Rubrique::Windows);
        reglages.set_message(choix::message(du_registre).into());
        reglages.set_zone(self.zone);
        reglages.set_rang(self.rang as i32);
        reglages.set_geste(self.geste as i32);
        reglages.set_au_clavier(self.au_clavier);
        reglages.set_curseur(self.liste.unwrap_or_default() as i32);
        reglages.set_liste(self.liste.map_or(-1, |_| self.rang as i32));
        reglages.set_nomme(matches!(self.saisie, Some(Saisie::Nom)));
        reglages.set_frappes(self.frappes);
    }

    // ---- La ligne visée ----

    fn ligne(&self) -> Option<LigneDeReglage> {
        self.lignes.row_data(self.rang)
    }

    fn viser(&mut self, rang: usize, geste: usize) {
        self.rang = rang;
        self.geste = geste;
        self.viser_la_cle(self.ligne().unwrap_or_default().cle);
    }

    fn viser_la_cle(&mut self, cle: SharedString) {
        self.favori = barre::favori_de(&cle).map(Cible::sur);
        self.cle = cle;
    }

    /// Le dossier du favori visé a pu changer de nom, et sa clé avec.
    fn suivre_le_favori(&mut self) {
        if let Some(favori) = &self.favori {
            self.cle = barre::cle_de(&favori.vise());
        }
    }

    /// Le dernier favori retiré d'ici qui n'est pas revenu autrement, et où il se remettrait.
    fn a_remettre(&self) -> Option<(&Retire, usize)> {
        (self.retires.iter().rev()).find_map(|retire| Some((retire, retire.place()?)))
    }

    fn remettre(&mut self) {
        // Ceux d'après sont déjà revenus.
        while let Some(retire) = self.retires.pop() {
            if let Some(place) = retire.place() {
                retire.remettre();
                self.viser_la_cle(barre::cle_du_rang(place).unwrap_or_default());
                return;
            }
        }
    }

    /// Les lignes ont changé : la visée a pu bouger ou partir, et perdre un geste.
    fn retrouver_la_ligne(&mut self) {
        let Some(rang) = self.lignes.iter().position(|l| l.cle == self.cle) else {
            self.liste = None;
            self.saisie = None;
            self.viser_une_voisine();
            return;
        };
        self.rang = rang;
        let ligne = self.ligne().unwrap_or_default();
        self.geste = self.geste.min(endroits(&ligne).len().saturating_sub(1));
        let valeurs = ligne.valeurs.row_count();
        let curseur = |c: usize| c.min(valeurs.saturating_sub(1));
        self.liste = self.liste.filter(|_| ligne.en_liste).map(curseur);
    }

    /// La ligne d'après qui se joint, ou celle d'avant.
    fn viser_une_voisine(&mut self) {
        let ou = self.rang.min(self.lignes.row_count());
        let apres = ou..self.lignes.row_count();
        let voisine = apres.chain((0..ou).rev()).find(|r| self.se_joint(*r));
        self.viser(voisine.unwrap_or_default(), 0);
    }

    fn se_joint(&self, rang: usize) -> bool {
        (self.lignes.row_data(rang)).is_some_and(|ligne| !endroits(&ligne).is_empty())
    }

    fn revenir_au_debut(&mut self) {
        self.rang = 0;
        self.viser_une_voisine();
    }

    /// La ligne suivante dans ce sens (1 ou -1), sans sortir de la page.
    fn passer_a(&mut self, sens: isize) {
        let mut rang = self.rang;
        while let Some(suivant) = rang.checked_add_signed(sens) {
            if suivant >= self.lignes.row_count() {
                return;
            }
            rang = suivant;
            if self.se_joint(rang) {
                return self.viser(rang, 0);
            }
        }
    }

    // ---- Les gestes ----

    pub(super) fn aller(&mut self, liaison: &mut Liaison, rubrique: Rubrique) {
        self.finir_la_saisie(liaison);
        self.zone = ZoneDeReglages::Rubriques;
        self.au_clavier = false;
        self.liste = None;
        if self.rubrique != rubrique {
            RETENUE.set(Some(rubrique));
            self.rubrique = rubrique;
            self.lignes.clear();
            self.poser(self.contenu(liaison));
            self.revenir_au_debut();
        }
    }

    fn changer_de_rubrique(&mut self, liaison: &mut Liaison, sens: isize) {
        let toutes = Rubrique::TOUTES;
        let rang = toutes.iter().position(|r| *r == self.rubrique);
        let voulue = rang.and_then(|rang| rang.checked_add_signed(sens));
        if let Some(rubrique) = voulue.and_then(|rang| toutes.get(rang)) {
            self.aller(liaison, *rubrique);
        }
    }

    /// Un clic sur cette ligne : le clavier repartira d'elle.
    pub(super) fn cliquer(&mut self, liaison: &mut Liaison, rang: usize, acte: Acte) {
        // Le geste d'une ligne qui attend une touche : celle qui est à une autre commande.
        if let (Acte::Faire(_), Some(Saisie::Touche(attendue))) = (acte, &mut self.saisie)
            && rang == self.rang
        {
            if attendue.prendre_quand_meme() {
                self.saisie = None;
            }
            return;
        }
        let Some(cible) = self.viser_au_clic(liaison, rang) else {
            return;
        };
        let voulu = match acte {
            Acte::Choisir => Endroit::Entiere,
            Acte::Prendre(_) if cible.en_liste => Endroit::Liste,
            Acte::Prendre(_) => Endroit::Valeurs,
            Acte::Faire(geste) => Endroit::Geste(geste),
            Acte::Remettre => Endroit::Remise,
        };
        let geste = endroits(&cible).iter().position(|e| *e == voulu);
        self.geste = geste.unwrap_or_default();
        self.agir(liaison, acte);
    }

    pub(super) fn ouvrir_la_liste_au_clic(&mut self, liaison: &mut Liaison, rang: usize) {
        if self.viser_au_clic(liaison, rang).is_some() {
            self.ouvrir_la_liste();
        }
    }

    fn viser_au_clic(&mut self, liaison: &mut Liaison, rang: usize) -> Option<LigneDeReglage> {
        // Ce qui s'écrivait se valide d'abord, et peut déplacer la ligne.
        let cle = self.lignes.row_data(rang)?.cle;
        self.finir_la_saisie(liaison);
        self.poser(self.contenu(liaison));
        let rang = self.lignes.iter().position(|ligne| ligne.cle == cle)?;
        self.zone = ZoneDeReglages::Contenu;
        self.au_clavier = false;
        self.liste = None;
        self.viser(rang, 0);
        self.ligne()
    }

    fn ouvrir_la_liste(&mut self) {
        let ligne = self.ligne().filter(|ligne| ligne.en_liste && !ligne.fige);
        self.liste = ligne.map(|ligne| ligne.choisie as usize);
    }

    pub(super) fn fermer_la_liste(&mut self) {
        self.liste = None;
    }

    /// Fait `acte` à la ligne visée, si elle le permet.
    fn agir(&mut self, liaison: &mut Liaison, acte: Acte) {
        self.liste = None;
        let Some(ligne) = self.ligne().filter(|ligne| !ligne.fige) else {
            return;
        };
        let possible = match acte {
            Acte::Choisir => endroits(&ligne).contains(&Endroit::Entiere),
            Acte::Prendre(valeur) => {
                valeur < ligne.valeurs.row_count() && valeur != ligne.choisie as usize
            }
            Acte::Faire(geste) => {
                let geste = ligne.gestes.row_data(geste);
                geste.is_some_and(|geste| geste.refus.is_empty())
            }
            Acte::Remettre => ligne.change,
        };
        if !possible {
            return;
        }
        choix::oublier_le_message();
        let suite = match ligne.cle.as_str() {
            avis::CLE => {
                avis::agir(liaison, acte);
                Suite::Rien
            }
            barre::RETIRE => {
                self.remettre();
                Suite::Rien
            }
            cle => self.rubrique.agir(liaison, cle, acte),
        };
        self.saisie = match suite {
            Suite::Rien => None,
            Suite::Viser(cle) => {
                self.viser_la_cle(cle);
                None
            }
            Suite::Retire(retire, voisine) => {
                self.retires.push(retire);
                self.viser_la_cle(voisine);
                self.geste = 0;
                None
            }
            Suite::Nommer(nom) => {
                if let Some(ui) = liaison.ui.upgrade() {
                    ui.global::<ReglagesUi>().set_saisie(nom.into());
                }
                Some(Saisie::Nom)
            }
            Suite::Toucher(attendue) => Some(Saisie::Touche(attendue)),
        };
    }

    /// Le nom qui s'écrivait vaut ; la touche attendue ne l'est plus.
    fn finir_la_saisie(&mut self, liaison: &mut Liaison) {
        if let Some(Saisie::Nom) = self.saisie.take()
            && let Some(ui) = liaison.ui.upgrade()
        {
            let nom = ui.global::<ReglagesUi>().get_saisie();
            self.rubrique.nommer(liaison, &self.cle, nom.trim());
        }
    }

    // ---- Les touches ----

    /// ← ou → sur la ligne visée.
    fn de_cote(&mut self, liaison: &mut Liaison, sens: isize) {
        let Some(ligne) = self.ligne() else {
            return;
        };
        if ligne.sorte == recif_ui::SorteDeLigne::Choix {
            let voulue = (ligne.choisie as usize).checked_add_signed(sens);
            if let Some(valeur) = voulue {
                self.agir(liaison, Acte::Prendre(valeur));
            }
        } else if let Some(geste) = self.geste.checked_add_signed(sens)
            && geste < endroits(&ligne).len()
        {
            self.geste = geste;
        }
    }

    /// Espace ou Entrée sur la ligne visée.
    fn valider(&mut self, liaison: &mut Liaison) {
        let Some(ligne) = self.ligne() else {
            return;
        };
        match endroits(&ligne).get(self.geste) {
            Some(Endroit::Entiere) => self.agir(liaison, Acte::Choisir),
            Some(Endroit::Geste(geste)) => self.agir(liaison, Acte::Faire(*geste)),
            Some(Endroit::Liste) => self.ouvrir_la_liste(),
            Some(Endroit::Remise) => self.agir(liaison, Acte::Remettre),
            // La suivante, et la première après la dernière.
            Some(Endroit::Valeurs) => {
                let suivante = (ligne.choisie as usize + 1) % ligne.valeurs.row_count().max(1);
                self.agir(liaison, Acte::Prendre(suivante));
            }
            None => {}
        }
    }

    /// Une touche pendant que la liste est ouverte.
    fn touche_de_la_liste(&mut self, liaison: &mut Liaison, curseur: usize, touche: Key) {
        let nombre = self.ligne().map_or(0, |ligne| ligne.valeurs.row_count());
        let dernier = nombre.saturating_sub(1);
        self.liste = match touche {
            Key::UpArrow => Some(curseur.saturating_sub(1)),
            Key::DownArrow => Some((curseur + 1).min(dernier)),
            Key::PageUp => Some(curseur.saturating_sub(LIGNES_D_UNE_PAGE)),
            Key::PageDown => Some((curseur + LIGNES_D_UNE_PAGE).min(dernier)),
            Key::Home => Some(0),
            Key::End => Some(dernier),
            Key::Return | Key::Space => return self.agir(liaison, Acte::Prendre(curseur)),
            Key::Escape | Key::Tab | Key::Backtab => None,
            _ => Some(curseur),
        };
    }

    fn touche_de_la_page(&mut self, liaison: &mut Liaison, touche: Key) {
        use ZoneDeReglages::{Contenu, Fermer, Rubriques};
        match (self.zone, touche) {
            (Rubriques, Key::Tab | Key::RightArrow | Key::Return | Key::Space)
            | (Fermer, Key::Backtab) => self.zone = Contenu,
            (Contenu, Key::Tab) | (Rubriques, Key::Backtab) => self.zone = Fermer,
            (Contenu, Key::Backtab) | (Fermer, Key::Tab) => self.zone = Rubriques,
            (Rubriques, Key::UpArrow) => self.changer_de_rubrique(liaison, -1),
            (Rubriques, Key::DownArrow) => self.changer_de_rubrique(liaison, 1),
            (Contenu, Key::UpArrow) => self.passer_a(-1),
            (Contenu, Key::DownArrow) => self.passer_a(1),
            (Contenu, Key::PageUp) => (0..LIGNES_D_UNE_PAGE).for_each(|_| self.passer_a(-1)),
            (Contenu, Key::PageDown) => (0..LIGNES_D_UNE_PAGE).for_each(|_| self.passer_a(1)),
            (Contenu, Key::Home) => self.revenir_au_debut(),
            (Contenu, Key::End) => {
                self.rang = self.lignes.row_count();
                self.viser_une_voisine();
            }
            (Contenu, Key::LeftArrow) => self.de_cote(liaison, -1),
            (Contenu, Key::RightArrow) => self.de_cote(liaison, 1),
            (Contenu, Key::Return | Key::Space) => self.valider(liaison),
            (Contenu, Key::Delete) => self.agir(liaison, Acte::Remettre),
            _ => {}
        }
    }

    /// Une touche pendant qu'un nom s'écrit, que son champ n'a pas gardée.
    fn touche_du_nom(&mut self, liaison: &mut Liaison, touche: Option<Key>) {
        match touche {
            Some(Key::Escape) => self.saisie = None,
            Some(Key::Return) => self.finir_la_saisie(liaison),
            Some(cle @ (Key::Tab | Key::Backtab | Key::UpArrow | Key::DownArrow)) => {
                self.finir_la_saisie(liaison);
                self.poser(self.contenu(liaison));
                self.touche_de_la_page(liaison, cle);
            }
            _ => {}
        }
    }

    /// Une touche pressée ou relâchée, si la ligne en attend une.
    fn toucher(&mut self, frappe: &FrappeDeReglages, relachee: bool) {
        if let Some(Saisie::Touche(attendue)) = &mut self.saisie
            && attendue.frapper(frappe, relachee)
        {
            self.saisie = None;
            self.tenue = true;
        }
    }

    /// Une touche, qu'elle prend toujours. Faux : elle se ferme.
    pub(super) fn frapper(&mut self, liaison: &mut Liaison, frappe: &FrappeDeReglages) -> bool {
        let mut connues = TOUCHES.into_iter();
        let connue = connues.find(|&cle| frappe.texte == SharedString::from(cle));
        // Une touche pressée : la précédente ne se répète plus.
        self.tenue &= frappe.repetee;
        // Tenue, une touche ne fait que défiler : le reste ne se fait qu'une fois.
        let connue =
            connue.filter(|cle| !frappe.repetee || (!self.tenue && SE_REPETENT.contains(cle)));
        match self.saisie {
            Some(Saisie::Touche(_)) => {
                self.toucher(frappe, false);
                self.au_clavier = true;
                // Un refus agrandit la ligne : elle se remontre.
                self.frappes = self.frappes.wrapping_add(1);
                self.montrer(liaison);
                return true;
            }
            Some(Saisie::Nom) => {
                self.touche_du_nom(liaison, connue);
                self.au_clavier = true;
                self.montrer(liaison);
                return true;
            }
            None => {}
        }
        if ouvre_la_page(frappe) {
            // Elle la ferme comme elle l'a ouverte ; encore tenue, elle ne fait rien.
            return frappe.repetee;
        }
        if frappe.ctrl || frappe.alt || frappe.windows {
            return true;
        }
        let Some(cle) = connue else {
            return true;
        };
        let ferme = match cle {
            Key::Escape => self.liste.is_none(),
            Key::Return | Key::Space => self.zone == ZoneDeReglages::Fermer,
            _ => false,
        };
        if ferme {
            return false;
        }
        match self.liste {
            Some(curseur) => self.touche_de_la_liste(liaison, curseur, cle),
            None => self.touche_de_la_page(liaison, cle),
        }
        self.au_clavier = true;
        self.frappes = self.frappes.wrapping_add(1);
        self.montrer(liaison);
        true
    }

    pub(super) fn relacher(&mut self, frappe: &FrappeDeReglages) {
        self.toucher(frappe, true);
    }

    /// Le clavier est parti ailleurs : ce qui serait relâché ne se verrait pas.
    pub(super) fn perdre_le_clavier(&mut self) {
        self.tenue = false;
        if let Some(Saisie::Touche(_)) = self.saisie {
            self.saisie = None;
        }
    }
}

/// Vrai pour la touche de la commande « Réglages ».
fn ouvre_la_page(frappe: &FrappeDeReglages) -> bool {
    let touche = raccourcis::Frappe {
        texte: &frappe.texte,
        ctrl: frappe.ctrl,
        maj: frappe.maj,
        alt: frappe.alt,
    };
    let commande = touche.commande(&raccourcis::en_cours(), Portee::Partout, touche_du_signe);
    !frappe.windows && commande == Some(Commande::Reglages)
}

/// Les touches de la page.
const TOUCHES: [Key; 14] = [
    Key::Tab,
    Key::Backtab,
    Key::Return,
    Key::Space,
    Key::Escape,
    Key::UpArrow,
    Key::DownArrow,
    Key::LeftArrow,
    Key::RightArrow,
    Key::PageUp,
    Key::PageDown,
    Key::Home,
    Key::End,
    Key::Delete,
];

/// Celles qui se répètent, tenues.
const SE_REPETENT: [Key; 6] = [
    Key::UpArrow,
    Key::DownArrow,
    Key::LeftArrow,
    Key::RightArrow,
    Key::PageUp,
    Key::PageDown,
];

impl BoiteDOutil for PageDeReglages {
    fn fermer(mut self: Box<Self>, liaison: &mut Liaison) {
        self.finir_la_saisie(liaison);
        if liaison.boite.is_some() {
            liaison.outils.reglages = Some(self.reprendre_ici());
        }
    }

    fn suivre(&mut self, _: &mut Liaison) -> bool {
        true
    }
}
