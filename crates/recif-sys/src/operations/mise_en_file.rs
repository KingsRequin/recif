//! La mise en file d'une demande dans l'opération de Windows (`IFileOperation`) : un appel par élément, et
//! les refus de Récif avant lui.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::FileTypeExt;
use std::path::{Path, PathBuf};

use recif_core::annulation::{ALaCorbeille, Inverse};
use recif_core::chemin::{CleDeChemin, sans_prefixe_etendu};
use recif_core::citation::citer;
use recif_core::noms::{NOM_PRIS, avis_de_nom_change, nom_que_windows_change};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::UI::Shell::{
    IFileOperation, IShellItem, SHCreateItemFromParsingName, SHCreateItemFromRelativeName,
};
use windows_core::PCWSTR;

use super::arrivees::Arrivees;
use super::bilan::nom_change_contenu;
use super::corbeille::{Inscription, est_jete};
use super::liens::{PartisAvant, est_casse};
use super::puits::{self, Puits};
use super::recolte::{self, Trace, dossiers_manquants, nom_affiche, sous_la_racine};
use super::vagues::Vagues;
use super::{Demande, Genre, corbeille, trace};
use crate::erreurs::message_de_windows;
use crate::liste::{LienTrouve, chemin_etendu, nom_change_dans, nom_sur_le_disque, vers_wide};
use crate::surveillance::identite_de;

/// Le plus long des chemins que Récif confie au shell, en unités UTF-16 : la limite de
/// l'explorateur (`MAX_PATH` moins le 0 final).
pub const LONGUEUR_MAX: usize = 259;

/// Vrai si Récif ne confie pas ce chemin au shell : l'opération le refuserait.
pub fn trop_long(chemin: &Path) -> bool {
    chemin.as_os_str().encode_wide().count() > LONGUEUR_MAX
}

pub(super) fn refus_trop_long(nom: &str) -> String {
    format!(
        "Chemin trop long pour Windows (plus de 260 caractères) : {}",
        citer(nom)
    )
}

/// L'élément du shell d'un chemin, `None` s'il n'existe pas (ou plus). Le shell refuse `\\?\` : le
/// chemin lui est donné sans, s'il mène bien au même élément. Le shell lirait `C:\a` pour `C:\a.` : un tel
/// chemin ne lui est jamais donné, `None` aussi.
pub(super) fn element_du_shell(chemin: &Path) -> Option<IShellItem> {
    if nom_que_windows_change(chemin).is_some() {
        return None;
    }
    let simple = sans_prefixe_etendu(chemin).filter(|simple| {
        let identite = identite_de(chemin);
        nom_que_windows_change(simple).is_none()
            && identite.is_some()
            && identite == identite_de(simple)
    });
    let large = vers_wide(simple.as_deref().unwrap_or(chemin).as_os_str());
    // SAFETY: `large` est terminé par 0 et vit pendant l'appel.
    unsafe { SHCreateItemFromParsingName(PCWSTR(large.as_ptr()), None) }.ok()
}

/// Vrai si le shell connaît `chemin` pour un dossier du disque ; une archive, dossier et fichier à la fois
/// pour lui, n'en est pas un.
pub(super) fn est_dossier_du_shell(chemin: &Path) -> bool {
    let demandes = SFGAO_FOLDER | SFGAO_STREAM;
    // SAFETY: élément valide.
    let lus = element_du_shell(chemin).map(|element| unsafe { element.GetAttributes(demandes) });
    lus.is_some_and(|lus| lus.is_ok_and(|lus| lus & demandes == SFGAO_FOLDER))
}

/// Le chemin que Windows donne à `element`, sinon `chemin` : ses événements le nomment ainsi.
fn nom_de_windows(element: &IShellItem, chemin: &Path) -> PathBuf {
    puits::chemin_de(element).unwrap_or_else(|| chemin.to_owned())
}

/// Vrai si le nom `apres` est celui d'un autre élément que `chemin`. Le même, à la casse près ou par son
/// nom court, n'en est pas un autre ; un second lien vers le même fichier, si. Dans un dossier sensible à
/// la casse, les identités départagent.
pub(super) fn pris_par_un_autre(chemin: &Path, apres: &Path) -> bool {
    let Ok(la) = nom_sur_le_disque(apres) else {
        return false;
    };
    nom_sur_le_disque(chemin).is_ok_and(|ici| ici != la)
        || identite_de(chemin) != identite_de(apres)
}

/// Vrai si `vers`, où il y a quelque chose, est l'élément `de` lui-même, à la casse de son nom près.
fn ne_change_que_la_casse(de: &Path, vers: &Path) -> bool {
    let dossier = |chemin: &Path| chemin.parent().map(CleDeChemin::de);
    dossier(de) == dossier(vers) && !pris_par_un_autre(de, vers)
}

/// Pourquoi un élément d'un renommage en lot ne prend pas le nom `apres`.
pub(super) fn nom_deja_pris(nom: &str, apres: &str) -> String {
    format!(
        "{} : un élément porte déjà le nom {}.",
        citer(nom),
        citer(apres)
    )
}

const LOT_MELE: &str = "Des éléments de la corbeille et d'autres ne se déplacent pas ensemble.";
const DEJA_JETE: &str = "Un élément est déjà dans la corbeille.";
const PLUS_LA: &str = "Un élément n'est plus dans la corbeille.";

/// Vrai si `lien`, dans `source` déplacé à `destination`, y arrive sûrement sur le même disque.
fn reste_sur_son_disque(source: &Path, destination: &Path, lien: &Path) -> bool {
    let Some(sous) = lien.strip_prefix(source).ok().and_then(Path::parent) else {
        return false;
    };
    Arrivees::dans(&destination.join(sous), &[]).meme_disque(lien)
}

/// Ce que Récif retient d'une demande, d'une opération de Windows à la suivante.
#[derive(Debug, Default)]
pub(super) struct Suivi {
    /// Les éléments jetés qui sortent de la corbeille, dont la fiche est à effacer ensuite.
    pub(super) jetes: Vec<Inscription>,
    /// Où arrivent les éléments jetés déjà mis en file, et ceux qui sont des dossiers.
    places_prises: HashMap<CleDeChemin, bool>,
    /// Où arrivent les éléments à déplacer déjà acceptés.
    visees: HashSet<CleDeChemin>,
    /// Ces mêmes éléments.
    partis_avant: PartisAvant,
    /// Les liens vers un dossier que contient un dossier accepté, et dont Windows ne fera qu'un dossier vide : ceux d'une
    /// copie, ou d'un déplacement vers un autre disque.
    pub(super) liens: Vec<PathBuf>,
    /// Le dossier du dernier élément renommé : Windows y trouve les suivants par leur nom, trente fois plus vite
    /// que par leur chemin entier (2,3 s pour mille, sinon).
    dossier: Option<(PathBuf, IShellItem)>,
}

/// La mise en file de l'opération de Windows : un appel par élément, après les refus de Récif
/// (chemin trop long, élément disparu, élément sorti de la corbeille), qui n'y entrent pas.
pub(super) struct MiseEnFile<'a> {
    pub(super) operation: &'a IFileOperation,
    pub(super) puits: &'a Puits,
    /// `Options::racine` : aucun dossier n'est recréé hors d'elle.
    pub(super) racine: Option<&'a Path>,
    /// `Options::en_deux`.
    pub(super) en_deux: &'a HashSet<CleDeChemin>,
    /// Le nombre d'éléments mis dans l'opération.
    pub(super) nombre: u32,
    pub(super) suivi: &'a mut Suivi,
}

impl MiseEnFile<'_> {
    /// Met en file l'`etage` de `demande` ; une demande sans ordre à tenir y va tout entière.
    pub(super) fn remplir(&mut self, demande: &Demande, etage: &[usize], vagues: &Vagues) {
        match demande {
            Demande::Copier { sources, dossier } => self.vers_un_dossier(sources, dossier, true),
            Demande::Deplacer { sources, dossier } => {
                // Ctrl+Z ne défait pas les deux de la même façon.
                let jetes = sources.iter().filter(|s| est_jete(s)).count();
                if jetes != 0 && jetes != sources.len() {
                    self.puits.recolte().erreur(LOT_MELE.to_owned());
                    return;
                }
                self.vers_un_dossier(sources, dossier, false);
            }
            Demande::Corbeille { cibles } | Demande::Inverse(Inverse::Corbeille(cibles)) => {
                for cible in etage.iter().map(|&rang| &cibles[rang]) {
                    // Windows l'y remettrait sous le nom de son contenu, ou l'effacerait.
                    if est_jete(cible) {
                        self.puits.recolte().erreur(DEJA_JETE.to_owned());
                    } else {
                        self.effacer(cible, None);
                    }
                }
            }
            Demande::Supprimer { cibles } => {
                for cible in etage.iter().map(|&rang| &cibles[rang]) {
                    // Sans fiche lisible, seul le contenu est à effacer.
                    self.effacer(cible, self.jete(cible).map(|(inscription, _)| inscription));
                }
            }
            Demande::Renommer { chemin, nom } => self.renommer(chemin, nom),
            Demande::Creer {
                dossier,
                nom,
                genre,
            } => self.creer(dossier, nom, *genre),
            Demande::Inverse(Inverse::Deplacer(paires)) => {
                for (de, vers) in paires {
                    self.deplacer_vers(de, vers);
                }
            }
            Demande::Inverse(Inverse::Restaurer(elements)) => {
                for element in etage.iter().map(|&rang| &elements[rang]) {
                    self.restaurer(element, vagues);
                }
            }
            // Un lot a ses passes (`lot.rs`) ; les autres, `lancer` les a rendues (`operations::menee_ailleurs`).
            Demande::RenommerEnLot { .. }
            | Demande::Compresser { .. }
            | Demande::Extraire { .. }
            | Demande::Distante(_)
            | Demande::Inverse(Inverse::RenommerEnLot { .. } | Inverse::RenommageDistant { .. }) => {
                unreachable!("cette demande ne passe pas par ici")
            }
        }
    }

    /// Refuse `nom` si l'un de ses chemins dépasse la limite ; vrai s'il est refusé.
    fn refuse_si_trop_long(&self, chemins: &[&Path], nom: &str) -> bool {
        let refuse = chemins.iter().any(|c| trop_long(c));
        if refuse {
            self.puits.recolte().erreur(refus_trop_long(nom));
        }
        refuse
    }

    /// Refuse une demande si l'un de ses `chemins` a un nom que Windows change : elle agirait sur un autre élément,
    /// ou en laisserait un ailleurs. Vrai si elle est refusée ; à appeler avant toute autre chose.
    fn refuse_un_nom_change(&self, chemins: &[&Path]) -> bool {
        let change = (chemins.iter()).find_map(|chemin| nom_que_windows_change(chemin));
        if let Some(nom) = change {
            self.puits.recolte().erreur(avis_de_nom_change(nom));
        }
        change.is_some()
    }

    /// Refuse de copier ou de déplacer `source` à `destination` si Windows ne le ferait qu'à moitié, sans rien dire. Vrai
    /// si elle est refusée, ou l'opération arrêtée.
    fn refuse_a_moitie(
        &mut self,
        source: &Path,
        destination: &Path,
        arrivees: &Arrivees,
        copie: bool,
    ) -> bool {
        let place = CleDeChemin::de(destination);
        // Un autre élément de la demande y arrive avant lui : ils se fondront.
        let visee = self.suivi.visees.contains(&place);
        let d_un_bloc = || {
            !copie && !visee && trace::trace(destination).is_none() && arrivees.meme_disque(source)
        };
        let refuse = !copie && self.refuse_un_lien(source, &d_un_bloc, arrivees)
            || self.refuse_un_lien_casse(source, arrivees, copie)
            || self.refuse_un_contenu(source, destination, arrivees, copie, &d_un_bloc);
        if !refuse && !copie {
            self.suivi.partis_avant.ajouter(source);
            self.suivi.visees.insert(place);
        }
        refuse
    }

    /// Refuse de déplacer un lien vers un dossier (symbolique ou jonction) autrement que `d_un_bloc` : Windows le
    /// retirerait en ne laissant qu'un dossier vide à l'arrivée.
    fn refuse_un_lien(
        &self,
        source: &Path,
        d_un_bloc: &dyn Fn() -> bool,
        arrivees: &Arrivees,
    ) -> bool {
        let vu = fs::symlink_metadata(chemin_etendu(source));
        let lien = vu.is_ok_and(|vu| vu.file_type().is_symlink_dir());
        if !lien || d_un_bloc() {
            return false;
        }
        let refus = if arrivees.meme_disque(source) {
            "ne remplace pas un élément du même nom"
        } else {
            "ne se déplace pas sur un autre disque"
        };
        self.puits.recolte().erreur(format!(
            "{} est un lien vers un autre dossier : il {refus}",
            citer(&self.puits.nom_a_dire(source))
        ));
        true
    }

    /// Refuse un lien que Windows essaierait sans fin de copier, ou de déplacer vers un autre disque (voir `liens.rs`).
    fn refuse_un_lien_casse(&mut self, source: &Path, arrivees: &Arrivees, copie: bool) -> bool {
        let vu = fs::symlink_metadata(chemin_etendu(source));
        let lien = vu.is_ok_and(|vu| vu.is_symlink());
        if !lien || !copie && arrivees.meme_disque(source) {
            return false;
        }
        let nom = citer(&self.puits.nom_a_dire(source));
        let Some(faute) = self.faute_d_un_lien(source, &nom, copie) else {
            return false;
        };
        let erreur = format!("{nom} est un lien {faute}");
        self.puits.recolte().erreur(erreur);
        true
    }

    /// Ce qui empêche de copier ou de déplacer `element`, déjà cité, à cause de `lien`, à la suite de « un lien ».
    fn faute_d_un_lien(&mut self, lien: &Path, element: &str, copie: bool) -> Option<String> {
        if est_casse(lien) {
            let verbe = if copie { "copier" } else { "déplacer" };
            return Some(format!("cassé que Windows ne sait pas {verbe}"));
        }
        if copie {
            return None;
        }
        // « element » ne pourrait plus partir une fois l'autre parti : le conseil commence par le ramener.
        let avant = citer(&nom_affiche(self.suivi.partis_avant.casse(lien)?));
        Some(format!(
            "vers {avant}, qui part avant lui : ramenez {avant}, puis déplacez {element} d'abord"
        ))
    }

    /// Refuse un dossier que Windows prendrait élément par élément, s'il contient un nom que Windows change (il copierait
    /// « a » à la place de « a. »), ou un lien qu'il essaierait sans fin de copier. Déplacé `d_un_bloc`, sur le même
    /// disque et sans fusion, rien ne se confond.
    fn refuse_un_contenu(
        &mut self,
        source: &Path,
        destination: &Path,
        arrivees: &Arrivees,
        copie: bool,
        d_un_bloc: &dyn Fn() -> bool,
    ) -> bool {
        // D'un lien ou d'une jonction, Windows copie le contenu de la cible, et déplace le lien. Ceux que le dossier
        // contient ne se suivent pas.
        let chemin = chemin_etendu(source);
        let vu = if copie {
            fs::metadata(chemin)
        } else {
            fs::symlink_metadata(chemin)
        };
        let dossier = vu.is_ok_and(|vu| vu.is_dir());
        if !dossier || d_un_bloc() {
            return false;
        }
        let mut liens = Vec::<LienTrouve>::new();
        let suite = || !self.puits.arret_demande();
        let change = nom_change_dans(source, &suite, &mut |lien| liens.push(lien));
        if self.puits.arret_demande() {
            self.puits.recolte().annuler();
            return true;
        }
        let nom = self.puits.nom_a_dire(source);
        if let Some(change) = &change {
            let erreur = nom_change_contenu(&nom, "contient", change);
            self.puits.recolte().erreur(erreur);
            return true;
        }
        // Windows saute une jonction protégée (« Ma musique » dans Documents), cassée ou non.
        liens.retain(|lien| !(lien.protege && lien.vers_un_dossier));
        let ailleurs = copie || !arrivees.meme_disque(source);
        // Ils ne comptent que si le dossier part.
        let mut delaisses = Vec::new();
        for lien in &liens {
            if self.puits.arret_demande() {
                self.puits.recolte().annuler();
                return true;
            }
            // Fondu sur son disque, un lien suit sans être lu, sauf si l'arrivée mène ailleurs par une jonction.
            if !ailleurs && reste_sur_son_disque(source, destination, &lien.chemin) {
                continue;
            }
            let nom = citer(&nom);
            if let Some(faute) = self.faute_d_un_lien(&lien.chemin, &nom, copie) {
                let lien = citer(&nom_affiche(&lien.chemin));
                let erreur = format!("{nom} contient {lien}, un lien {faute}");
                self.puits.recolte().erreur(erreur);
                return true;
            }
            if lien.vers_un_dossier {
                delaisses.push(lien.chemin.clone());
            }
        }
        self.suivi.liens.extend(delaisses);
        false
    }

    /// L'élément du shell de `chemin`, ou l'erreur « n'existe plus », ou celle du nom que Windows change.
    fn element(&self, chemin: &Path) -> Option<IShellItem> {
        let element = element_du_shell(chemin);
        if element.is_none() {
            let simple = sans_prefixe_etendu(chemin);
            let simple = simple.as_deref().unwrap_or(chemin);
            let erreur = match nom_que_windows_change(simple) {
                Some(nom) if trace::trace(chemin).is_some() => avis_de_nom_change(nom),
                _ if est_jete(chemin) => PLUS_LA.to_owned(),
                _ => format!("{} n'existe plus.", citer(&self.puits.nom_a_dire(chemin))),
            };
            self.puits.recolte().erreur(erreur);
        }
        element
    }

    /// [`Self::element`], pour un élément qui a des voisins dans l'opération.
    fn element_du_dossier(&mut self, chemin: &Path) -> Option<IShellItem> {
        let connu = &mut self.suivi.dossier;
        if let Some(dossier) = chemin.parent()
            && connu.as_ref().is_none_or(|(connu, _)| connu != dossier)
        {
            *connu = element_du_shell(dossier).map(|element| (dossier.to_owned(), element));
        }
        // Le shell lit un nom comme un chemin sans `\\?\` : `a.` y serait `a`.
        if let (Some((_, dossier)), Some(nom), None) =
            (connu, chemin.file_name(), sans_prefixe_etendu(chemin))
        {
            let nom = vers_wide(nom);
            // SAFETY: élément valide ; `nom` est terminé par 0 et vit pendant l'appel.
            let element =
                unsafe { SHCreateItemFromRelativeName(&*dossier, PCWSTR(nom.as_ptr()), None) };
            if let Ok(element) = element {
                return Some(element);
            }
        }
        self.element(chemin)
    }

    /// Note un élément mis dans l'opération : un élément demandé, sous le nom de Windows.
    fn compter(&mut self, element: &IShellItem, chemin: &Path) {
        self.puits
            .ajouter_sommet(&nom_de_windows(element, chemin), chemin);
        self.nombre += 1;
    }

    /// Un appel refusé par Windows dès la mise en file : l'élément échoue.
    fn refus_de_windows(&self, chemin: &Path, erreur: &windows_core::Error) {
        let nom = self.puits.nom_a_dire(chemin);
        self.puits
            .recolte()
            .echec(None, &nom, &message_de_windows(erreur.code()));
    }

    /// L'inscription de `contenu` et son chemin d'origine, s'il est dans la corbeille ; les erreurs le
    /// nommeront par elle.
    fn jete(&self, contenu: &Path) -> Option<(Inscription, PathBuf)> {
        let (inscription, origine) = corbeille::lire_l_inscription(contenu)?;
        self.puits.retenir_l_origine(contenu, nom_affiche(&origine));
        Some((inscription, origine))
    }

    /// Refuse de ramener `contenu` à `vers` si c'est un dossier dont la place est prise : Windows fondrait les
    /// deux sans rien demander. De même si un autre élément de l'opération y arrive avant lui, et que l'un des
    /// deux est un dossier : deux fichiers, eux, se gardent l'un et l'autre.
    fn refuse_de_fondre(&mut self, contenu: &Path, vers: &Path) -> bool {
        let dossier = trace::trace(contenu) == Some(Trace::Dossier);
        let place = CleDeChemin::de(vers);
        let deja = self.suivi.places_prises.get(&place);
        let nom = citer(&nom_affiche(vers));
        let refus = if deja.is_some_and(|&un_dossier| dossier || un_dossier) {
            format!("deux éléments de ce lot s'appelaient {nom}, le second reste à la corbeille.")
        } else if dossier && trace::trace(vers).is_some() {
            format!("un autre {nom} a pris sa place, il reste à la corbeille.")
        } else {
            self.suivi.places_prises.insert(place, dossier);
            if dossier {
                self.puits.nommer(contenu);
            }
            return false;
        };
        self.puits.recolte().erreur(refus);
        true
    }

    fn vers_un_dossier(&mut self, sources: &[PathBuf], dossier: &Path, copie: bool) {
        if self.refuse_un_nom_change(&[dossier]) {
            return;
        }
        // Le dossier visé n'est demandé au shell que pour une source acceptée.
        let mut dossier_vise: Option<IShellItem> = None;
        let mut arrivees = Arrivees::dans(dossier, sources);
        for source in sources {
            if self.refuse_un_nom_change(&[source]) {
                continue;
            }
            // Déplacer un élément là où il est n'a rien à faire, et Windows en ferait une erreur.
            if !copie && arrivees.est_deja_la(source) && trace::trace(source).is_some() {
                self.puits.recolte().deja_la();
                continue;
            }
            let jete = self.jete(source);
            if jete.is_none() && est_jete(source) {
                self.puits.recolte().erreur(PLUS_LA.to_owned());
                self.puits.recolte().disparue(source.clone());
                continue;
            }
            let nom = self.puits.nom_a_dire(source);
            let nom_de_copie = copie.then(|| arrivees.nom_de_copie(source)).flatten();
            // Un élément jeté reprend son nom : pris à l'arrivée, Windows demande.
            let nom_d_origine = jete.as_ref().and_then(|(_, origine)| origine.file_name());
            let nouveau_nom = nom_d_origine.or(nom_de_copie.as_deref());
            let nom_d_arrivee = nouveau_nom.or(source.file_name());
            let destination = dossier.join(nom_d_arrivee.unwrap_or_default());
            // Un élément jeté a pu s'appeler « a. ».
            if self.refuse_un_nom_change(&[&destination])
                || self.refuse_si_trop_long(&[source, dossier, &destination], &nom)
            {
                continue;
            }
            if self.refuse_a_moitie(source, &destination, &arrivees, copie) {
                if self.puits.arret_demande() {
                    return;
                }
                continue;
            }
            if !copie && jete.is_some() && self.refuse_de_fondre(source, &destination) {
                continue;
            }
            let cible: &IShellItem = match &mut dossier_vise {
                Some(cible) => cible,
                vide => match self.element(dossier) {
                    Some(element) => vide.insert(element),
                    // Sans dossier visé, aucune source ne peut y aller.
                    None => return,
                },
            };
            let Some(element) = self.element(source) else {
                self.puits.recolte().disparue(source.clone());
                continue;
            };
            let nouveau_nom = nouveau_nom.map(vers_wide);
            let nom_donne = nouveau_nom
                .as_ref()
                .map_or(PCWSTR::null(), |nom| PCWSTR(nom.as_ptr()));
            // SAFETY: éléments valides ; un nom nul garde le nom de la source, un nom donné est
            // terminé par 0 et vit pendant l'appel.
            let mise = unsafe {
                if copie {
                    self.operation.CopyItem(&element, cible, nom_donne, None)
                } else {
                    self.operation.MoveItem(&element, cible, nom_donne, None)
                }
            };
            match mise {
                Ok(()) => {
                    self.compter(&element, source);
                    if nom_de_copie.is_some() {
                        self.puits.nommer(&nom_de_windows(&element, source));
                    }
                    self.suivi
                        .jetes
                        .extend(jete.filter(|_| !copie).map(|(inscription, _)| inscription));
                }
                Err(e) => self.refus_de_windows(source, &e),
            }
        }
    }

    /// Met dans l'opération l'effacement de `cible`, d'un élément jeté si elle a une `inscription`.
    fn effacer(&mut self, cible: &Path, inscription: Option<Inscription>) {
        if self.refuse_un_nom_change(&[cible])
            || self.refuse_si_trop_long(&[cible], &self.puits.nom_a_dire(cible))
        {
            return;
        }
        let Some(element) = self.element(cible) else {
            return;
        };
        // SAFETY: élément valide.
        match unsafe { self.operation.DeleteItem(&element, None) } {
            Ok(()) => {
                self.compter(&element, cible);
                self.suivi.jetes.extend(inscription);
            }
            Err(e) => self.refus_de_windows(cible, &e),
        }
    }

    pub(super) fn renommer(&mut self, chemin: &Path, nom: &OsStr) {
        let apres = recolte::voisin(chemin, nom);
        if self.refuse_un_nom_change(&[chemin, &apres])
            || self.refuse_si_trop_long(&[chemin, &apres], &self.puits.nom_a_dire(chemin))
        {
            return;
        }
        let Some(element) = self.element_du_dossier(chemin) else {
            return;
        };
        // Le nom était peut-être libre quand il a été validé ; Windows demanderait, ou fondrait un dossier
        // dans l'autre.
        if pris_par_un_autre(chemin, &apres) {
            self.puits.recolte().erreur(NOM_PRIS.to_owned());
            return;
        }
        self.mettre_le_nom(&element, chemin, nom);
    }

    /// Met dans l'opération le renommage de `element` (chemin `chemin`) en `nom`.
    fn mettre_le_nom(&mut self, element: &IShellItem, chemin: &Path, nom: &OsStr) {
        let nom = vers_wide(nom);
        // SAFETY: élément valide ; `nom` est terminé par 0 et vit pendant l'appel.
        match unsafe {
            self.operation
                .RenameItem(element, PCWSTR(nom.as_ptr()), None)
        } {
            Ok(()) => self.compter(element, chemin),
            Err(e) => self.refus_de_windows(chemin, &e),
        }
    }

    fn creer(&mut self, dossier: &Path, nom: &OsStr, genre: Genre) {
        let chemin = dossier.join(nom);
        let nom_affiche = nom.to_string_lossy();
        if self.refuse_un_nom_change(&[&chemin])
            || self.refuse_si_trop_long(&[dossier, &chemin], &nom_affiche)
        {
            return;
        }
        let Some(element) = self.element(dossier) else {
            return;
        };
        let attributs = match genre {
            Genre::Dossier => FILE_ATTRIBUTE_DIRECTORY,
            Genre::FichierTexte => FILE_ATTRIBUTE_NORMAL,
        };
        let nom = vers_wide(nom);
        // SAFETY: élément valide ; `nom` est terminé par 0 et vit pendant l'appel ; sans
        // modèle, un fichier est créé vide.
        let mise = unsafe {
            self.operation.NewItem(
                &element,
                attributs.0,
                PCWSTR(nom.as_ptr()),
                PCWSTR::null(),
                None,
            )
        };
        match mise {
            Ok(()) => self.nombre += 1,
            Err(e) => self.refus_de_windows(&chemin, &e),
        }
    }

    /// Déplace `de` vers le chemin complet `vers` (dossier et nom).
    fn deplacer_vers(&mut self, de: &Path, vers: &Path) {
        if self.refuse_un_nom_change(&[de, vers])
            || self.refuse_si_trop_long(&[de, vers], &nom_affiche(de))
        {
            return;
        }
        let libre = trace::trace(vers).is_none();
        if !libre && ne_change_que_la_casse(de, vers) {
            // Déplacé, Windows demanderait s'il faut fondre le dossier dans lui-même.
            if let Some(element) = self.element(de) {
                self.mettre_le_nom(&element, de, vers.file_name().unwrap_or_default());
            }
            return;
        }
        let place = CleDeChemin::de(vers);
        // Celui que Récif vient de refaire pour un autre élément n'est à personne.
        let refait = !libre && self.puits.a_refait(&place);
        let a_finir = refait || self.en_deux.contains(&place);
        if !libre && !a_finir && self.refuse_une_place_prise(de, vers) {
            return;
        }
        let arrivees = Arrivees::dans(vers.parent().unwrap_or(vers), &[]);
        if self.refuse_a_moitie(de, vers, &arrivees, false) {
            return;
        }
        let Some(element) = self.element(de) else {
            return;
        };
        // Des secondes peuvent passer avant que Windows n'en arrive là.
        if libre && !a_finir && trace::trace(de) == Some(Trace::Dossier) {
            self.puits.nommer(&nom_de_windows(&element, de));
        }
        // Dès maintenant : Windows peut refuser le dossier en bloc, sans jamais l'annoncer.
        if self.mettre_vers(&element, de, vers) && refait {
            self.puits.entamer(de.to_owned(), vers.to_owned());
        }
    }

    /// Refuse de ramener `de` à `vers` si un autre élément y est et que l'un des deux est un dossier : Windows fondrait deux
    /// dossiers sans rien demander, et rien ne les séparerait. Pour deux fichiers, il demande.
    fn refuse_une_place_prise(&self, de: &Path, vers: &Path) -> bool {
        let Some(venu) = trace::trace(de) else {
            return false;
        };
        if ![Some(venu), trace::trace(vers)].contains(&Some(Trace::Dossier)) {
            return false;
        }
        self.puits.recolte().erreur(format!(
            "un autre {} a pris sa place, {} reste où il est.",
            citer(&nom_affiche(vers)),
            citer(&nom_affiche(de))
        ));
        true
    }

    /// Restaure un élément de la corbeille à son origine : son contenu `$R…` y est déplacé,
    /// puis sa fiche effacée (voir `executer`). Les étages d'avant sont finis : un dossier du lot qui manque encore
    /// retient ce qui en fut jeté, car `recreer` lui prendrait sa place.
    fn restaurer(&mut self, element: &ALaCorbeille, vagues: &Vagues) {
        let origine = &element.origine;
        if self.refuse_un_nom_change(&[origine]) {
            return;
        }
        let manquant = (vagues.au_dessus(origine)).find(|d| trace::trace(d).is_none());
        if let Some(manquant) = manquant {
            self.puits.recolte().erreur(format!(
                "{} reste à la corbeille : son dossier {} n'est pas revenu.",
                citer(&nom_affiche(origine)),
                citer(&nom_affiche(manquant))
            ));
            return;
        }
        if self.refuse_si_trop_long(&[origine], &nom_affiche(origine)) {
            return;
        }
        let present = corbeille::reperer(element)
            .and_then(|inscription| Some((element_du_shell(&inscription.contenu)?, inscription)));
        let Some((contenu, inscription)) = present else {
            self.puits.recolte().erreur(format!(
                "{} n'est plus dans la corbeille.",
                citer(&nom_affiche(origine))
            ));
            return;
        };
        self.puits
            .retenir_l_origine(&inscription.contenu, nom_affiche(origine));
        if self.refuse_de_fondre(&inscription.contenu, origine) {
            return;
        }
        let arrivees = Arrivees::dans(origine.parent().unwrap_or(origine), &[]);
        if self.refuse_a_moitie(&inscription.contenu, origine, &arrivees, false) {
            return;
        }
        if self.mettre_vers(&contenu, &inscription.contenu, origine) {
            self.suivi.jetes.push(inscription);
        }
    }

    /// Met dans l'opération le déplacement de `element` (chemin `de`) vers `vers` ; vrai s'il
    /// y est.
    fn mettre_vers(&mut self, element: &IShellItem, de: &Path, vers: &Path) -> bool {
        let Some(parent) = vers.parent() else {
            self.puits
                .recolte()
                .erreur(format!("{} n'a pas de dossier.", citer(&nom_affiche(vers))));
            return false;
        };
        if !self.recreer(parent) {
            return false;
        }
        let Some(dossier) = self.element(parent) else {
            return false;
        };
        let nom = vers_wide(vers.file_name().unwrap_or_default());
        // SAFETY: éléments valides ; `nom` est terminé par 0 et vit pendant l'appel.
        match unsafe {
            self.operation
                .MoveItem(element, &dossier, PCWSTR(nom.as_ptr()), None)
        } {
            Ok(()) => {
                self.compter(element, de);
                true
            }
            Err(e) => {
                self.refus_de_windows(de, &e);
                false
            }
        }
    }

    /// Recrée `dossier` s'il a disparu, comme Windows quand il restaure : les dossiers qui
    /// manquent sous le dossier existant le plus proche, jamais hors de la racine. Vrai si le
    /// dossier est là.
    fn recreer(&mut self, dossier: &Path) -> bool {
        // Un dossier illisible compte comme là : rien n'est créé dans le doute.
        let manquants = dossiers_manquants(dossier, |d| trace::trace(d).is_some());
        if let Some(racine) = self.racine
            && let Some(dehors) = manquants.iter().find(|d| !sous_la_racine(d, racine))
        {
            self.puits
                .recolte()
                .erreur(format!("Hors de la racine d'essai : {}", dehors.display()));
            return false;
        }
        for manquant in &manquants {
            match fs::create_dir(chemin_etendu(manquant)) {
                Ok(()) => self.puits.refait(manquant.clone()),
                // Créé entre-temps par un autre : il n'est pas à Récif, il ne sera pas retiré.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => {
                    self.puits.recolte().erreur(format!(
                        "Le dossier {} n'a pas pu être recréé : {e}",
                        citer(&nom_affiche(manquant))
                    ));
                    return false;
                }
            }
        }
        true
    }
}
