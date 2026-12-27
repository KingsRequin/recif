//! Le renommage sur place d'un élément (dessin B) : ce que le champ décide, sans Slint.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::ops::Range;
use std::path::PathBuf;

use recif_core::distant::regles::juger_la_saisie;
use recif_core::distant::{LieuDistant, NomDistant, noms as noms_distants};
use recif_core::entree::{Entree, nom_seul, sous_dossier};
use recif_core::noms::{NOM_PRIS, etendue_du_nom, meme_nom, nom_saisi};
use recif_core::pages::IdPage;

use super::Panneau;

/// Le renommage sur place d'un élément : son vrai nom, et le texte que le champ montrait au
/// départ (le nom affiché, où une unité hors Unicode est devenue « � » ; d'un lieu distant, celui d'où chaque octet
/// revient).
pub(super) struct Renommage {
    nom: OsString,
    montre: String,
    /// La page dont c'est une fiche, et le chemin de son élément : le nom saisi n'est que celui qu'elle
    /// affiche (R1201). Retenus à l'ouverture du champ : c'est ce qu'il montrait qui se nomme.
    fiche: Option<(IdPage, PathBuf)>,
}

impl Renommage {
    /// L'élément a changé de chemin, pas de nom : `renommes`, d'un nom de la liste à l'autre.
    pub(super) fn suivre(&mut self, renommes: &HashMap<OsString, OsString>) {
        if let Some(nouveau) = renommes.get(&self.nom)
            && nom_seul(nouveau) == nom_seul(&self.nom)
        {
            self.nom.clone_from(nouveau);
        }
    }
}

/// Ce que devient le nom saisi dans le champ de renommage, validé (Entrée, clic ailleurs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Validation {
    /// Rien à faire (nom inchangé) : le champ se ferme.
    Rien,
    /// Le nom est refusé, pour la raison dite : le champ reste ouvert.
    Erreur(String),
    /// Renommer `chemin` (le vrai chemin) en `nom` : le champ se ferme.
    Renommer { chemin: PathBuf, nom: OsString },
    /// De même chez un hôte distant.
    RenommerAilleurs {
        dans: LieuDistant,
        nom: NomDistant,
        nouveau: NomDistant,
    },
    /// La fiche de `chemin` affiche `nom` sur `page`, ou son vrai nom s'il est vide ; le disque n'en sait
    /// rien. Le champ se ferme.
    Nommer {
        page: IdPage,
        chemin: PathBuf,
        nom: String,
    },
}

/// Le nom d'origine n'est pas de l'Unicode valide et la saisie garde « � » : Récif ne l'écrit
/// jamais à la place de l'unité d'origine.
const NOM_ILLISIBLE: &str = "Ce nom contient un caractère que Récif ne peut pas afficher (\u{FFFD}) : remplacez-le pour renommer.";

impl Panneau {
    /// Le nom montré de l'élément dont le renommage vient de se fermer parce qu'il est parti
    /// ou a changé de nom sur le disque, une seule fois (R166).
    pub fn prendre_renommage_perdu(&mut self) -> Option<String> {
        self.renommage_perdu.take()
    }

    /// Le vrai nom de l'élément en cours de renommage, s'il y en a un.
    pub fn renommage(&self) -> Option<&OsStr> {
        self.renommage.as_ref().map(|r| r.nom.as_os_str())
    }

    /// Ouvre le renommage de l'élément choisi seul (F2, « Renommer », un élément créé) : rend
    /// le texte que le champ montre (le nom affiché) et la plage présélectionnée, en octets
    /// UTF-8 (le nom sans son extension ; tout le nom pour un dossier, ou pour la fiche d'une page). `None` sans élément
    /// choisi seul. Il compte comme un choix de l'utilisateur : une opération lancée avant ne
    /// choisira pas ce qu'elle a mis à la place de l'élément renommé (R159).
    pub fn commencer_renommage(&mut self) -> Option<(String, Range<usize>)> {
        let (nom, montre, plage) = {
            let contenu = self.contenu.borrow();
            let entree = &contenu.entrees()[contenu.selection.seul_choisi(contenu.entrees())?];
            let (montre, plage) = match contenu.fiche(&entree.nom) {
                Some(fiche) => (fiche.nom.clone(), 0..fiche.nom.len()),
                None => {
                    // D'un lieu distant, chaque octet doit pouvoir revenir du champ.
                    let montre = match entree.ailleurs {
                        Some(_) => noms_distants::a_saisir(&entree.nom),
                        None => entree.nom_affiche().into_owned(),
                    };
                    let plage = etendue_du_nom(&montre, entree.est_dossier);
                    (montre, plage)
                }
            };
            (entree.nom.clone(), montre, plage)
        };
        let page = self.page_de_la_liste().cloned();
        let fiche = page.zip(self.chemin_de(&nom));
        self.noter_un_geste();
        if let Some(resultats) = self.resultats.as_mut().filter(|r| r.actifs()) {
            resultats.tenir(&nom);
        }
        self.renommage = Some(Renommage {
            nom,
            montre: montre.clone(),
            fiche,
        });
        Some((montre, plage))
    }

    /// Juge le nom saisi dans le champ ; il se ferme, sauf sur une erreur. Sans renommage en
    /// cours : rien.
    pub fn valider_nom(&mut self, saisie: &str) -> Validation {
        let Some(renommage) = &self.renommage else {
            return Validation::Rien;
        };
        let validation = self.juger(renommage, saisie);
        if !matches!(validation, Validation::Erreur(_))
            && let Some(renommage) = self.renommage.take()
            && let Validation::Renommer { nom, .. } = &validation
        {
            self.annoncer_le_renommage(&renommage.nom, nom);
        }
        validation
    }

    /// Échap : le champ se ferme, rien ne change.
    pub fn abandonner_nom(&mut self) {
        self.renommage = None;
    }

    /// Les règles de la validation, dans l'ordre (dessin B).
    fn juger(&self, renommage: &Renommage, saisie: &str) -> Validation {
        // Le texte du départ : le vrai nom n'est pas touché, même hors Unicode.
        if saisie == renommage.montre {
            return Validation::Rien;
        }
        // Rien à refuser : ni les règles des noms de Windows, ni un nom déjà pris.
        if let Some((page, chemin)) = renommage.fiche.clone() {
            return Validation::Nommer {
                page,
                chemin,
                nom: saisie.to_owned(),
            };
        }
        if let Some(dans) = self.lieu_distant() {
            return self.juger_ailleurs(&renommage.nom, saisie, dans);
        }
        let nom = match nom_saisi(saisie) {
            Ok(nom) => nom,
            Err(e) => return Validation::Erreur(e.to_string()),
        };
        if renommage.nom.to_str().is_none() && nom.contains('\u{FFFD}') {
            return Validation::Erreur(NOM_ILLISIBLE.to_owned());
        }
        let nom = OsString::from(nom);
        if nom == nom_seul(&renommage.nom) {
            return Validation::Rien;
        }
        // Sans casse, comme NTFS. Changer seulement la casse est permis : l'élément lui-même ne compte pas. À plat, un nom
        // n'est pris que dans le même sous-dossier (R847). En « Partout », le disque seul le sait : derrière la liste, une
        // page garde des fiches introuvables, dont le nom est libre.
        let pris = !self.en_partout()
            && self.dans_le_dossier(|dossier| {
                dossier
                    .iter()
                    .filter(|e| e.sous_dossier() == sous_dossier(&renommage.nom))
                    .any(|e| e.nom != renommage.nom && meme_nom(e.nom_seul(), &nom))
            });
        if pris {
            return Validation::Erreur(NOM_PRIS.to_owned());
        }
        match self.chemin_de(&renommage.nom) {
            Some(chemin) => Validation::Renommer { chemin, nom },
            None => Validation::Rien,
        }
    }

    /// Un serveur prend des noms que Windows refuse, et distingue la casse ; un téléphone, non.
    fn juger_ailleurs(&self, ancien: &OsStr, saisie: &str, dans: &LieuDistant) -> Validation {
        let nouveau = match juger_la_saisie(&dans.hote, saisie) {
            Ok(juge) => juge.nom,
            Err(refus) => return Validation::Erreur(refus.to_string()),
        };
        let Some(nom) = noms_distants::depuis_la_liste(ancien).filter(|nom| *nom != nouveau) else {
            return Validation::Rien;
        };
        let voulu = noms_distants::en_liste(&nouveau);
        let sans_casse = dans.hote.est_un_telephone();
        let pris = self.dans_le_dossier(|dossier| {
            (dossier.iter().filter(|e| e.nom != ancien))
                .any(|e| e.nom == voulu || sans_casse && meme_nom(&e.nom, &voulu))
        });
        if pris {
            return Validation::Erreur(NOM_PRIS.to_owned());
        }
        Validation::RenommerAilleurs {
            dans: dans.clone(),
            nom,
            nouveau,
        }
    }

    /// Le renommage se ferme quand son élément n'est plus choisi seul (un autre choix, un
    /// élément caché par la recherche, parti ou renommé). Parti ou renommé sur le disque (il
    /// n'est plus, sous son nom, ni dans le dossier lu ni parmi les résultats), il se ferme sans
    /// rien écrire, et la liaison le dit ; pas quand le dossier ne se lit plus, que la liste dit
    /// déjà (R166).
    pub(super) fn garder_le_renommage(&mut self) {
        let Some(renommage) = &self.renommage else {
            return;
        };
        let (seul, present) = {
            let contenu = self.contenu.borrow();
            let entrees = contenu.entrees();
            let seul = contenu
                .selection
                .seul_choisi(entrees)
                .is_some_and(|i| entrees[i].nom == renommage.nom);
            // Derrière « Partout », la fiche d'un élément reste quand il part.
            let dossier = self.tout.as_deref().filter(|_| !self.en_partout());
            let dossier = dossier.unwrap_or(entrees);
            let etages = self.resultats.iter().flat_map(|r| r.etages());
            let ailleurs = etages.flat_map(|etage| &etage.entrees);
            let present = |e: &Entree| e.nom == renommage.nom;
            (seul, dossier.iter().chain(ailleurs).any(present))
        };
        if !seul {
            if !present && self.erreur.is_none() {
                self.renommage_perdu = Some(match self.ailleurs() {
                    Some(_) => noms_distants::lisible(renommage.nom.to_string_lossy()).into_owned(),
                    None => renommage.montre.clone(),
                });
            }
            self.renommage = None;
        }
    }
}
