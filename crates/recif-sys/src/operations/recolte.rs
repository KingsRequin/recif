//! La récolte d'une opération (ce qui a été réellement fait, d'après les événements de
//! Windows) et le garde-fou des racines. Logique pure : aucun
//! appel à Windows (seul le garde-fou des essais lit le disque, pour trouver les vrais noms de
//! ses dossiers).

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use recif_core::annulation::{ALaCorbeille, Faite, Inverse};
use recif_core::chemin::meme_chemin;
use recif_core::citation::citer;
use recif_core::depot::est_dans;
use recif_core::distant::{DemandeDistante, LieuDistant};
use recif_core::noms::raison_du_nom_change;
use windows::Win32::Foundation::S_OK;
use windows::Win32::UI::Shell::{
    COPYENGINE_S_COLLISIONRESOLVED, COPYENGINE_S_DONT_PROCESS_CHILDREN, COPYENGINE_S_KEEP_BOTH,
    COPYENGINE_S_MERGE, COPYENGINE_S_NOT_HANDLED,
};
use windows_core::HRESULT;

use super::corbeille::est_jete;
use super::{Bilan, Demande, Options};

/// La sorte d'opération, qui dit quelle `Faite` récolter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sorte {
    Copie,
    Deplacement,
    Renommage,
    RenommageEnLot,
    Creation,
    Corbeille,
    /// Un effacement définitif : rien ne se récolte, il ne se défait pas.
    Suppression,
    /// Une restauration, à l'origine ou ailleurs : le contenu `$R…` de la corbeille est déplacé, puis sa
    /// fiche `$I…` effacée. Le remettre au `$R…` donnerait un contenu sans fiche, que la corbeille ne
    /// montre pas : elle se défait en jetant de nouveau.
    Restauration,
}

impl Sorte {
    pub(crate) fn de(demande: &Demande) -> Self {
        match demande {
            Demande::Copier { .. } => Self::Copie,
            Demande::Deplacer { sources, .. } if sources.iter().any(|s| est_jete(s)) => {
                Self::Restauration
            }
            Demande::Deplacer { .. } => Self::Deplacement,
            Demande::Corbeille { .. } => Self::Corbeille,
            Demande::Supprimer { .. } => Self::Suppression,
            Demande::Renommer { .. } => Self::Renommage,
            Demande::RenommerEnLot { .. } | Demande::Inverse(Inverse::RenommerEnLot { .. }) => {
                Self::RenommageEnLot
            }
            // Des éléments apparaissent, et Ctrl+Z les jette, comme une copie.
            Demande::Compresser { .. } | Demande::Extraire { .. } => Self::Copie,
            Demande::Creer { .. } => Self::Creation,
            // Rien n'y mène : `operations::menee_ailleurs` les a rendues.
            Demande::Distante(_) => Self::Copie,
            Demande::Inverse(Inverse::RenommageDistant { .. }) => Self::Renommage,
            Demande::Inverse(Inverse::Corbeille(_)) => Self::Corbeille,
            Demande::Inverse(Inverse::Deplacer(_)) => Self::Deplacement,
            Demande::Inverse(Inverse::Restaurer(_)) => Self::Restauration,
        }
    }
}

/// Ce qu'une opération a fait, nourri élément par élément (par le puits, ou par un test) : les éléments
/// demandés, et ceux d'un dossier fondu dans un autre. Les échecs, les éléments laissés de côté et les
/// départs comptent à toute profondeur.
#[derive(Debug)]
pub(crate) struct Recolte {
    sorte: Sorte,
    copies: Vec<PathBuf>,
    paires: Vec<(PathBuf, PathBuf)>,
    corbeille: Vec<ALaCorbeille>,
    effaces: Vec<PathBuf>,
    /// Chacune avec l'élément dont elle parle, si Windows ne l'a pas trouvé.
    erreurs: Vec<(Option<PathBuf>, String)>,
    disparues: Vec<PathBuf>,
    crees: Vec<PathBuf>,
    fusions: Vec<PathBuf>,
    en_deux: Vec<(PathBuf, PathBuf)>,
    douteux: Vec<PathBuf>,
    departs_douteux: Vec<PathBuf>,
    perdus: Vec<PathBuf>,
    sautes: usize,
    deja_la: usize,
    tus: usize,
    liens_non_copies: usize,
    liens_perdus: usize,
    avance: bool,
    annulee: bool,
}

impl Recolte {
    pub(crate) fn new(sorte: Sorte) -> Self {
        Self {
            sorte,
            copies: Vec::new(),
            paires: Vec::new(),
            corbeille: Vec::new(),
            effaces: Vec::new(),
            erreurs: Vec::new(),
            disparues: Vec::new(),
            crees: Vec::new(),
            fusions: Vec::new(),
            en_deux: Vec::new(),
            douteux: Vec::new(),
            departs_douteux: Vec::new(),
            perdus: Vec::new(),
            sautes: 0,
            deja_la: 0,
            tus: 0,
            liens_non_copies: 0,
            liens_perdus: 0,
            avance: false,
            annulee: false,
        }
    }

    pub(crate) fn sorte(&self) -> Sorte {
        self.sorte
    }

    /// Une copie est apparue.
    pub(crate) fn copie(&mut self, nouveau: PathBuf) {
        self.crees.push(nouveau.clone());
        self.copies.push(nouveau);
    }

    /// Un élément a été déplacé, ou restauré.
    pub(crate) fn deplace(&mut self, avant: PathBuf, apres: PathBuf) {
        self.crees.push(apres.clone());
        self.paires.push((avant, apres));
    }

    /// Un élément demandé a été fusionné à un dossier qui existait déjà : il est montré à son
    /// arrivée, mais n'entre pas dans `faite` (Ctrl+Z toucherait à ce qu'il contenait avant). Au fond d'un
    /// autre (`sommet` faux), il ne se montre pas.
    pub(crate) fn fusion(&mut self, dossier: PathBuf, sommet: bool) {
        if sommet {
            self.crees.push(dossier);
        } else {
            self.fusions.push(dossier);
        }
    }

    /// Un élément contenu dans un dossier fusionné a été créé par la copie : Ctrl+Z le défait,
    /// mais il n'est pas montré à l'arrivée (il n'est pas dans le dossier visé).
    pub(crate) fn copie_dans_une_fusion(&mut self, nouveau: PathBuf) {
        self.copies.push(nouveau);
    }

    /// Un élément contenu dans un dossier fusionné a été déplacé (voir
    /// [`Recolte::copie_dans_une_fusion`]).
    pub(crate) fn deplace_dans_une_fusion(&mut self, avant: PathBuf, apres: PathBuf) {
        self.paires.push((avant, apres));
    }

    /// Voir `Bilan::en_deux`.
    pub(crate) fn en_deux(&mut self, depart: PathBuf, arrivee: PathBuf) {
        self.en_deux.push((depart, arrivee));
    }

    /// Un élément a été renommé.
    pub(crate) fn renomme(&mut self, avant: PathBuf, apres: PathBuf) {
        self.deplace(avant, apres);
    }

    /// Un élément a été créé.
    pub(crate) fn cree(&mut self, chemin: PathBuf) {
        self.copie(chemin);
    }

    /// Un élément est allé à la corbeille : `dans_la_corbeille` est le nom d'analyse que Windows
    /// lui donne (son fichier `$R…`), s'il en a donné un. Seule une mise à la corbeille récolte ;
    /// un effacement définitif demandé ne laisse rien.
    ///
    /// Sans nom, l'élément ne peut pas être noté pour Ctrl+Z : le bilan dit où le retrouver, au lieu de
    /// proposer une restauration qui échouerait.
    pub(crate) fn mis_a_la_corbeille(
        &mut self,
        origine: PathBuf,
        dans_la_corbeille: Option<PathBuf>,
    ) {
        if self.sorte != Sorte::Corbeille {
            return;
        }
        match dans_la_corbeille {
            Some(dans_la_corbeille) => self.corbeille.push(ALaCorbeille {
                origine,
                dans_la_corbeille,
            }),
            None => self.erreur(format!(
                "{} est dans la corbeille, mais Récif ne sait pas l'y retrouver : \
                 restaurez-le depuis la corbeille de Windows.",
                citer(&nom_affiche(&origine))
            )),
        }
    }

    /// Une mise à la corbeille a effacé un élément pour de bon (Windows ne pouvait pas l'y
    /// mettre) : il va dans `effaces`, pas dans `faite`. Un effacement définitif demandé ne
    /// laisse rien.
    pub(crate) fn efface_pour_de_bon(&mut self, origine: PathBuf) {
        if self.sorte == Sorte::Corbeille {
            self.effaces.push(origine);
        }
    }

    /// Un élément a échoué : « « nom » : message », le nom cité (`citation::citer`).
    pub(crate) fn echec(&mut self, introuvable: Option<&Path>, nom: &str, message: &str) {
        let introuvable = introuvable.map(Path::to_path_buf);
        (self.erreurs).push((introuvable, format!("{} : {message}", citer(nom))));
    }

    /// `message` prend la place des éléments que Windows n'a pas trouvés dans `dossier`, lui compris. Un fichier occupé
    /// se dit toujours.
    pub(crate) fn dire_a_la_place(&mut self, dossier: &Path, message: String) {
        let ailleurs = |element: &Option<PathBuf>| {
            (element.as_deref()).is_none_or(|element| !est_dans(element, dossier))
        };
        self.erreurs.retain(|(element, _)| ailleurs(element));
        self.erreur(message);
    }

    /// Une erreur déjà rédigée.
    pub(crate) fn erreur(&mut self, message: String) {
        self.erreurs.push((None, message));
    }

    /// Une source demandée n'existait plus à sa mise en file (son erreur est notée à part).
    pub(crate) fn disparue(&mut self, source: PathBuf) {
        self.disparues.push(source);
    }

    /// Un élément est arrivé sur un autre sans qu'on sache s'il l'a remplacé ; `depart` : d'où il est parti, s'il a été
    /// déplacé.
    pub(crate) fn douteux(&mut self, depart: Option<PathBuf>, chemin: PathBuf) {
        self.departs_douteux.extend(depart);
        self.douteux.push(chemin);
    }

    /// Un fichier a disparu sous un remplacement qui n'a pas abouti.
    pub(crate) fn perdu(&mut self, chemin: PathBuf) {
        self.perdus.push(chemin);
    }

    /// Un élément a été laissé de côté, sans erreur.
    pub(crate) fn saute(&mut self) {
        self.sautes += 1;
    }

    /// Un élément à déplacer était déjà dans le dossier visé.
    pub(crate) fn deja_la(&mut self) {
        self.deja_la += 1;
    }

    /// L'opération finie, `combien` éléments demandés dont Windows n'a rien dit de sûr.
    pub(crate) fn tus(&mut self, combien: usize) {
        self.tus = combien;
    }

    /// Voir `Bilan::liens_non_copies`.
    pub(crate) fn liens_non_copies(&mut self, combien: usize) {
        self.liens_non_copies = combien;
    }

    /// Voir `Bilan::liens_perdus`.
    pub(crate) fn liens_perdus(&mut self, combien: usize) {
        self.liens_perdus = combien;
    }

    /// Un élément, demandé ou au fond d'un dossier, dit parti de `depart` ; `disparu` lit le disque, une
    /// fois au plus tant que rien n'est vraiment parti. Entre deux volumes, Windows annonce un dossier
    /// avant son contenu : il est encore là, et ne compte pas.
    pub(crate) fn quitte(&mut self, depart: &Path, disparu: impl Fn(&Path) -> bool) {
        self.avance = self.avance || disparu(depart);
    }

    pub(crate) fn nombre_d_erreurs(&self) -> usize {
        self.erreurs.len()
    }

    /// L'opération a été arrêtée.
    pub(crate) fn annuler(&mut self) {
        self.annulee = true;
    }

    pub(crate) fn est_annulee(&self) -> bool {
        self.annulee
    }

    pub(crate) fn bilan(mut self) -> Bilan {
        let faite = match self.sorte {
            Sorte::Copie => (!self.copies.is_empty()).then(|| Faite::Copie {
                copies: std::mem::take(&mut self.copies),
            }),
            Sorte::Deplacement => (!self.paires.is_empty()).then(|| Faite::Deplacement {
                paires: std::mem::take(&mut self.paires),
            }),
            Sorte::Renommage => self
                .paires
                .pop()
                .map(|(avant, apres)| Faite::Renommage { avant, apres }),
            Sorte::RenommageEnLot => (!self.paires.is_empty()).then(|| Faite::RenommageEnLot {
                paires: std::mem::take(&mut self.paires),
            }),
            Sorte::Creation => self.copies.pop().map(|chemin| Faite::Creation { chemin }),
            Sorte::Corbeille => (!self.corbeille.is_empty()).then(|| Faite::Corbeille {
                elements: std::mem::take(&mut self.corbeille),
            }),
            Sorte::Restauration => (!self.paires.is_empty()).then(|| Faite::Restauration {
                paires: std::mem::take(&mut self.paires),
            }),
            Sorte::Suppression => None,
        };
        Bilan {
            faite,
            annulee: self.annulee,
            erreurs: self.erreurs.into_iter().map(|(_, dite)| dite).collect(),
            crees: self.crees,
            en_deux: self.en_deux,
            douteux: self.douteux,
            perdus: self.perdus,
            effaces: self.effaces,
            disparues: self.disparues,
            sautes: self.sautes,
            deja_la: self.deja_la,
            tus: self.tus,
            liens_non_copies: self.liens_non_copies,
            liens_perdus: self.liens_perdus,
            avance: self.avance,
            // La fin de l'opération dit s'il y a de nouveau quelque chose.
            repris: self.departs_douteux,
            fusions: self.fusions,
            ..Bilan::default()
        }
    }
}

/// Les éléments demandés, tels que Windows les nomme : ses événements arrivent aussi pour
/// chaque élément contenu dans un dossier copié, déplacé ou effacé, que la récolte ignore.
#[derive(Debug, Default)]
pub(crate) struct Sommets(HashSet<OsString>);

impl Sommets {
    pub(crate) fn ajouter(&mut self, chemin: &Path) {
        self.0.insert(cle(chemin));
    }

    pub(crate) fn contient(&self, chemin: &Path) -> bool {
        self.0.contains(&cle(chemin))
    }

    pub(crate) fn nombre(&self) -> usize {
        self.0.len()
    }
}

/// La clé d'un chemin sans casse, comme `meme_chemin` : un chemin qui n'est pas de l'Unicode
/// valide garde sa casse (le replier confondrait des noms différents).
pub(crate) fn cle(chemin: &Path) -> OsString {
    match chemin.to_str() {
        Some(texte) => texte
            .chars()
            .flat_map(char::to_lowercase)
            .collect::<String>()
            .into(),
        None => chemin.as_os_str().to_owned(),
    }
}

/// Ce qu'on sait d'un élément présent sur le disque (son absence est `None`, à part).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Trace {
    /// Un dossier, ou un lien vers un dossier (jonction, lien symbolique) : s'y fusionner ne le
    /// crée pas.
    Dossier,
    /// Un fichier ordinaire, avec sa date d'écriture et sa taille.
    Fichier(Option<SystemTime>, u64),
    /// Un lien vers un fichier, ou un autre point d'analyse : jamais pris pour remplacé.
    Lien,
    /// Là, mais illisible (accès refusé, partage réseau qui hoquette, effacement en cours…) :
    /// compte comme existant, jamais pris pour créé ni pour remplacé.
    Illisible,
}

/// Ce qu'une copie ou un déplacement prévoyait pour un élément suivi, vu dans son `Pre*`, avant
/// que Windows n'agisse : sa destination, et ce qui s'y trouvait déjà.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Prevu {
    pub(crate) destination: PathBuf,
    /// `None` : la destination n'existait pas (introuvable, et non seulement illisible).
    pub(crate) avant: Option<Trace>,
}

/// Ce qu'est devenu un élément suivi d'une copie ou d'un déplacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Issue {
    /// Créé par l'opération (un fichier qui en remplace un autre compris) : Ctrl+Z le défait.
    Cree,
    /// Fusionné à un dossier qui existait déjà : ce qu'il contenait avant reste hors de
    /// `faite` ; ses éléments sont suivis à leur tour.
    Fusion,
    /// Ignoré, déjà fait, ou d'une issue inconnue : rien à défaire.
    Aucune,
}

/// Les codes de réussite après lesquels l'élément est bien à sa place : `S_OK`, et ceux
/// relevés sur Windows 11 (`DONT_PROCESS_CHILDREN` pour un déplacement d'un
/// bloc, `NOT_HANDLED` pour un dossier déplacé élément par élément, `MERGE`), ou que la
/// documentation donne pour un conflit résolu (`KEEP_BOTH`, `COLLISIONRESOLVED`). Un autre code
/// de réussite (`USER_IGNORED`, `ALREADY_DONE`, `PENDING`…) ne crée rien.
const ISSUES_FAITES: [HRESULT; 6] = [
    S_OK,
    COPYENGINE_S_DONT_PROCESS_CHILDREN,
    COPYENGINE_S_NOT_HANDLED,
    COPYENGINE_S_MERGE,
    COPYENGINE_S_KEEP_BOTH,
    COPYENGINE_S_COLLISIONRESOLVED,
];

/// Vrai si, après un `Post*` de réussite (`hr`), l'élément n'est pas à sa place : laissé de côté.
pub(crate) fn est_saute(hr: HRESULT, a_un_nouvel_element: bool) -> bool {
    !(a_un_nouvel_element && ISSUES_FAITES.contains(&hr))
}

/// Ce qu'est devenu un élément suivi dont le `Post*` est une réussite (`hr`), d'après le
/// nouvel élément que Windows rend (et sa trace sur le disque, `apres`), et ce que son `Pre*`
/// prévoyait. Le code seul ne suffit pas : sous « Oui pour tout », un dossier fusionné rend
/// `S_OK` (copie) ou `NOT_HANDLED` (déplacement), avec le dossier qui existait déjà pour
/// nouvel élément.
///
/// Dans le doute, rien n'entre dans `faite` : sur une destination qui existait (ou ne se
/// lisait pas), seul un fichier ordinaire remplacé par un fichier ordinaire qui a changé (date
/// d'écriture ou taille), sous `S_OK` ou `DONT_PROCESS_CHILDREN`, est compté comme créé ; un
/// dossier y est une fusion ; tout le reste (inchangé, lien, illisible, disparu) n'est rien.
pub(crate) fn issue(
    hr: HRESULT,
    nouveau: Option<&Path>,
    apres: Option<Trace>,
    prevu: &Prevu,
) -> Issue {
    let Some(nouveau) = nouveau else {
        return Issue::Aucune;
    };
    if !ISSUES_FAITES.contains(&hr) {
        return Issue::Aucune;
    }
    if hr == COPYENGINE_S_MERGE {
        return Issue::Fusion;
    }
    let deja_la = prevu.avant.is_some() && meme_chemin(nouveau, &prevu.destination);
    if !deja_la {
        return Issue::Cree;
    }
    let remplacement = hr == S_OK || hr == COPYENGINE_S_DONT_PROCESS_CHILDREN;
    match (prevu.avant, apres) {
        (_, Some(Trace::Dossier)) => Issue::Fusion,
        (Some(avant @ Trace::Fichier(..)), Some(apres @ Trace::Fichier(..)))
            if remplacement && avant != apres =>
        {
            Issue::Cree
        }
        _ => Issue::Aucune,
    }
}

/// Toutes les sources et destinations d'une demande : sources, dossier visé, élément renommé et
/// son nouveau chemin, dossier et chemin d'un élément créé, les deux bouts d'un déplacement
/// inverse, l'origine d'un élément à restaurer, les deux noms de chaque élément renommé en lot, l'archive et ce
/// qu'elle réunit, ou là où elle s'extrait ; d'une demande distante, ce qu'elle touche sur ce PC.
pub fn chemins_de(demande: &Demande) -> Vec<PathBuf> {
    match demande {
        Demande::Copier { sources, dossier } | Demande::Deplacer { sources, dossier } => {
            sources.iter().chain([dossier]).cloned().collect()
        }
        Demande::Corbeille { cibles }
        | Demande::Supprimer { cibles }
        | Demande::Inverse(Inverse::Corbeille(cibles)) => cibles.clone(),
        Demande::Renommer { chemin, nom } => {
            vec![chemin.clone(), voisin(chemin, nom)]
        }
        Demande::Creer { dossier, nom, .. } => vec![dossier.clone(), dossier.join(nom)],
        Demande::Compresser { sources, archive } => {
            sources.iter().chain([archive]).cloned().collect()
        }
        Demande::Extraire { archive, dossier } => vec![archive.clone(), dossier.clone()],
        Demande::RenommerEnLot { paires }
        | Demande::Inverse(Inverse::Deplacer(paires) | Inverse::RenommerEnLot { paires }) => paires
            .iter()
            .flat_map(|(de, vers)| [de.clone(), vers.clone()])
            .collect(),
        Demande::Inverse(Inverse::Restaurer(elements)) => {
            elements.iter().map(|e| e.origine.clone()).collect()
        }
        Demande::Distante(demande) => match demande {
            DemandeDistante::Rapporter { dossier, .. } => vec![dossier.clone()],
            DemandeDistante::Envoyer { sources, .. } => sources.clone(),
            DemandeDistante::Creer { .. }
            | DemandeDistante::Renommer { .. }
            | DemandeDistante::Deplacer { .. }
            | DemandeDistante::Supprimer { .. } => Vec::new(),
        },
        Demande::Inverse(Inverse::RenommageDistant { .. }) => Vec::new(),
    }
}

/// D'où partent les éléments demandés, dans l'ordre : rien pour une copie, une création ou une archive, qui ne
/// les retirent pas ; pour une restauration, leur nom dans la corbeille. Une demande distante ne retire rien de ce PC
/// (voir [`departs_distants`]).
pub fn departs(demande: &Demande) -> Vec<PathBuf> {
    match demande {
        Demande::Copier { .. }
        | Demande::Creer { .. }
        | Demande::Compresser { .. }
        | Demande::Extraire { .. }
        | Demande::Distante(_)
        | Demande::Inverse(Inverse::RenommageDistant { .. }) => Vec::new(),
        Demande::Deplacer { sources, .. } => sources.clone(),
        Demande::Corbeille { cibles }
        | Demande::Supprimer { cibles }
        | Demande::Inverse(Inverse::Corbeille(cibles)) => cibles.clone(),
        Demande::Renommer { chemin, .. } => vec![chemin.clone()],
        Demande::RenommerEnLot { paires }
        | Demande::Inverse(Inverse::Deplacer(paires) | Inverse::RenommerEnLot { paires }) => {
            paires.iter().map(|(de, _)| de.clone()).collect()
        }
        Demande::Inverse(Inverse::Restaurer(elements)) => (elements.iter())
            .map(|e| e.dans_la_corbeille.clone())
            .collect(),
    }
}

/// D'où partent, chez un hôte distant, les éléments demandés, dans l'ordre : ceux d'un renommage, d'un déplacement, d'une
/// suppression, ou du Ctrl+Z des deux premiers.
pub fn departs_distants(demande: &Demande) -> Vec<LieuDistant> {
    match demande {
        Demande::Distante(
            DemandeDistante::Deplacer { de, noms, .. }
            | DemandeDistante::Supprimer { de, noms, .. },
        ) => noms.iter().map(|nom| de.joindre(nom)).collect(),
        Demande::Distante(DemandeDistante::Renommer { dans, nom, .. }) => vec![dans.joindre(nom)],
        Demande::Inverse(Inverse::RenommageDistant { paires }) => {
            paires.iter().map(|(de, _)| de.clone()).collect()
        }
        _ => Vec::new(),
    }
}

/// Le chemin de `chemin` une fois renommé en `nom`.
pub(crate) fn voisin(chemin: &Path, nom: &std::ffi::OsStr) -> PathBuf {
    chemin
        .parent()
        .map_or_else(|| PathBuf::from(nom), |parent| parent.join(nom))
}

/// Le premier chemin de la demande (dans l'ordre de [`chemins_de`]) qui n'est pas sous
/// `racine` : composants comparés sans casse, après `std::path::absolute` (qui résout `..`).
pub fn hors_de_la_racine(demande: &Demande, racine: &Path) -> Option<PathBuf> {
    chemins_de(demande)
        .into_iter()
        .find(|chemin| !sous_la_racine(chemin, racine))
}

/// Vrai si `chemin` est `racine` ou dessous, comme [`hors_de_la_racine`] les compare.
pub(crate) fn sous_la_racine(chemin: &Path, racine: &Path) -> bool {
    est_dans(&absolu(chemin), &absolu(racine))
}

fn absolu(chemin: &Path) -> PathBuf {
    std::path::absolute(chemin).unwrap_or_else(|_| chemin.to_path_buf())
}

/// Le nom d'un chemin pour un message (le chemin entier s'il n'a pas de nom : une racine).
pub(crate) fn nom_affiche(chemin: &Path) -> String {
    chemin
        .file_name()
        .unwrap_or(chemin.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// Les dossiers qui manquent pour que `dossier` existe, du plus haut au plus bas : ceux sous le
/// dossier existant le plus proche (`existe` dit ce qui existe).
pub(crate) fn dossiers_manquants(dossier: &Path, existe: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut manquants: Vec<PathBuf> = dossier
        .ancestors()
        .take_while(|d| !d.as_os_str().is_empty() && !existe(d))
        .map(Path::to_path_buf)
        .collect();
    manquants.reverse();
    manquants
}

/// Le bilan d'une opération qui sort de sa racine (`Options::racine`) : elle ne se fait pas.
pub(crate) fn refus_hors_de_la_racine(demande: &Demande, options: &Options) -> Option<Bilan> {
    let chemin = hors_de_la_racine(demande, options.racine.as_deref()?)?;
    Some(Bilan {
        erreurs: vec![format!("Hors de la racine d'essai : {}", chemin.display())],
        ..Bilan::default()
    })
}

/// Le bilan d'un renommage en lot dont un chemin a un nom que Windows change : tout reste. Les autres demandes le
/// voient élément par élément (`mise_en_file`), et une archive lit et écrit ces noms à la lettre.
pub(crate) fn refus_d_un_nom_change(demande: &Demande) -> Option<Bilan> {
    let (Demande::RenommerEnLot { .. } | Demande::Inverse(Inverse::RenommerEnLot { .. })) = demande
    else {
        return None;
    };
    let chemins = chemins_de(demande);
    let raison = (chemins.iter()).find_map(|chemin| raison_du_nom_change(chemin))?;
    Some(Bilan {
        erreurs: vec![raison],
        restes: departs(demande),
        ..Bilan::default()
    })
}

/// Le garde-fou des essais : panique (« hors du dossier temporaire ») si l'opération n'a pas
/// de racine, si sa racine n'est pas strictement sous le dossier temporaire, ou si l'un de ses
/// chemins sort de sa racine ; et si elle met à la corbeille de Windows sans que personne n'ait
/// promis de l'en retirer. Lit le disque (les vrais noms des deux dossiers) : essais seulement.
#[cfg(any(test, feature = "garde-essais"))]
pub(crate) fn garde_des_essais(demande: &Demande, options: &Options) {
    let Some(racine) = options.racine.as_deref() else {
        panic!("opération d'essai sans racine : hors du dossier temporaire");
    };
    let reel = |dossier: &Path| {
        std::fs::canonicalize(dossier).unwrap_or_else(|e| {
            panic!(
                "{} illisible ({e}) : hors du dossier temporaire",
                dossier.display()
            )
        })
    };
    let temporaire = reel(&std::env::temp_dir());
    let racine_reelle = reel(racine);
    assert!(
        est_dans(&racine_reelle, &temporaire)
            && racine_reelle.components().count() > temporaire.components().count(),
        "racine d'essai {} hors du dossier temporaire",
        racine.display()
    );
    if let Some(chemin) = hors_de_la_racine(demande, racine) {
        panic!(
            "chemin d'essai {} hors du dossier temporaire (racine {})",
            chemin.display(),
            racine.display()
        );
    }
    assert!(
        options.ramasse || Sorte::de(demande) != Sorte::Corbeille,
        "sans ramasseur, un essai ne met rien dans la corbeille de Windows"
    );
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn recolte_de_chaque_sorte() {
        let mut copie = Recolte::new(Sorte::Copie);
        copie.copie(p(r"C:\b\x"));
        copie.copie(p(r"C:\b\y"));
        let bilan = copie.bilan();
        assert_eq!(
            bilan.faite,
            Some(Faite::Copie {
                copies: vec![p(r"C:\b\x"), p(r"C:\b\y")]
            })
        );
        assert_eq!(bilan.crees, vec![p(r"C:\b\x"), p(r"C:\b\y")]);

        let mut renommage = Recolte::new(Sorte::Renommage);
        renommage.renomme(p(r"C:\a\x"), p(r"C:\a\z"));
        let bilan = renommage.bilan();
        assert_eq!(
            bilan.faite,
            Some(Faite::Renommage {
                avant: p(r"C:\a\x"),
                apres: p(r"C:\a\z")
            })
        );
        assert_eq!(bilan.crees, vec![p(r"C:\a\z")]);

        let mut creation = Recolte::new(Sorte::Creation);
        creation.cree(p(r"C:\a\N"));
        assert_eq!(
            creation.bilan().faite,
            Some(Faite::Creation {
                chemin: p(r"C:\a\N")
            })
        );

        let mut restauration = Recolte::new(Sorte::Restauration);
        let paire = (p(r"C:\$Recycle.Bin\S\$R1.txt"), p(r"C:\a\x.txt"));
        restauration.deplace(paire.0.clone(), paire.1.clone());
        assert_eq!(
            restauration.bilan(),
            Bilan {
                crees: vec![p(r"C:\a\x.txt")],
                faite: Some(Faite::Restauration {
                    paires: vec![paire]
                }),
                ..Bilan::default()
            }
        );

        // Rien de fait : aucune `Faite`, même pour une sorte à un seul élément.
        for sorte in [
            Sorte::Copie,
            Sorte::Deplacement,
            Sorte::Renommage,
            Sorte::Creation,
            Sorte::Corbeille,
            Sorte::Restauration,
        ] {
            assert_eq!(Recolte::new(sorte).bilan(), Bilan::default(), "{sorte:?}");
        }
    }

    #[test]
    fn issue_d_un_element_copie_ou_deplace() {
        use Issue::{Aucune, Cree, Fusion};
        use windows::Win32::UI::Shell::{
            COPYENGINE_S_ALREADY_DONE, COPYENGINE_S_PENDING, COPYENGINE_S_USER_IGNORED,
        };
        let d = p(r"C:\b\d");
        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let ancien = Trace::Fichier(Some(t0), 5);
        let neuf_f = Trace::Fichier(Some(t0 + Duration::from_secs(60)), 9);
        let prevu = |avant| Prevu {
            destination: d.clone(),
            avant,
        };
        let (rien_avant, dossier_avant, fichier_avant) = (
            prevu(None),
            prevu(Some(Trace::Dossier)),
            prevu(Some(ancien)),
        );
        let i = |hr, nouveau: &Path, apres: Trace, prevu: &Prevu| {
            issue(hr, Some(nouveau), Some(apres), prevu)
        };
        let dossier = Trace::Dossier;
        // Créés : copie (S_OK), déplacement d'un bloc (DONT_PROCESS_CHILDREN), dossier déplacé
        // élément par élément vers un autre volume (NOT_HANDLED), conflit renommé.
        assert_eq!(i(S_OK, &d, neuf_f, &rien_avant), Cree);
        let dpc = COPYENGINE_S_DONT_PROCESS_CHILDREN;
        assert_eq!(i(dpc, &d, dossier, &rien_avant), Cree);
        assert_eq!(i(COPYENGINE_S_NOT_HANDLED, &d, dossier, &rien_avant), Cree);
        let renomme = p(r"C:\b\d (2)");
        let resolu = COPYENGINE_S_COLLISIONRESOLVED;
        assert_eq!(i(resolu, &renomme, dossier, &dossier_avant), Cree);
        assert_eq!(
            i(S_OK, &p(r"C:\b\d - Copie"), dossier, &dossier_avant),
            Cree
        );
        // Fusionnés, quel que soit le code (S_OK en copie, NOT_HANDLED en déplacement sous
        // « Oui pour tout », MERGE sinon), sans casse.
        assert_eq!(i(S_OK, &d, dossier, &dossier_avant), Fusion);
        let casse = p(r"c:\B\D");
        assert_eq!(
            i(COPYENGINE_S_NOT_HANDLED, &casse, dossier, &dossier_avant),
            Fusion
        );
        assert_eq!(i(COPYENGINE_S_MERGE, &d, dossier, &rien_avant), Fusion);
        // Un fichier remplacé (il a changé) est créé par l'opération ; d'une autre issue, ou
        // inchangé (ignoré, même rendu S_OK), il ne l'est pas.
        assert_eq!(i(S_OK, &d, neuf_f, &fichier_avant), Cree);
        assert_eq!(i(dpc, &d, neuf_f, &fichier_avant), Cree);
        assert_eq!(
            i(COPYENGINE_S_NOT_HANDLED, &d, neuf_f, &fichier_avant),
            Aucune
        );
        assert_eq!(i(S_OK, &d, ancien, &fichier_avant), Aucune);
        // Ignoré (« garder le plus récent » : USER_IGNORED, élément nul), déjà fait ou en
        // attente : rien.
        let ignore = COPYENGINE_S_USER_IGNORED;
        assert_eq!(issue(ignore, None, None, &fichier_avant), Aucune);
        assert_eq!(i(ignore, &d, ancien, &fichier_avant), Aucune);
        assert_eq!(
            i(COPYENGINE_S_ALREADY_DONE, &d, neuf_f, &rien_avant),
            Aucune
        );
        assert_eq!(i(COPYENGINE_S_PENDING, &d, neuf_f, &rien_avant), Aucune);

        // Une destination illisible au `Pre*` compte comme existante : `b\d` illisible puis
        // fusionné n'entre pas dans `faite`, ni un fichier qu'on ne pouvait pas comparer.
        let illisible_avant = prevu(Some(Trace::Illisible));
        let nh = COPYENGINE_S_NOT_HANDLED;
        assert_eq!(i(S_OK, &d, dossier, &illisible_avant), Fusion);
        assert_eq!(i(nh, &d, dossier, &illisible_avant), Fusion);
        assert_eq!(i(S_OK, &d, neuf_f, &illisible_avant), Aucune);
        assert_eq!(i(dpc, &d, neuf_f, &illisible_avant), Aucune);
        // Sur une destination qui existait, un nouvel élément disparu ou illisible au `Post*`
        // n'est rien.
        for avant in [&dossier_avant, &fichier_avant, &illisible_avant] {
            for hr in [S_OK, dpc, nh] {
                assert_eq!(issue(hr, Some(&d), None, avant), Aucune);
                assert_eq!(i(hr, &d, Trace::Illisible, avant), Aucune);
            }
        }
        // Un lien n'est jamais pris pour remplacé ; un lien vers un dossier est un dossier
        // (`trace` le range ainsi) : on s'y fusionne.
        let lien_avant = prevu(Some(Trace::Lien));
        assert_eq!(i(S_OK, &d, neuf_f, &lien_avant), Aucune);
        assert_eq!(i(S_OK, &d, Trace::Lien, &fichier_avant), Aucune);
        assert_eq!(i(S_OK, &d, Trace::Lien, &lien_avant), Aucune);
        assert_eq!(i(S_OK, &d, dossier, &lien_avant), Fusion);
        // Un dossier là où était un fichier, ou l'inverse : rien de créé.
        assert_eq!(i(S_OK, &d, dossier, &fichier_avant), Fusion);
        assert_eq!(i(S_OK, &d, neuf_f, &dossier_avant), Aucune);
    }

    #[test]
    fn fusion_et_elements_contenus() {
        let mut copie = Recolte::new(Sorte::Copie);
        copie.fusion(p(r"C:\b\d"), true);
        copie.copie_dans_une_fusion(p(r"C:\b\d\x"));
        let bilan = copie.bilan();
        assert_eq!(
            bilan.faite,
            Some(Faite::Copie {
                copies: vec![p(r"C:\b\d\x")]
            })
        );
        assert_eq!(bilan.crees, vec![p(r"C:\b\d")]);

        let mut deplacement = Recolte::new(Sorte::Deplacement);
        deplacement.fusion(p(r"C:\b\d"), true);
        assert_eq!(deplacement.bilan().faite, None);
        let mut deplacement = Recolte::new(Sorte::Deplacement);
        deplacement.deplace_dans_une_fusion(p(r"C:\a\d\x"), p(r"C:\b\d\x"));
        assert_eq!(
            deplacement.bilan().faite,
            Some(Faite::Deplacement {
                paires: vec![(p(r"C:\a\d\x"), p(r"C:\b\d\x"))]
            })
        );
    }

    #[test]
    fn un_effacement_demande_ne_laisse_rien() {
        let mut suppression = Recolte::new(Sorte::Suppression);
        suppression.efface_pour_de_bon(p(r"C:\a\x"));
        suppression.mis_a_la_corbeille(p(r"C:\a\y"), Some(r"C:\$Recycle.Bin\S\$R1".into()));
        suppression.mis_a_la_corbeille(p(r"C:\a\z"), None);
        assert_eq!(suppression.bilan(), Bilan::default());
    }

    #[test]
    fn a_la_corbeille_sous_un_nom_casse_ou_sans_nom() {
        use std::os::windows::ffi::OsStringExt;
        // Le `$R…` garde l'extension d'origine, moitié de paire isolée comprise.
        let nom = b"$R1.".map(u16::from);
        let hors_unicode = PathBuf::from(OsString::from_wide(&[&nom[..], &[0xD800]].concat()));
        let mut corbeille = Recolte::new(Sorte::Corbeille);
        corbeille.mis_a_la_corbeille(p(r"C:\a\x.t"), Some(hors_unicode.clone()));
        corbeille.mis_a_la_corbeille(p(r"C:\a\y.txt"), None);
        let bilan = corbeille.bilan();
        let elements = vec![ALaCorbeille {
            origine: p(r"C:\a\x.t"),
            dans_la_corbeille: hors_unicode,
        }];
        assert_eq!(bilan.faite, Some(Faite::Corbeille { elements }));
        assert!(bilan.effaces.is_empty());
        assert_eq!(
            bilan.erreurs,
            [format!(
                "{} est dans la corbeille, mais Récif ne sait pas l'y retrouver : \
                 restaurez-le depuis la corbeille de Windows.",
                citer("y.txt")
            )]
        );
    }

    #[test]
    fn dossiers_a_recreer() {
        let existe = |d: &Path| [p(r"C:\"), p(r"C:\a")].iter().any(|e| e == d);
        assert_eq!(
            dossiers_manquants(Path::new(r"C:\a\b\c"), existe),
            vec![p(r"C:\a\b"), p(r"C:\a\b\c")]
        );
        assert!(dossiers_manquants(Path::new(r"C:\a"), existe).is_empty());
        // Un volume absent manque aussi : sa création échouera.
        assert_eq!(
            dossiers_manquants(Path::new(r"Q:\x"), existe),
            vec![p(r"Q:\"), p(r"Q:\x")]
        );
        assert!(sous_la_racine(Path::new(r"c:\A\b"), Path::new(r"C:\a")));
        assert!(!sous_la_racine(Path::new(r"C:\a\..\b"), Path::new(r"C:\a")));
    }

    #[test]
    fn erreurs_et_annulation() {
        let mut recolte = Recolte::new(Sorte::Copie);
        assert_eq!(recolte.nombre_d_erreurs(), 0);
        recolte.echec(None, "x.txt", "Accès refusé.");
        recolte.erreur(format!("{} n'existe plus.", citer("y.txt")));
        recolte.annuler();
        let bilan = recolte.bilan();
        assert_eq!(
            bilan.erreurs,
            vec![
                format!("{} : Accès refusé.", citer("x.txt")),
                format!("{} n'existe plus.", citer("y.txt"))
            ]
        );
        assert!(bilan.annulee);
    }

    #[test]
    fn une_erreur_en_remplace_d_autres() {
        let mut recolte = Recolte::new(Sorte::Suppression);
        for element in [r"C:\d\p", r"C:\d\P\a", r"C:\d\pa"] {
            recolte.echec(Some(Path::new(element)), element, "Introuvable.");
        }
        recolte.echec(None, r"C:\d\p\b", "Occupé.");
        recolte.erreur("une autre".into());
        recolte.dire_a_la_place(Path::new(r"C:\d\p"), "la bonne".into());
        let reste = format!("{} : Introuvable.", citer(r"C:\d\pa"));
        let occupe = format!("{} : Occupé.", citer(r"C:\d\p\b"));
        assert_eq!(
            recolte.bilan().erreurs,
            [&*reste, &*occupe, "une autre", "la bonne"]
        );
    }

    #[test]
    fn sommets_sans_casse_sauf_hors_unicode() {
        use std::os::windows::ffi::OsStringExt;
        let mut sommets = Sommets::default();
        sommets.ajouter(Path::new(r"C:\Été\X.txt"));
        assert!(sommets.contient(Path::new(r"c:\été\x.TXT")));
        assert!(!sommets.contient(Path::new(r"C:\Été\X.txt\enfant")));

        let casse = |fin: u16| {
            PathBuf::from(OsString::from_wide(&[
                u16::from(b'C'),
                u16::from(b':'),
                u16::from(b'\\'),
                u16::from(b'A'),
                fin,
            ]))
        };
        sommets.ajouter(&casse(0xD800));
        assert!(sommets.contient(&casse(0xD800)));
        assert!(!sommets.contient(&casse(0xD801)));
    }
}
