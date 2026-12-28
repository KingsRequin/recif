//! Un geste quelconque, et le contrôle de tout ce qui en sort.

use recif_core::depot::EffetsDepot;
use recif_core::pages::{Couleur, Picto};
use recif_sys::donnees::Fichiers;
use recif_sys::menu_windows::Choix;
use recif_ui::{ActionUi, BoutonDeJeu};

use super::*;
use crate::exterieur::Programme;

#[derive(Clone, Debug)]
pub(super) struct Frappe {
    pub(super) texte: String,
    pub(super) ctrl: bool,
    pub(super) maj: bool,
    pub(super) alt: bool,
}

#[derive(Clone, Debug)]
pub(super) enum Geste {
    Action(Action),
    Frappe(Frappe),
    /// Depuis cette fiche, lâché en ce point, puis ce choix dans le menu du bouton droit.
    Glisser(i32, (f32, f32), Touches, Option<ActionUi>),
    Verbe(&'static str, bool),
    Nommer(&'static str),
    Confirmer,
    Choisir(Vec<i32>),
    Ouvrir(i32),
    /// Les panneaux et leurs onglets.
    Prendre(CoteUi),
    Onglet(CoteUi, i32),
    Precedent,
    /// Une recherche sur tous les disques, et sa fin.
    Partout,
    FinDeLaRecherche,
    /// Dans le menu d'une fiche, la page de ce rang se coche ou se décoche.
    Cocher(i32),
    /// Le vrai fichier [`SEUL`] glissé depuis un autre programme, lâché en ce point.
    Deposer((f32, f32), Touches),
    /// Le menu de la page de ce rang, dans la barre latérale, puis ce choix.
    MenuDeLaPage(i32, ActionUi),
    /// « Nouvelle page » dans la barre latérale, ou dans le menu d'une fiche.
    NouvellePage {
        avec: bool,
    },
    /// Ce nom dans la boîte d'une page, puis son bouton.
    Valider(&'static str),
    /// Un bouton du jeu de ce rang, sur la page Jeux.
    BoutonDeJeu(i32, BoutonDeJeu),
}

impl Geste {
    /// Le panneau que vise le geste ; `None` : l'actif.
    fn cote(&self) -> Option<Cote> {
        match self {
            Self::Glisser(..)
            | Self::Verbe(..)
            | Self::Choisir(_)
            | Self::Ouvrir(_)
            | Self::Precedent
            | Self::Partout
            | Self::FinDeLaRecherche
            | Self::Cocher(_)
            | Self::Deposer(..)
            | Self::BoutonDeJeu(..)
            | Self::NouvellePage { avec: true } => Some(Cote::Premier),
            Self::Action(_)
            | Self::MenuDeLaPage(..)
            | Self::NouvellePage { avec: false }
            | Self::Valider(_)
            | Self::Frappe(_)
            | Self::Nommer(_)
            | Self::Confirmer
            | Self::Prendre(_)
            | Self::Onglet(..) => None,
        }
    }

    /// Il peut lancer un jeu : « Lancer », au menu, au clavier ou sur sa carte.
    fn peut_lancer(&self) -> bool {
        match self {
            Self::Action(Action::LancerLeJeu) | Self::BoutonDeJeu(_, BoutonDeJeu::Lancer) => true,
            Self::Frappe(f) => f.maj && f.texte == char::from(Key::Return).to_string(),
            _ => false,
        }
    }

    /// Il ouvre une boîte qui ne change rien d'un vrai élément : celle d'une page, ou des doublons d'un dossier.
    fn ouvre_une_boite_anodine(&self) -> bool {
        matches!(
            self,
            Self::MenuDeLaPage(..)
                | Self::NouvellePage { .. }
                | Self::Action(Action::TrouverLesDoublons)
        )
    }
}

/// Ce qui est arrivé d'utile : sans cela, l'essai ne prouverait rien.
#[derive(Debug, Default)]
struct Compte {
    sur_la_page: usize,
    retraits: usize,
    ordres: usize,
    noms: usize,
    copies: usize,
    glisses: usize,
    opens: usize,
    jeux_lances: usize,
    ailleurs: usize,
    /// En « Partout », dans l'onglet d'une page.
    partout: usize,
    /// De vrais éléments renommés, supprimés ou déplacés de là.
    vrais: usize,
    /// Une autre page que celle de l'essai créée, remplie, modifiée ou supprimée.
    autres_pages: usize,
}

pub(super) struct Revue {
    pub(super) e: Essai,
    disque: Vec<String>,
    compte: Compte,
    recit: Vec<String>,
}

impl Revue {
    pub(super) fn neuve(page: IdPage) -> Self {
        let e = Essai::sur_la_page_de(page);
        let disque = e.disque();
        Self {
            e,
            disque,
            compte: Compte::default(),
            recit: Vec::new(),
        }
    }

    fn accomplir(&self, geste: &Geste) {
        let e = &self.e;
        match geste {
            Geste::Action(action) => e.action(*action),
            Geste::Frappe(f) => {
                (e.ui).invoke_touche_liste(
                    f.texte.as_str().into(),
                    f.ctrl,
                    f.maj,
                    f.alt,
                    false,
                    false,
                );
                e.tourner();
            }
            Geste::Glisser(rang, ou, touches, choix) => {
                e.glisser(*rang, *ou, *touches);
                if let Some(choix) = choix {
                    e.ui.invoke_choisir_action(*choix);
                    e.tourner();
                }
            }
            Geste::Verbe(verbe, maj) => {
                (e.fictif.choix_du_menu).replace(Some(Choix::Verbe {
                    verbe: (*verbe).to_owned(),
                    maj: *maj,
                }));
                e.geste(|p| p.invoke_menu_ligne(UN, DOSSIER, 10.0, 10.0, true));
            }
            Geste::Nommer(nom) => e.geste(|p| p.invoke_valider_nom(UN, (*nom).into())),
            Geste::Confirmer => e.confirmer(),
            Geste::Choisir(rangs) => {
                for (n, &rang) in rangs.iter().enumerate() {
                    e.geste(|p| p.invoke_cliquer_ligne(UN, rang, n > 0, false));
                }
            }
            Geste::Ouvrir(rang) => e.geste(|p| p.invoke_ouvrir_ligne(UN, *rang)),
            Geste::Prendre(cote) => e.geste(|p| p.invoke_prendre(*cote)),
            Geste::Onglet(cote, i) => e.geste(|p| p.invoke_activer_onglet(*cote, *i)),
            Geste::Precedent => e.geste(|p| p.invoke_precedent(UN)),
            Geste::Partout => e.partout(),
            Geste::FinDeLaRecherche => e.geste(|p| p.invoke_fermer_recherche(UN)),
            Geste::Cocher(page) => {
                e.clic_droit(DOSSIER);
                e.cocher(*page);
            }
            Geste::Deposer(ou, touches) => {
                e.lacher_dehors(&[SEUL], *ou, *touches);
                // Le menu du bouton droit, s'il s'est ouvert, répond aussitôt.
                if touches.droit {
                    e.ui.invoke_choisir_action(ActionUi::DeplacerIci);
                    e.tourner();
                }
            }
            Geste::MenuDeLaPage(rang, choix) => e.choix_du_menu(*rang, *choix),
            Geste::NouvellePage { avec: false } => e.nouvelle(),
            Geste::NouvellePage { avec: true } => {
                e.clic_droit(DOSSIER);
                e.nouvelle_du_menu();
            }
            Geste::Valider(nom) => {
                e.remplir(nom, Picto::Livre, Couleur::Anis);
                e.valider();
            }
            Geste::BoutonDeJeu(rang, bouton) => {
                e.geste(|p| p.invoke_bouton_de_jeu(UN, *rang, *bouton));
            }
        }
    }

    pub(super) fn aux_jeux(&self) -> bool {
        self.e.tenue == IdPage::jeux()
    }

    /// La page de l'essai peut avoir disparu jusqu'à l'annulation.
    pub(super) fn contenu(&self) -> Option<(Vec<String>, Vec<String>)> {
        pages::avec(|p| p.page(&self.e.tenue).is_some())
            .unwrap()
            .then(|| (self.e.fiches(), self.e.noms()))
    }

    /// Les autres pages gardent leur identité même si leur rang change.
    fn autres_pages(&self) -> Vec<(String, Picto, Couleur, usize)> {
        let mut toutes = self.e.toutes();
        let rang =
            pages::avec(|p| p.toutes().iter().position(|page| page.id == self.e.tenue)).unwrap();
        if let Some(rang) = rang {
            toutes.remove(rang);
        }
        toutes
    }

    /// Fait `geste`, et contrôle tout ce qui en est sorti.
    pub(super) fn faire(&mut self, geste: &Geste) {
        let e = &self.e;
        let liste = liste_montree(e.numero, geste.cote());
        let (sur_la_page, partout) = (liste == Liste::Page, liste == Liste::PartoutDUnePage);
        let retenues_avant = retenues();
        let confirmation_avant = e.boite_ouverte();
        let coupes = |f: &Option<Fichiers>| f.clone().filter(|f| f.coupes);
        let coupes_avant = coupes(&e.fictif.presse_papiers.borrow());
        let avant = self.contenu();
        let autres_pages = self.autres_pages();
        e.oublier();
        self.recit.push(format!("{geste:?} ({liste:?})"));
        self.accomplir(geste);
        let recit = || self.recit.join("\n");
        let e = &self.e;
        assert_eq!(retenues(), retenues_avant, "la garde a servi\n{}", recit());
        let demandes = e.demandes();
        for glisse in e.fictif.glisses.borrow().iter() {
            let permis = glisse.permis.contient(EffetsDepot::DEPLACEMENT);
            assert_ne!(permis, sur_la_page, "{glisse:?}\n{}", recit());
        }
        // Ce que Windows ferait lui-même n'enlève rien : ouvrir, voir les propriétés.
        for verbe in e.fictif.verbes_de_windows.take() {
            let anodin = ["properties", ""].contains(&verbe.as_str());
            assert!(anodin || !sur_la_page, "{verbe}\n{}", recit());
        }
        if sur_la_page {
            for demande in demandes.iter().filter(|d| est_destructrice(d)) {
                // Seul départ permis : ce qui a été coupé dans un vrai dossier se colle dans une fiche.
                let colle = matches!((demande, &coupes_avant), (Demande::Deplacer { sources, .. }, Some(f))
                    if *sources == f.chemins);
                // Et ce qu'un autre programme lâche sur la fiche d'un dossier, comme partout ailleurs.
                let lache = matches!((demande, geste), (Demande::Deplacer { sources, .. }, Geste::Deposer(..))
                    if *sources == [e.banc.chemin(SEUL)]);
                assert!(colle || lache, "{demande:?}\n{}", recit());
            }
            let apres = coupes(&e.fictif.presse_papiers.borrow());
            assert!(apres.is_none() || apres == coupes_avant, "{}", recit());
        }
        // Le champ ouvert sur un vrai élément ne nomme pas sa fiche.
        let apres = self.contenu();
        if partout && matches!(geste, Geste::Nommer(_)) {
            assert_eq!(
                apres.as_ref().map(|c| &c.1),
                avant.as_ref().map(|c| &c.1),
                "{}",
                recit()
            );
        }
        let jeux_lances = (e.fictif.lances.borrow().iter())
            .filter(|quoi| matches!(quoi, Programme::Jeu(_)))
            .count();
        assert!(jeux_lances == 0 || geste.peut_lancer(), "{}", recit());
        let autres_pages_changees = self.autres_pages() != autres_pages;
        assert!(
            !e.boite_ouverte()
                || !sur_la_page
                || confirmation_avant
                || geste.ouvre_une_boite_anodine(),
            "{}",
            recit()
        );
        let c = &mut self.compte;
        c.sur_la_page += usize::from(sur_la_page);
        c.autres_pages += usize::from(autres_pages_changees);
        c.jeux_lances += jeux_lances;
        c.partout += usize::from(partout);
        c.ailleurs += usize::from(!sur_la_page && !partout);
        // Un vrai élément renommé garde sa place : sa fiche le suit.
        let tries = |mut fiches: Vec<String>| {
            fiches.sort();
            fiches
        };
        // Rangé par nom, un jeu nommé change de place.
        if let (Some((fiches, noms)), Some((suite, nouveaux))) = (avant, apres) {
            c.retraits += usize::from(suite.len() < fiches.len());
            if tries(suite.clone()) == tries(fiches.clone()) {
                let nomme = nouveaux != noms;
                c.noms += usize::from(nomme);
                c.ordres += usize::from(!nomme && suite != fiches);
            }
        }
        c.copies += (demandes.iter())
            .filter(|d| matches!(d, Demande::Copier { .. }))
            .count();
        c.glisses += e.fictif.glisses.borrow().len();
        c.opens += e.fictif.lances.borrow().len();
        if partout {
            c.vrais += demandes.iter().filter(|d| est_destructrice(d)).count();
        }
    }

    pub(super) fn remettre(&mut self) {
        self.e.remettre();
        self.recit.clear();
    }

    /// `par_partout` : les gestes sont aussi passés par « Partout ».
    pub(super) fn finir(self, au_moins: usize, par_partout: bool) {
        println!("{:?}", self.compte);
        // Un jeu ne repart pas deux fois de suite : un seul départ suffit à la preuve.
        assert_eq!(self.compte.jeux_lances > 0, self.aux_jeux());
        assert_eq!(self.e.disque(), self.disque, "rien n'a bougé sur le disque");
        let c = &self.compte;
        let mut comptes = vec![
            ("sur la page", c.sur_la_page),
            ("retraits", c.retraits),
            ("ordres", c.ordres),
            ("noms", c.noms),
            ("copies", c.copies),
            ("glissers", c.glisses),
            ("lancements", c.opens),
            ("autres pages", c.autres_pages),
        ];
        if par_partout {
            comptes.extend([("dans Partout", c.partout), ("vrais éléments", c.vrais)]);
        }
        for (quoi, nombre) in comptes {
            assert!(nombre >= au_moins, "{quoi} : {nombre} seulement");
        }
    }
}
