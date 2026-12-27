//! Les onglets d'un côté de la fenêtre et sa barre d'adresse (`rangee/adresse.rs`). Une
//! [`Navigation`](super::Navigation) en tient une par panneau ; ce qui vaut pour toute la fenêtre
//! (réglages, poste des ouvriers) lui reste.

pub mod adresse;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use recif_core::chemin::{self, Repli};
use recif_core::distant::Alias;
use recif_core::distant::docker::Parc;
use recif_core::grille::Grille;
use recif_core::groupes::Jour;
use recif_core::historique::Lieu;
use recif_core::noms_suivis::Deplacements;
use recif_core::onglets::Onglets;
use recif_core::selection::Modificateurs;
use recif_sys::liste::ErreurListe;

use super::decrit::{OngletDecrit, RangeeDecrite};
use super::{Effets, Evenement, Poste};
use crate::actions::chantier::HoteChange;
use crate::clavier::{self, Touche};
use crate::ouvriers::{Lecture, Retour, nouvelle_generation};
use crate::panneau::Panneau;
use crate::sous_dossiers::{Destination, Menu, SousDossiers};

/// Un onglet : son panneau, et le numéro qui lui rattache les lectures de ses ouvriers.
pub(super) struct Onglet {
    id: u64,
    panneau: Panneau,
}

impl Onglet {
    pub(super) fn nouveau(lieu: Lieu, poste: &Poste) -> Self {
        let mut onglet = Self::avec(poste, Panneau::new);
        onglet.panneau.aller_a(lieu);
        onglet
    }

    /// Un onglet où est `panneau`. S'il n'a encore joint personne, celui-ci non plus (R2223).
    pub(super) fn au_meme_endroit(panneau: &Panneau, poste: &Poste) -> Self {
        let lieu = panneau.lieu();
        if panneau.ailleurs().is_none() || panneau.est_voulu_ailleurs() {
            return Self::nouveau(lieu, poste);
        }
        let mut onglet = Self::endormi(&OngletDecrit::pas_connecte(lieu), poste);
        onglet.panneau.reveiller();
        onglet
    }

    /// [`Self::nouveau`] sur ce dossier.
    pub(super) fn sur(dossier: &Path, poste: &Poste) -> Self {
        Self::nouveau(Lieu::sur(dossier.to_path_buf()), poste)
    }

    /// L'onglet décrit : il dort, et se lira quand il se montrera.
    pub(super) fn endormi(decrit: &OngletDecrit, poste: &Poste) -> Self {
        Self::avec(poste, |retour| Panneau::endormi(retour, decrit))
    }

    /// Un numéro neuf, et le panneau que fait `panneau` avec par où rapportent ses ouvriers.
    fn avec(poste: &Poste, panneau: impl FnOnce(Retour<Lecture>) -> Panneau) -> Self {
        let id = nouvelle_generation();
        let poste = poste.clone();
        let retour: Retour<Lecture> = Arc::new(move |lecture| {
            poste(Evenement::Lecture {
                onglet: id,
                lecture,
            });
        });
        Self {
            id,
            panneau: panneau(retour),
        }
    }
}

/// Les onglets d'un côté, et la barre d'adresse de celui qui est montré.
pub struct Rangee {
    onglets: Onglets<Onglet>,
    /// Le texte de départ de la saisie d'un chemin, quand elle est ouverte.
    saisie: Option<String>,
    menu: Option<Menu>,
    /// La génération du menu ouvert (0 : aucun), partagée avec l'ouvrier qui le lit.
    menu_courant: Arc<AtomicU64>,
    /// Le bord gauche du menu, dans la fenêtre.
    menu_x: f32,
    /// Les segments du chemin montré, leurs largeurs naturelles (mesurées par Slint), la place
    /// du chemin et le dernier repli calculé.
    segments: Vec<Destination>,
    largeurs: Vec<Option<f32>>,
    place: Option<f32>,
    repli: Option<Repli>,
    /// Change avec les segments : la liaison sait qu'ils sont à recréer, donc à remesurer.
    version_chemin: u64,
}

impl Rangee {
    /// Une rangée d'un seul onglet, montré.
    pub(super) fn nouvelle(premier: Onglet) -> Self {
        let mut rangee = Self {
            onglets: Onglets::new(premier),
            saisie: None,
            menu: None,
            menu_courant: Arc::default(),
            menu_x: 0.0,
            segments: Vec::new(),
            largeurs: Vec::new(),
            place: None,
            repli: None,
            version_chemin: 0,
        };
        rangee.suivre_chemin();
        rangee
    }

    /// La rangée décrite, ses onglets endormis ; ceux qui n'ont aucun dossier n'y sont pas. `None`
    /// si aucun n'en a.
    pub(super) fn decrite(decrite: &RangeeDecrite, poste: &Poste) -> Option<Self> {
        let mut rangee: Option<Self> = None;
        let mut actif = 0;
        for (i, decrit) in decrite.onglets.iter().enumerate() {
            if decrit.pas.is_empty() {
                continue;
            }
            let onglet = Onglet::endormi(decrit, poste);
            match &mut rangee {
                Some(rangee) => rangee.onglets.ouvrir(onglet),
                None => rangee = Some(Self::nouvelle(onglet)),
            }
            if i < decrite.actif {
                actif += 1;
            }
        }
        let mut rangee = rangee?;
        rangee
            .onglets
            .activer(actif.min(rangee.onglets.nombre() - 1));
        rangee.suivre_chemin();
        Some(rangee)
    }

    // ---- Ce que la liaison montre ----

    /// Le panneau de l'onglet montré.
    pub fn panneau(&self) -> &Panneau {
        &self.onglets.courant().panneau
    }

    pub fn panneau_mut(&mut self) -> &mut Panneau {
        &mut self.onglets.courant_mut().panneau
    }

    /// Les panneaux de tous les onglets, dans l'ordre.
    pub fn panneaux(&self) -> impl Iterator<Item = &Panneau> {
        self.onglets.iter().map(|o| &o.panneau)
    }

    pub(super) fn panneaux_mut(&mut self) -> impl Iterator<Item = &mut Panneau> {
        self.onglets.iter_mut().map(|o| &mut o.panneau)
    }

    /// L'onglet de rang `i`, tel qu'il se rouvrira.
    pub fn decrire_l_onglet(&self, i: usize) -> Option<OngletDecrit> {
        self.panneaux().nth(i).map(Panneau::decrire)
    }

    pub fn onglet_actif(&self) -> usize {
        self.onglets.actif()
    }

    /// Le numéro de l'onglet montré : il change quand un autre onglet se montre.
    pub fn numero_onglet(&self) -> u64 {
        self.onglets.courant().id
    }

    /// Le numéro de l'onglet de rang `i`.
    pub fn numero_de(&self, i: usize) -> Option<u64> {
        self.onglets.iter().nth(i).map(|o| o.id)
    }

    /// Le rang de l'onglet de numéro `onglet`, s'il est de cette rangée.
    pub fn rang_de(&self, onglet: u64) -> Option<usize> {
        self.onglets.iter().position(|o| o.id == onglet)
    }

    // ---- Les réponses des ouvriers ----

    /// Une lecture de l'onglet de numéro `onglet`, et ce qu'elle a changé ; `None` s'il n'est pas
    /// de cette rangée (la lecture est alors perdue pour elle).
    pub(super) fn recevoir_lecture(&mut self, onglet: u64, lecture: Lecture) -> Option<Effets> {
        let actif = self.onglets.courant().id == onglet;
        let o = self.onglets.iter_mut().find(|o| o.id == onglet)?;
        if let Lecture::RelireAPlat { generation } = lecture
            && !actif
        {
            o.panneau.relire_au_retour(generation);
            return Some(Effets::default());
        }
        let vraie_casse = matches!(lecture, Lecture::Emplacement { .. });
        let avant = o.panneau.lieu();
        let change = o.panneau.recevoir(lecture);
        // Une réponse peut changer l'emplacement : sa vraie casse, ou le dossier
        // renommé ou déplacé (R229). Le chemin suit.
        let deplace = o.panneau.lieu() != avant;
        // Pris même pour un onglet caché : le montrer relira l'espace de toute façon.
        let salve = o.panneau.prendre_salve();
        let mut menu = false;
        if deplace && actif {
            let segments_changes = self.suivre_chemin();
            // Le dossier a bougé : le menu du chemin montrait l'ancien, il se ferme. La
            // vraie casse d'un chemin tapé, elle, ne change que l'écriture du même
            // dossier : un menu ouvert pendant sa lecture montre les bons dossiers, il
            // reste.
            if segments_changes && !vraie_casse && self.menu.is_some() {
                self.poser_menu(None);
                menu = true;
            }
        }
        Some(Effets {
            chemin: deplace,
            liste: change && actif,
            menu,
            surveillance: actif && salve,
            // Son côté, la navigation le sait.
            ..Effets::default()
        })
    }

    /// Les sous-dossiers d'un menu : vrai si c'est celui qui est ouvert.
    pub(super) fn recevoir_menu(&mut self, reponse: SousDossiers) -> bool {
        self.menu.as_mut().is_some_and(|m| m.recevoir(reponse))
    }

    // ---- Les onglets ----

    /// Ajoute `onglet` au bout de la rangée, et le montre.
    pub(super) fn ouvrir(&mut self, onglet: Onglet) {
        self.onglets.ouvrir(onglet);
        self.onglet_change();
    }

    /// Pose `onglet` au rang `rang`, ou au bout s'il est au-delà, et le montre.
    pub(super) fn inserer(&mut self, rang: usize, onglet: Onglet) {
        self.onglets.inserer(rang, onglet);
        self.onglet_change();
    }

    /// L'onglet de rang `de` va au rang `vers`. Celui qui se montre reste le même, tel quel.
    pub(super) fn deplacer(&mut self, de: usize, vers: usize) {
        self.onglets.deplacer(de, vers);
    }

    /// L'onglet de rang `i` s'en va, tel qu'il est ; `None` s'il n'existe pas, ou s'il est le seul.
    pub(super) fn detacher(&mut self, i: usize) -> Option<Onglet> {
        let onglet = self.onglets.fermer(i)?;
        self.onglet_change();
        Some(onglet)
    }

    /// Le panneau disparaît : reste l'onglet qu'il montrait.
    pub(super) fn en_onglet_montre(self) -> Onglet {
        self.onglets.en_courant()
    }

    /// `onglet` prend la place de tous les autres : leurs lectures sont jetées à leur retour.
    pub(super) fn recommencer(&mut self, onglet: Onglet) {
        self.onglets = Onglets::new(onglet);
        self.onglet_change();
    }

    /// Chaque onglet coupe sa surveillance et sa lecture (voir [`Panneau::suspendre`]).
    pub(super) fn suspendre(&mut self) {
        for o in self.onglets.iter_mut() {
            o.panneau.suspendre();
        }
    }

    /// Chaque onglet lâche ses entrées, sa lecture et sa surveillance (voir
    /// [`Panneau::endormir`]).
    pub(super) fn endormir(&mut self) {
        for o in self.onglets.iter_mut() {
            o.panneau.endormir();
        }
    }

    /// L'onglet montré se relit ; les autres dorment jusqu'à ce qu'on les montre
    /// ([`Self::onglet_change`]) : dix onglets ne font pas dix lectures (R658). Son chemin se
    /// remesure.
    pub(super) fn reveiller(&mut self) {
        self.panneau_mut().reveiller();
        self.oublier_les_mesures();
    }

    /// Ferme l'onglet de rang `i` ; vrai pour le dernier, qui reste.
    pub(super) fn fermer_onglet(&mut self, i: usize) -> bool {
        let dernier = self.onglets.nombre() == 1;
        if !dernier {
            self.detacher(i);
        }
        dernier
    }

    pub fn activer_onglet(&mut self, i: usize) {
        self.onglets.activer(i);
        self.onglet_change();
    }

    pub fn onglet_suivant(&mut self) {
        self.onglets.suivant();
        self.onglet_change();
    }

    pub fn onglet_precedent(&mut self) {
        self.onglets.precedent();
        self.onglet_change();
    }

    /// Un autre onglet est montré : la saisie et le menu se ferment, il se réveille s'il dormait
    /// encore (R658), se relit si l'heure en est passée, et fait relire le chemin réel de son dossier (R233).
    fn onglet_change(&mut self) {
        let montre = self.onglets.actif();
        for (i, onglet) in self.onglets.iter_mut().enumerate() {
            onglet.panneau.se_montrer(i == montre);
        }
        let panneau = self.panneau_mut();
        panneau.reveiller();
        panneau.rattraper_la_relecture();
        self.saisie = None;
        self.poser_menu(None);
        self.suivre_chemin();
        self.panneau().verifier_chemin();
    }

    // ---- La navigation ----

    pub fn aller(&mut self, chemin: &Path) {
        self.aller_a(Lieu::sur(chemin.to_path_buf()));
    }

    pub fn aller_a(&mut self, lieu: Lieu) {
        self.panneau_mut().aller_a(lieu);
        self.navigue();
    }

    pub fn precedent(&mut self) {
        if self.panneau_mut().precedent() {
            self.navigue();
        }
    }

    pub fn suivant(&mut self) {
        if self.panneau_mut().suivant() {
            self.navigue();
        }
    }

    pub fn parent(&mut self) {
        if self.panneau_mut().parent() {
            self.navigue();
        }
    }

    /// F5 : relit le dossier montré.
    pub fn actualiser(&mut self) {
        self.panneau_mut().actualiser();
    }

    /// Voir [`Navigation::volumes_changes`](super::Navigation::volumes_changes).
    pub(super) fn volumes_changes(
        &mut self,
        present: &impl Fn(char) -> bool,
        apparus: &[char],
    ) -> bool {
        let actif = self.onglets.courant().id;
        let mut montre = false;
        for o in self.onglets.iter_mut().filter(|o| !o.panneau.dort()) {
            o.panneau.volumes_des_fiches_changes(present, apparus);
            o.panneau.volumes_de_la_corbeille_changes();
            o.panneau.volumes_des_recents_changes(present, apparus);
            let dossier = o.panneau.dossier_de_l_onglet();
            let Some(lettre) = dossier.and_then(chemin::lettre_du_chemin) else {
                continue;
            };
            let introuvable = o.panneau.erreur == Some(ErreurListe::Introuvable);
            let parti = !present(lettre) && !introuvable;
            let illisible = o.panneau.erreur.is_some() || o.panneau.gardee().is_some();
            let revenu = illisible && apparus.contains(&lettre);
            if parti || revenu {
                o.panneau.relire();
                montre |= o.id == actif;
            }
        }
        montre
    }

    /// Voir [`Navigation::relire_l_hote`](super::Navigation::relire_l_hote).
    pub(super) fn relire_l_hote(&mut self, change: &HoteChange) -> bool {
        let actif = self.onglets.courant().id;
        let mut montre = false;
        for o in self.onglets.iter_mut().filter(|o| !o.panneau.dort()) {
            // Un onglet que rien n'a connecté attend toujours son geste (R2223).
            let voulu = o.panneau.est_voulu_ailleurs();
            if voulu
                && o.panneau
                    .lieu_distant()
                    .is_some_and(|lieu| change.concerne(lieu))
            {
                o.panneau.lacher_les_partis(change);
                o.panneau.relire();
                montre |= o.id == actif;
            }
        }
        montre
    }

    /// Voir [`Navigation::chemins_deplaces`](super::Navigation::chemins_deplaces).
    pub(super) fn chemins_deplaces(&mut self, suivis: &Deplacements) -> bool {
        let mut change = false;
        for o in self.onglets.iter_mut() {
            // Leurs noms partent encore du dossier d'avant.
            change |= o.panneau.suivre_parmi_les_resultats(suivis);
            change |= o.panneau.chemins_deplaces(suivis);
        }
        self.verifier_chemins();
        if change && self.suivre_chemin() {
            self.poser_menu(None);
        }
        change
    }

    /// Voir [`Panneau::pages_changees`].
    pub(super) fn pages_changees(&mut self) -> bool {
        let mut change = false;
        for panneau in self.panneaux_mut() {
            change |= panneau.pages_changees();
        }
        if change && self.suivre_chemin() {
            self.poser_menu(None);
        }
        change
    }

    /// Voir [`Panneau::recents_changes`].
    pub(super) fn recents_changes(&mut self) -> bool {
        let mut change = false;
        for panneau in self.panneaux_mut() {
            change |= panneau.recents_changes();
        }
        change
    }

    /// Chaque onglet fait relire le chemin réel de son dossier (R233).
    pub(super) fn verifier_chemins(&self) {
        for panneau in self.panneaux() {
            panneau.verifier_chemin();
        }
    }

    /// Voir [`Panneau::perdre_ces_resultats`] ; vrai si l'onglet montré a changé.
    pub(super) fn perdre_ces_resultats(&mut self, chemins: &[PathBuf]) -> bool {
        let montre = self.onglets.actif();
        let mut change = false;
        for (i, onglet) in self.onglets.iter_mut().enumerate() {
            change |= onglet.panneau.perdre_ces_resultats(chemins) && i == montre;
        }
        change
    }

    /// Les groupes par date de chaque onglet se voient de ce jour ; vrai si ceux de l'onglet montré ont
    /// changé.
    pub(super) fn poser_le_jour(&mut self, jour: Jour) -> bool {
        let montre = self.onglets.actif();
        let mut change = false;
        for (i, onglet) in self.onglets.iter_mut().enumerate() {
            change |= onglet.panneau.poser_le_jour(jour) && i == montre;
        }
        change
    }

    /// Chaque onglet dont le dossier n'est pas réglé prend la vue par défaut ; vrai si l'onglet montré a changé.
    pub(super) fn suivre_la_vue_par_defaut(&mut self) -> bool {
        let montre = self.onglets.actif();
        let mut change = false;
        for (i, onglet) in self.onglets.iter_mut().enumerate() {
            change |= onglet.panneau.suivre_la_vue_par_defaut() && i == montre;
        }
        change
    }

    /// Une action a relu les conteneurs de `alias` : chaque onglet qui les a lus les montre. Vrai si l'un d'eux les avait.
    pub(super) fn recevoir_le_parc(&mut self, alias: &Alias, parc: &Parc) -> bool {
        let mut recu = false;
        for onglet in self.onglets.iter_mut() {
            recu |= onglet.panneau.recevoir_le_parc(alias, parc);
        }
        recu
    }

    /// « Fichiers cachés » a changé : l'onglet montré se relit, les autres le feront quand ils se
    /// montreront ; un lieu distant, montré ou non, ne se relit pas. Le menu du chemin, lu avant, se ferme.
    pub(super) fn suivre_les_caches(&mut self) {
        let montre = self.onglets.actif();
        for (i, onglet) in self.onglets.iter_mut().enumerate() {
            if i == montre || onglet.panneau.ailleurs().is_some() {
                onglet.panneau.suivre_les_caches();
            } else {
                onglet.panneau.endormir();
            }
        }
        self.poser_menu(None);
    }

    /// L'onglet montre un autre dossier : la saisie et le menu se ferment.
    fn navigue(&mut self) {
        self.saisie = None;
        self.poser_menu(None);
        self.suivre_chemin();
    }

    // ---- La liste ----

    /// Un appui sur la ligne `i`, avec Ctrl et Maj.
    pub fn cliquer(&mut self, i: usize, m: Modificateurs) {
        self.panneau_mut()
            .choisir(|selection, entrees| selection.cliquer(entrees, i, m));
    }

    /// Une touche de la liste, dans une vue haute de `hauteur` où `grille` place ses éléments. Rend
    /// le rang du curseur quand il a bougé, pour le faire voir.
    pub fn touche(&mut self, touche: Touche, grille: &Grille, hauteur: f32) -> Option<usize> {
        match touche {
            _ if clavier::sans_effet(touche, grille) => None,
            Touche::Actualiser => {
                self.actualiser();
                None
            }
            // La liaison les mène avant d'arriver ici ; elles ne comptent jamais pour un choix
            // (`Panneau::choisir`) : l'opération lancée par Ctrl+V poserait sinon sa sélection
            // de fin après un choix plus récent qu'elle, qui l'écarterait (R132). Entrée ouvre
            // un élément choisi par la liaison, qui lance un fichier par l'extérieur (R181).
            Touche::Action(_)
            | Touche::MenuContextuel
            | Touche::Ouvrir
            | Touche::EnGrand
            | Touche::Double
            | Touche::Disposition
            | Touche::AutrePanneau
            | Touche::Vue(_)
            | Touche::Ecrire(_)
            | Touche::FermerRecherche => None,
            _ => {
                let p = self.panneau_mut();
                p.choisir(|selection, entrees| {
                    clavier::choisir(touche, selection, entrees, grille, hauteur)
                });
                p.contenu().curseur()
            }
        }
    }

    /// Double-clic, Entrée ou « Ouvrir » sur la ligne `i` : un dossier s'ouvre dans l'onglet.
    /// Rend le fichier à ouvrir avec son appli : la liaison le lance par l'extérieur, qui sait à
    /// quelle fenêtre dire un échec (R181).
    pub fn ouvrir_element(&mut self, i: usize) -> Option<PathBuf> {
        let p = self.panneau();
        let (nom, est_dossier) = p
            .contenu()
            .entrees()
            .get(i)
            .map(|e| (e.nom.clone(), e.est_dossier))?;
        let chemin = p.chemin_de(&nom)?;
        if est_dossier {
            self.aller(&chemin);
            return None;
        }
        Some(chemin)
    }
}
