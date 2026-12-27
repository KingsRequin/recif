//! La fenêtre vue par le dépôt : les zones que Slint annonce, la carte des cibles, ce que vise
//! un point, et l'aspect de la cible (dessin E).

use std::path::PathBuf;

use recif_core::chrome::RectLogique;
use recif_core::depot::{
    CarteDesCibles, CarteDuPanneau, Cible, Defilement, EffetsDepot, defilement_au_point,
    defilement_suivant, est_dans,
};
use recif_core::disposition::Cote;
use recif_core::distant::LieuDistant;
use recif_core::historique::Lieu;
use recif_core::raccourcis::Commande;
use recif_ui::{CibleUi, FenetrePrincipale, GenreCible, ModeAdresse, Rect};
use slint::{ComponentHandle, Model};

use super::decision::{Decision, Pointeur, decider};
use super::hote::Preparation;
use super::ordre::{self, Dessus, Rangement};
use super::page::VersUnePage;
use crate::actions::chantier::Origine;
use crate::actions::ne_repond_plus;
use crate::barre_laterale::lieux;
use crate::fenetre::rect_logique;
use crate::liaison::actions::possibles::est_muette;
use crate::liaison::vue::mode_de;
use crate::liaison::{FENETRES, Liaison, cote_ui};
use crate::panneau::{GenreDEndroit, Panneau};
use crate::raccourcis;

// ---- Les zones, annoncées par Slint ----

/// Une zone de dépôt annoncée par Slint ; celles d'un panneau portent son côté.
#[derive(Clone, Copy, Debug)]
pub(in crate::liaison) enum Zone {
    Lignes(Cote),
    Entete(Cote),
    Onglet(Cote, usize),
    Segment(Cote, usize),
    Favori(usize),
    Page(usize),
    Lieu(usize),
    Disque(usize),
}

/// Les zones de dépôt de la fenêtre, telles que Slint les a annoncées en dernier. Celles d'un
/// élément disparu restent : la carte ne garde que les rangs qui existent encore.
#[derive(Debug, Default)]
pub(in crate::liaison) struct ZonesDepot {
    /// Par le rang de leur côté.
    panneaux: [ZonesDuPanneau; 2],
    favoris: Vec<RectLogique>,
    pages: Vec<RectLogique>,
    lieux: Vec<RectLogique>,
    disques: Vec<RectLogique>,
    /// La liste dont les noms sont des chemins, à plat ou de résultats, d'où est parti le glisser de
    /// fichiers en cours : son côté, et où elle était.
    glisse_en_chemins: Option<(Cote, Lieu)>,
}

#[derive(Debug, Default)]
struct ZonesDuPanneau {
    lignes: Option<RectLogique>,
    entete: Option<RectLogique>,
    onglets: Vec<RectLogique>,
    segments: Vec<RectLogique>,
}

impl ZonesDepot {
    fn poser(&mut self, zone: Zone, r: RectLogique) {
        let (zones, i) = match zone {
            Zone::Lignes(cote) => {
                self.panneaux[cote.rang()].lignes = Some(r);
                return;
            }
            Zone::Entete(cote) => {
                self.panneaux[cote.rang()].entete = Some(r);
                return;
            }
            Zone::Onglet(cote, i) => (&mut self.panneaux[cote.rang()].onglets, i),
            Zone::Segment(cote, i) => (&mut self.panneaux[cote.rang()].segments, i),
            Zone::Favori(i) => (&mut self.favoris, i),
            Zone::Page(i) => (&mut self.pages, i),
            Zone::Lieu(i) => (&mut self.lieux, i),
            Zone::Disque(i) => (&mut self.disques, i),
        };
        if zones.len() <= i {
            zones.resize(i + 1, RectLogique::default());
        }
        zones[i] = r;
    }

    /// Ce qui se voit des `n` onglets de ce côté.
    pub(in crate::liaison) fn onglets(&self, cote: Cote, n: usize) -> Vec<RectLogique> {
        premieres(&self.panneaux[cote.rang()].onglets, n)
    }
}

/// Les `n` premières zones : celles des éléments qui existent.
fn premieres(zones: &[RectLogique], n: usize) -> Vec<RectLogique> {
    zones[..n.min(zones.len())].to_vec()
}

/// Ce que vise un point de la fenêtre pendant un glissé.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Visee {
    /// La cible, son dossier et l'effet ; sans dossier ni effet sur l'élément en cours de
    /// renommage, ou dessous : il ne reçoit rien (R151).
    pub decision: Decision,
    /// La cible prend l'aspect du dessin E quand le dépôt y est permis (pas la liste, ni une
    /// ligne de fichier : elles valent le dossier, ou la page, que l'on voit).
    pub marquee: bool,
    /// Des fiches au-dessus de leur page : le dépôt les range, sans aucun dossier.
    pub rangement: Option<Rangement>,
    /// Une page, où le dépôt s'ajoute, sans aucun dossier.
    pub ajout: Option<VersUnePage>,
    /// Un dossier distant, où le dépôt se copie, sans aucun dossier de ce PC.
    pub envoi: Option<LieuDistant>,
    /// Un lieu où rien ne se dépose, la corbeille ou les Récents : ce qu'en dit le glissé.
    pub refus: Option<&'static str>,
    /// La liste qui défile sous le pointeur et son sens, s'il est dans une de ses bandes.
    pub defilement: Option<(Cote, Defilement)>,
}

impl Liaison {
    /// Slint annonce une zone de dépôt.
    pub(in crate::liaison) fn poser_zone_de_depot(&mut self, zone: Zone, r: Rect) {
        self.zones_depot.poser(zone, rect_logique(r));
    }

    /// La carte des cibles telle que la fenêtre se montre.
    pub(in crate::liaison) fn carte_des_cibles(&self, ui: &FenetrePrincipale) -> CarteDesCibles {
        CarteDesCibles {
            panneaux: Cote::TOUS.map(|cote| self.carte_du_panneau(ui, cote)),
            favoris: premieres(&self.zones_depot.favoris, ui.get_favoris().row_count()),
            pages: premieres(&self.zones_depot.pages, self.barre.pages().nombre()),
            lieux: premieres(&self.zones_depot.lieux, lieux::nombre()),
            disques: premieres(&self.zones_depot.disques, ui.get_disques().row_count()),
        }
    }

    /// Les cibles du panneau de ce côté, s'il se voit : les segments seulement quand le chemin se
    /// montre, et rien des éléments disparus.
    fn carte_du_panneau(&self, ui: &FenetrePrincipale, cote: Cote) -> Option<CarteDuPanneau> {
        let rangee = (self.nav.rangee(cote)).filter(|_| self.se_montre(cote))?;
        let vue = self.vue(cote)?;
        let zones = &self.zones_depot.panneaux[cote.rang()];
        let segments = if mode_de(rangee) == ModeAdresse::Chemin {
            premieres(&zones.segments, rangee.segments().len())
        } else {
            Vec::new()
        };
        let lue = ui.invoke_vue_de_la_liste(cote_ui(cote));
        Some(CarteDuPanneau {
            liste: zones.lignes,
            entete: zones.entete,
            defilement: lue.haut,
            grille: vue.liste.grille(),
            // La marge de la liste, entre le bord de sa zone et celui des éléments.
            retrait: zones.lignes.map_or(0.0, |lignes| lue.x - lignes.x),
            onglets: self.zones_depot.onglets(cote, rangee.panneaux().count()),
            segments,
        })
    }

    /// Le dossier où va un dépôt sur `cible`, et vrai s'il prend l'aspect du dessin E. La liste
    /// et une ligne de fichier valent le dossier montré, rien en « Partout » ; une ligne de dossier, ce
    /// dossier ; un
    /// segment, son chemin réel ; un onglet, son emplacement ; un favori, son chemin ; un
    /// disque, sa racine.
    fn dossier_de(&self, cible: Cible) -> Option<(PathBuf, bool)> {
        match cible {
            Cible::Liste(cote) => self.nav.rangee(cote)?.panneau().arrivee(None),
            Cible::Ligne(cote, i) => self.nav.rangee(cote)?.panneau().arrivee(Some(i)),
            Cible::Segment(cote, i) => {
                let segment = self.nav.rangee(cote)?.segments().get(i)?;
                let du_pc = segment.lieu.ailleurs.is_none();
                du_pc.then(|| (segment.lieu.chemin.clone(), true))
            }
            Cible::Onglet(cote, i) => {
                let panneau = self.nav.rangee(cote)?.panneaux().nth(i)?;
                let repond = !est_muette(Some(panneau));
                let dossier = panneau.dossier_de_l_onglet().filter(|_| repond)?;
                Some((dossier.to_path_buf(), true))
            }
            Cible::Favori(i) => self
                .barre
                .chemin_du_favori(i)
                .map(|c| (PathBuf::from(c), true)),
            Cible::Page(_) | Cible::Lieu(_) => None,
            Cible::Disque(i) => self
                .barre
                .chemin_du_disque(i)
                .map(|c| (PathBuf::from(c), true)),
        }
    }

    /// Ce que vise le point `p`, pour les fichiers `sources` (aucun : d'autres données). Rien
    /// pendant la boîte de confirmation : elle attend sa réponse. Pendant un renommage, l'élément
    /// renommé ne reçoit rien, et la liste ne défile pas sous son champ (R151), toujours dans le
    /// panneau actif.
    fn viser(&self, ui: &FenetrePrincipale, p: Pointeur, sources: &[PathBuf]) -> Visee {
        if self.boite.is_some() || self.apercu.en_grand() {
            return Visee::default();
        }
        let carte = self.carte_des_cibles(ui);
        let echelle = ui.window().scale_factor();
        let mut decision = decider(
            &carte,
            |c| self.dossier_de(c).map(|(d, _)| d),
            echelle,
            p.x,
            p.y,
            p.touches,
            p.permis,
            sources,
        );
        let (mut rangement, mut ajout) = (None, None);
        match self.dessus(decision.cible) {
            // Sans dossier où l'écrire : sur une page. D'autres données n'y feraient pas une fiche.
            Dessus::Ailleurs if decision.dossier.is_none() && !sources.is_empty() => {
                ajout = (decision.cible).and_then(|c| self.ajout_vise(c, p.permis));
                if let Some(vers) = &ajout {
                    decision.effet = vers.effet;
                }
            }
            Dessus::Ailleurs => {}
            Dessus::ElleMeme => {
                decision.dossier = None;
                decision.effet = EffetsDepot::AUCUN;
            }
            Dessus::Range(voulu) => {
                rangement = Some(voulu);
                decision.dossier = None;
                // Rien ne se copie ni ne se déplace, et la source n'a rien à effacer.
                decision.effet = EffetsDepot::LIEN;
            }
        }
        let envoi = (decision.dossier.is_none() && ajout.is_none() && rangement.is_none())
            .then(|| self.envoi_vise(decision.cible, p, sources))
            .flatten();
        let (envoi, refus_d_ailleurs) = match envoi {
            Some(Ok(vers)) => (Some(vers), None),
            Some(Err(refus)) => (None, Some(refus)),
            None => (None, None),
        };
        if envoi.is_some() {
            decision.effet = EffetsDepot::COPIE;
        }
        let marquee = decision
            .dossier
            .as_ref()
            .and(decision.cible)
            .and_then(|c| self.dossier_de(c))
            .is_some_and(|(_, marquee)| marquee)
            || ajout.is_some()
                && matches!(decision.cible, Some(Cible::Page(_) | Cible::Onglet(..)))
            || envoi.is_some() && self.envoi_marque(decision.cible);
        let panneau = self.nav.panneau();
        let renomme = (panneau.renommage()).and_then(|nom| panneau.chemin_de(nom));
        let bloquee = renomme
            .as_deref()
            .zip(decision.dossier.as_deref())
            .is_some_and(|(renomme, dossier)| est_dans(dossier, renomme));
        if bloquee {
            decision.dossier = None;
            decision.effet = EffetsDepot::AUCUN;
        }
        // Un petit glissement n'est pas une demande de déplacer : il faut Maj, ou le menu du bouton
        // droit.
        let par_defaut = !p.touches.maj && !p.touches.droit;
        if par_defaut
            && decision.effet == EffetsDepot::DEPLACEMENT
            && self.vise_la_liste_du_glisser(decision.cible)
        {
            decision.effet = EffetsDepot::AUCUN;
        }
        let defilement = defilement_au_point(&carte, echelle, p.x, p.y)
            .filter(|(cote, _)| renomme.is_none() || *cote != self.nav.actif());
        Visee {
            refus: refus_d_ailleurs.or_else(|| {
                let cible = decision.cible.filter(|_| envoi.is_none());
                cible.and_then(|c| self.refus_du_lieu(c))
            }),
            envoi,
            decision,
            marquee,
            rangement,
            ajout,
            defilement,
        }
    }

    /// Un glisser part de la liste de l'actif, l'élément `tenu` sous le pointeur.
    pub(in crate::liaison) fn noter_le_glisser(&mut self, tenu: PathBuf) {
        let panneau = self.nav.panneau();
        self.zones_depot.glisse_en_chemins =
            (panneau.noms_en_chemins()).then(|| (self.nav.actif(), panneau.lieu()));
        ordre::noter(panneau, tenu, self.chemins_choisis());
    }

    /// Le glisser parti de cette fenêtre est fini.
    pub(in crate::liaison) fn oublier_le_glisser(&mut self) {
        self.zones_depot.glisse_en_chemins = None;
    }

    /// D'où partent les fichiers d'un dépôt fait maintenant dans cette fenêtre.
    fn origine_du_depot(&self) -> Origine {
        Origine::de(self.numero, ordre::d_ou_il_vient())
    }

    /// Pourquoi rien ne se dépose sur `cible`, si c'est un lieu : dans la barre latérale, son onglet ou sa liste.
    fn refus_du_lieu(&self, cible: Cible) -> Option<&'static str> {
        let rangee = |cote| self.nav.rangee(cote);
        let panneau = match cible {
            Cible::Lieu(i) => return refus_du_genre(GenreDEndroit::de(&lieux::id(i)?)),
            Cible::Liste(cote) | Cible::Ligne(cote, _) => {
                // « Partout » montre de vrais dossiers, d'où qu'on l'ait ouvert.
                Some(rangee(cote)?.panneau()).filter(|panneau| !panneau.en_partout())?
            }
            Cible::Onglet(cote, i) => rangee(cote)?.panneaux().nth(i)?,
            Cible::Segment(..) | Cible::Favori(_) | Cible::Page(_) | Cible::Disque(_) => {
                return None;
            }
        };
        match est_muette(Some(panneau)) {
            true => Some(ne_repond_plus()),
            false => refus_du_genre(panneau.genre()),
        }
    }

    /// Vrai si `cible` est la liste, à plat ou de résultats, d'où est parti le glisser en cours : ses
    /// éléments y sont déjà, dans leurs dossiers.
    fn vise_la_liste_du_glisser(&self, cible: Option<Cible>) -> bool {
        let Some(Cible::Liste(cote) | Cible::Ligne(cote, _)) = cible else {
            return false;
        };
        let Some((depuis, lieu)) = &self.zones_depot.glisse_en_chemins else {
            return false;
        };
        let panneau = self.nav.rangee(cote).map(|rangee| rangee.panneau());
        *depuis == cote && panneau.is_some_and(|p| y_sont_deja(p, lieu, cible))
    }

    /// Le haut de la liste de ce côté après un pas de défilement dans le sens `sens` ; `None` si
    /// son panneau ou la fenêtre ne se montre plus.
    pub(super) fn defilement_suivant(&self, cote: Cote, sens: Defilement) -> Option<f32> {
        let ui = self.ui.upgrade()?;
        Some(defilement_suivant(&self.carte_du_panneau(&ui, cote)?, sens))
    }

    /// Le dépôt est un geste hors du champ du renommage : le nom saisi se valide d'abord, même
    /// la fenêtre inactive ; refusé, le dépôt n'a pas lieu (R150, R215). Les menus ouverts se
    /// ferment. `None` si le dépôt ne peut pas avoir lieu (la boîte de confirmation attend sa
    /// réponse) ; sinon, le renommage validé, à lancer avant lui.
    pub(in crate::liaison) fn preparer_le_depot(&mut self) -> Option<Preparation> {
        if self.boite.is_some() || self.apercu.en_grand() {
            return None;
        }
        let renommage = self.valider_pour_le_depot().ok()?;
        if self.menu_actions.is_some() {
            self.fermer_menu_actions();
        }
        if self.nav.menu().is_some() {
            self.nav.fermer_menu();
            if let Some(ui) = self.ui.upgrade() {
                self.montrer_menu(&ui);
            }
        }
        Some(Preparation {
            origine: self.origine_du_depot(),
            renommage,
        })
    }
}

fn refus_du_genre(genre: GenreDEndroit) -> Option<&'static str> {
    match genre {
        // Un lieu distant a dit sa raison (`envoi_vise`).
        GenreDEndroit::Dossier | GenreDEndroit::Page | GenreDEndroit::Ailleurs => None,
        GenreDEndroit::Corbeille => Some(raccourcis::dire(Commande::Supprimer, |touche| {
            format!("Pour jeter : {}", touche.unwrap_or("« Supprimer »"))
        })),
        GenreDEndroit::Recents => Some("Rien ne se dépose dans les Récents"),
    }
}

/// Vrai si les éléments glissés depuis la liste de `panneau`, qui était à `lieu`, y sont déjà pour un
/// dépôt sur `cible` : ses noms sont des chemins, et la cible n'est pas un de ses dossiers.
fn y_sont_deja(panneau: &Panneau, lieu: &Lieu, cible: Option<Cible>) -> bool {
    let sur_un_dossier = match cible {
        Some(Cible::Ligne(_, rang)) => {
            (panneau.contenu().entrees().get(rang)).is_some_and(|e| e.est_dossier)
        }
        _ => false,
    };
    panneau.noms_en_chemins() && !sur_un_dossier && panneau.lieu() == *lieu
}

/// Ce que vise le point `p` dans la fenêtre `numero` ; `None` si elle n'existe plus ou
/// qu'elle travaille (elle n'est pas attendue).
pub(super) fn viser(numero: u64, p: Pointeur, sources: &[PathBuf]) -> Option<Visee> {
    let partage = FENETRES.with(|r| r.try_borrow().ok()?.trouver(numero))?;
    let liaison = partage.try_borrow().ok()?;
    let ui = liaison.ui.upgrade()?;
    Some(liaison.viser(&ui, p, sources))
}

/// Pourquoi rien n'arriverait au point `ou` (pixels logiques), avec ces effets permis.
#[cfg(test)]
pub(crate) fn refus_du_glisse(
    numero: u64,
    ou: super::Lache,
    permis: EffetsDepot,
    sources: &[PathBuf],
) -> Option<&'static str> {
    let echelle =
        crate::liaison::essais::lire(numero, |l| l.ui.upgrade().unwrap().window().scale_factor());
    let p = Pointeur {
        x: (ou.x * echelle).round() as i32,
        y: (ou.y * echelle).round() as i32,
        touches: ou.touches,
        permis,
    };
    viser(numero, p, sources).unwrap().refus
}

/// L'aspect de la cible visée, pour un dépôt d'effet `effet` : celui du dessin E si le dépôt y
/// est permis, aucun sinon.
pub(super) fn aspect_de(visee: &Visee, effet: EffetsDepot) -> CibleUi {
    if effet == EffetsDepot::AUCUN || !visee.marquee {
        return CibleUi::default();
    }
    let Some(cible) = visee.decision.cible else {
        return CibleUi::default();
    };
    let (genre, rang) = match cible {
        Cible::Ligne(_, i) => (GenreCible::Ligne, i),
        Cible::Segment(_, i) => (GenreCible::Segment, i),
        Cible::Onglet(_, i) => (GenreCible::Onglet, i),
        Cible::Favori(i) => (GenreCible::Favori, i),
        Cible::Page(i) => (GenreCible::Page, i),
        Cible::Disque(i) => (GenreCible::Disque, i),
        Cible::Liste(_) | Cible::Lieu(_) => return CibleUi::default(),
    };
    CibleUi {
        cote: cote_ui(cible.cote().unwrap_or_default()),
        genre,
        rang: i32::try_from(rang).unwrap_or(-1),
    }
}

/// Pose l'aspect de la cible, par la boucle d'événements : OLE appelle l'hôte de sa propre
/// boucle, où Slint peut être en plein travail.
pub(super) fn poser_l_aspect(ui: &slint::Weak<FenetrePrincipale>, aspect: CibleUi) {
    let _ = ui.upgrade_in_event_loop(move |ui| ui.set_cible_depot(aspect));
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use recif_core::entree::Entree;
    use recif_core::requete::{Portee, Recherche};

    use super::*;
    use crate::exterieur::{self, Exterieur, Fictif};

    /// Un petit glissement dans la liste des résultats ne range rien dans le dossier ; lâché sur un
    /// dossier trouvé, si.
    #[test]
    fn un_resultat_glisse_dans_sa_liste_y_est_deja() {
        let fictif = Rc::new(Fictif::default());
        let dossier = |nom: &str| Entree {
            nom: nom.into(),
            est_dossier: true,
            ..Entree::default()
        };
        let trouves = vec![
            dossier(r"C:\x"),
            Entree {
                est_dossier: false,
                ..dossier(r"C:\x.txt")
            },
        ];
        fictif.indexes.replace(trouves);
        exterieur::poser(Exterieur::Fictif(fictif));
        let (envoi, reception) = std::sync::mpsc::channel();
        let mut p = Panneau::new(std::sync::Arc::new(move |lecture| {
            let _ = envoi.send(lecture);
        }));
        let ici = p.lieu();
        let vide = Some(Cible::Liste(Cote::Premier));
        assert!(
            !y_sont_deja(&p, &ici, vide),
            "une liste ordinaire a ses règles"
        );
        p.chercher(Recherche {
            texte: "x".into(),
            portee: Portee::Partout,
            ..Recherche::default()
        });
        for _ in 0..2 {
            p.recevoir(reception.recv().unwrap());
        }
        let ligne = |nom: &str| {
            let rang = p.contenu().entrees().iter().position(|e| e.nom == nom);
            Some(Cible::Ligne(Cote::Premier, rang.unwrap()))
        };
        assert!(y_sont_deja(&p, &ici, vide));
        assert!(y_sont_deja(&p, &ici, ligne(r"C:\x.txt")));
        assert!(!y_sont_deja(&p, &ici, ligne(r"C:\x")));
        assert!(!y_sont_deja(&p, &Lieu::sur(r"C:\ailleurs".into()), vide));
    }

    #[test]
    fn chaque_panneau_garde_ses_zones() {
        let r = |x| RectLogique {
            x,
            y: 40.0,
            largeur: 500.0,
            hauteur: 300.0,
        };
        let mut zones = ZonesDepot::default();
        for (cote, x) in [(Cote::Premier, 220.0), (Cote::Second, 865.0)] {
            zones.poser(Zone::Lignes(cote), r(x));
            zones.poser(Zone::Entete(cote), r(x + 1.0));
            zones.poser(Zone::Onglet(cote, 1), r(x + 2.0));
            zones.poser(Zone::Segment(cote, 0), r(x + 3.0));
        }
        // Ce que le second annonce n'écrase rien du premier.
        for (cote, x) in [(Cote::Premier, 220.0), (Cote::Second, 865.0)] {
            let panneau = &zones.panneaux[cote.rang()];
            assert_eq!(panneau.lignes, Some(r(x)));
            assert_eq!(panneau.entete, Some(r(x + 1.0)));
            assert_eq!(panneau.onglets, [RectLogique::default(), r(x + 2.0)]);
            assert_eq!(panneau.segments, [r(x + 3.0)]);
        }
    }
}
