//! Les raccourcis du clavier (R2818) : la table des commandes, leurs touches d'origine, et ce que l'utilisateur en a
//! changé. Reconnaître une touche et l'écrire passent par la même table.
//!
//! N'y sont pas les touches fixes (R2820), que chaque liste, champ, menu ou boîte garde pour lui : flèches, Entrée,
//! Échap, Tab, Espace, Retour arrière, Origine, Fin, Page préc., Page suiv., Menu, et Ctrl+C, X, V, A, Z.

use std::collections::BTreeMap;
use std::fmt;

mod touche;

pub use touche::{Code, Nommee, Refus, Touche};

/// D'où vient une touche.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Portee {
    /// De n'importe où dans la fenêtre : un champ, un menu ouvert, un bouton.
    Partout,
    /// De la liste, qui a le clavier.
    Liste,
}

/// Déclare [`Commande`], ses clés, ses noms, sa portée et ses touches d'origine, dans l'ordre de la table.
macro_rules! commandes {
    ($($commande:ident $portee:ident $cle:literal $nom:literal [$($touche:literal),+],)+) => {
        /// Ce qu'un raccourci fait.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Commande {
            $($commande),+
        }

        impl Commande {
            /// Toutes, dans l'ordre de la table : une touche que deux commandes veulent est à la première.
            pub const TOUTES: [Self; [$(Self::$commande),+].len()] = [$(Self::$commande),+];

            /// Sa clé dans `[raccourcis]`.
            pub const fn cle(self) -> &'static str {
                match self {
                    $(Self::$commande => $cle),+
                }
            }

            pub const fn nom(self) -> &'static str {
                match self {
                    $(Self::$commande => $nom),+
                }
            }

            /// D'où elle agit : partout, ou de la liste seulement.
            pub const fn portee(self) -> Portee {
                match self {
                    $(Self::$commande => Portee::$portee),+
                }
            }

            /// Ses touches d'origine, telles qu'elles s'écrivent ; la première est celle qui se montre.
            const fn origines(self) -> &'static [&'static str] {
                match self {
                    $(Self::$commande => &[$($touche),+]),+
                }
            }
        }
    };
}

// Une variante avec Maj est là quand Maj n'a jamais rien changé à cette touche.
commandes! {
    OngletSuivant Partout "onglet_suivant" "Onglet suivant" ["Ctrl+Page suiv.", "Ctrl+Maj+Page suiv."],
    OngletPrecedent Partout "onglet_precedent" "Onglet précédent" ["Ctrl+Page préc.", "Ctrl+Maj+Page préc."],
    NouvelOnglet Partout "nouvel_onglet" "Nouvel onglet" ["Ctrl+T"],
    FermerOnglet Partout "fermer_onglet" "Fermer l'onglet" ["Ctrl+W", "Ctrl+Maj+W"],
    RouvrirOnglet Partout "rouvrir_onglet" "Rouvrir l'onglet fermé" ["Ctrl+Maj+T"],
    TaperChemin Partout "taper_chemin" "Taper un chemin" ["Ctrl+L", "Ctrl+Maj+L", "Alt+D", "Alt+Maj+D"],
    Rechercher Partout "rechercher" "Rechercher ici" ["Ctrl+F", "F3", "Maj+F3"],
    RechercherPartout Partout "rechercher_partout" "Rechercher partout" ["Ctrl+Maj+F"],
    Actualiser Partout "actualiser" "Actualiser" ["F5", "Maj+F5"],
    DoublePanneau Partout "double_panneau" "Double panneau" ["F10"],
    Disposition Partout "disposition" "Disposition des deux panneaux" ["Ctrl+F10"],
    BarreLaterale Partout "barre_laterale" "Replier ou déplier la barre latérale" ["Ctrl+B"],
    Apercu Partout "apercu" "Aperçu" ["Alt+P", "Alt+Maj+P"],
    VueDetails Liste "vue_details" "Vue Détails" ["Ctrl+Maj+6"],
    VueMiniatures Liste "vue_miniatures" "Vue Miniatures" ["Ctrl+Maj+2"],
    VueCompacte Liste "vue_compacte" "Vue Liste compacte" ["Ctrl+Maj+5"],
    Reglages Partout "reglages" "Réglages" ["Ctrl+virgule", "Ctrl+Maj+virgule"],
    CopierEnFace Liste "copier_en_face" "Copier en face" ["F7"],
    DeplacerEnFace Liste "deplacer_en_face" "Déplacer en face" ["F8"],
    Renommer Liste "renommer" "Renommer" ["F2"],
    Supprimer Liste "supprimer" "Supprimer" ["Suppr"],
    SupprimerDefinitivement Liste "supprimer_definitivement" "Supprimer définitivement" ["Maj+Suppr"],
    NouveauDossier Liste "nouveau_dossier" "Nouveau dossier" ["Ctrl+Maj+N"],
    CopierChemin Liste "copier_chemin" "Copier le chemin" ["Ctrl+Maj+C"],
    Assistant1 Partout "assistant_1" "Premier assistant" ["F12"],
    Assistant2 Partout "assistant_2" "Second assistant" ["Maj+F12"],
}

impl Commande {
    /// Vrai si elle agit encore à chaque répétition d'une touche tenue. Ce qui ouvre un onglet ou un programme n'agit
    /// qu'une fois.
    pub const fn se_repete(self) -> bool {
        matches!(
            self,
            Self::OngletSuivant
                | Self::OngletPrecedent
                | Self::FermerOnglet
                | Self::TaperChemin
                | Self::Rechercher
                | Self::RechercherPartout
                | Self::Apercu
        )
    }

    /// Ses touches d'origine.
    pub fn d_origine(self) -> impl Iterator<Item = Touche> {
        self.origines().iter().filter_map(|t| Touche::lire(t))
    }
}

/// Pourquoi une touche écrite dans les réglages ne sert pas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Faute {
    /// Elle ne dit aucune touche.
    Illisible,
    Refusee(Refus),
    /// Cette commande, plus haut dans la table, l'a déjà (R2821).
    DejaA(Commande),
}

/// Une touche du clavier en cours, et sa commande.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Prise {
    touche: Touche,
    commande: Commande,
    /// Telle qu'elle est écrite, ou d'origine.
    ecrite: Touche,
}

/// Les raccourcis en cours.
#[derive(Clone, PartialEq, Eq)]
pub struct Raccourcis {
    /// Chacune une seule fois ; celles d'une commande se suivent, celle qui se montre d'abord.
    prises: Vec<Prise>,
    fausses: Vec<(Commande, Faute)>,
}

/// Sans ce que l'utilisateur a écrit : un journal ne le dit pas.
impl fmt::Debug for Raccourcis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Raccourcis({} touches)", self.prises.len())
    }
}

impl Raccourcis {
    /// Ceux d'origine, sauf ce que `ecrits` change (`Reglages::raccourcis`) : toutes les touches de la commande, séparées par
    /// des virgules, vide pour aucune. Si l'une ne se lit pas, ou ne se permet pas, celles d'origine valent. Une clé
    /// inconnue ne change rien.
    pub fn de(ecrits: &BTreeMap<String, String>) -> Self {
        Self::sur_un_clavier(ecrits, |touche| vec![touche])
    }

    /// De même sur un clavier dont `sur` dit les touches que nomme une touche écrite, celle qui se montre d'abord ; aucune
    /// si rien ne l'y écrit.
    pub fn sur_un_clavier(
        ecrits: &BTreeMap<String, String>,
        sur: impl Fn(Touche) -> Vec<Touche>,
    ) -> Self {
        let lire = |ecrites: &str| {
            let ecrites = Touche::lire_toutes(ecrites).ok_or(Faute::Illisible)?;
            for ecrite in &ecrites {
                Self::permise(*ecrite).map_err(Faute::Refusee)?;
                if sur(*ecrite).is_empty() {
                    return Err(Faute::Refusee(Refus::PasSurCeClavier));
                }
            }
            Ok(ecrites)
        };
        let mut lus = Self {
            prises: Vec::new(),
            fausses: Vec::new(),
        };
        for commande in Commande::TOUTES {
            let ecrite = ecrits.get(commande.cle()).map(|ecrite| ecrite.trim());
            let mut faute = None;
            // Celles d'origine sont sur tous les claviers.
            let d_origine = || commande.d_origine().map(|t| (t, vec![t])).collect();
            let touches: Vec<_> = match ecrite {
                Some("") => Vec::new(),
                Some(ecrite) => match lire(ecrite) {
                    Ok(ecrites) => ecrites.into_iter().map(|t| (t, sur(t))).collect(),
                    Err(pourquoi) => {
                        faute = Some(pourquoi);
                        d_origine()
                    }
                },
                None => d_origine(),
            };
            let touches = (touches.into_iter())
                .flat_map(|(ecrite, touches)| touches.into_iter().map(move |t| (ecrite, t)));
            for (telle_quelle, touche) in touches {
                match lus.a_qui(touche) {
                    None => lus.prises.push(Prise {
                        touche,
                        commande,
                        ecrite: telle_quelle,
                    }),
                    // Écrite deux fois pour la même.
                    Some(autre) if autre == commande => {}
                    // Celle d'origine qu'une autre a prise : personne n'a rien écrit de faux.
                    Some(autre) if ecrite.is_some() => {
                        faute = faute.or(Some(Faute::DejaA(autre)));
                    }
                    Some(_) => {}
                }
            }
            lus.fausses.extend(faute.map(|faute| (commande, faute)));
        }
        lus
    }

    /// Les commandes dont la touche écrite ne sert pas, et pourquoi.
    pub fn fausses(&self) -> &[(Commande, Faute)] {
        &self.fausses
    }

    /// Combien de clés écrites ne sont celles d'aucune commande (R2866).
    pub fn inconnues(ecrits: &BTreeMap<String, String>) -> usize {
        let connue = |cle: &String| Commande::TOUTES.iter().any(|c| c.cle() == cle);
        ecrits.keys().filter(|cle| !connue(cle)).count()
    }

    fn a_qui(&self, touche: Touche) -> Option<Commande> {
        let prise = self.prises.iter().find(|prise| prise.touche == touche)?;
        Some(prise.commande)
    }

    /// La commande de `touche`, pressée là. Hors de la liste, ni celles de la liste, ni ce qui édite un texte.
    pub fn commande(&self, touche: Touche, portee: Portee) -> Option<Commande> {
        self.a_qui(touche).filter(|commande| match portee {
            Portee::Liste => true,
            Portee::Partout => commande.portee() == Portee::Partout && !touche.edite_un_texte(),
        })
    }

    /// Ses touches, celle qui se montre d'abord.
    pub fn touches(&self, commande: Commande) -> impl Iterator<Item = Touche> {
        self.siennes(commande).map(|prise| prise.touche)
    }

    fn siennes(&self, commande: Commande) -> impl Iterator<Item = &Prise> {
        (self.prises.iter()).filter(move |prise| prise.commande == commande)
    }

    /// Ses touches telles qu'elles s'écrivent, sans celles que `part` reconnaît, sur ce clavier, ni leurs variantes avec Maj
    /// (R2952).
    pub fn ecrites_sans(&self, commande: Commande, part: impl Fn(Touche) -> bool) -> Vec<Touche> {
        let parties: Vec<_> = (self.siennes(commande))
            .filter(|prise| part(prise.touche))
            .map(|prise| prise.ecrite)
            .collect();
        let mut restent = Vec::new();
        for Prise { ecrite, .. } in self.siennes(commande) {
            let part = parties.iter().any(|p| p == ecrite || ecrite.varie(p));
            if !part && !restent.contains(ecrite) {
                restent.push(*ecrite);
            }
        }
        restent
    }

    /// Celles à montrer dans la page des réglages : une variante avec Maj n'est pas une autre touche.
    pub fn textes(&self, commande: Commande) -> Vec<String> {
        let mut vues: Vec<&Prise> = Vec::new();
        for prise in self.siennes(commande) {
            // Sur ce clavier, Maj peut en faire un autre signe : ce qui est écrit le dit encore.
            let deja = |vue: &&Prise| {
                prise.ecrite == vue.ecrite
                    || prise.touche.varie(&vue.touche)
                    || prise.ecrite.varie(&vue.ecrite)
            };
            if !vues.iter().any(deja) {
                vues.push(prise);
            }
        }
        vues.iter().map(|prise| prise.touche.texte()).collect()
    }

    /// Le raccourci à montrer ; `None` si elle n'en a pas.
    pub fn texte(&self, commande: Commande) -> Option<String> {
        self.touches(commande).next().map(|t| t.texte())
    }

    /// Vrai si une commande peut avoir cette touche (R2820).
    pub fn permise(touche: Touche) -> Result<(), Refus> {
        touche.refus().map_or(Ok(()), Err)
    }

    /// L'autre commande qui a déjà cette touche (R2821), quelle que soit sa portée : tout ce qui agit partout agit
    /// aussi dans la liste.
    pub fn prise_par(&self, touche: Touche, pour: Commande) -> Option<Commande> {
        self.a_qui(touche).filter(|commande| *commande != pour)
    }
}

impl Default for Raccourcis {
    fn default() -> Self {
        Self::de(&BTreeMap::new())
    }
}

#[cfg(test)]
mod tests;
