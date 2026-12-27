//! Un dossier et ses sous-dossiers, chaque élément nommé par son chemin depuis lui : ses fichiers seuls pour
//! une vue à plat, tout ce qu'il contient pour une recherche.

use std::collections::{BTreeSet, VecDeque};
use std::ffi::{OsStr, OsString};
use std::io;
use std::ops::ControlFlow;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use recif_core::entree::{Entree, attr, sous_dossier};
use recif_core::noms::nom_que_windows_change;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, WIN32_FIND_DATAW,
};

use super::{ErreurListe, nom_trouve, parcourir, parcourir_tout, trouver, vers_entree};

/// Le bit d'une étiquette de point d'analyse qui dit « un autre nom d'autre chose »
/// (`IsReparseTagNameSurrogate`) : un lien ou une jonction l'a, un dossier de OneDrive non.
const AUTRE_NOM: u32 = 0x2000_0000;

/// `suite` se relit aussi au milieu d'un dossier, après ce nombre d'éléments.
const ENTRE_DEUX_REGARDS: usize = 256;

/// Ce qu'a donné la lecture d'un dossier à plat.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BilanAPlat {
    /// Les dossiers lus, par leur chemin depuis le dossier montré, qui est le chemin vide.
    /// Rangés : ceux qu'un dossier contient se suivent.
    pub dossiers: BTreeSet<OsString>,
    /// Les sous-dossiers que Windows n'a pas laissé lire en entier.
    pub illisibles: usize,
    /// Il y avait plus de fichiers que la limite.
    pub limite_atteinte: bool,
}

/// Un élément qui mène ailleurs (lien, jonction, dossier de montage) : le suivre montrerait deux
/// fois les mêmes fichiers, ou tournerait en rond.
pub(crate) fn est_un_lien(trouve: &WIN32_FIND_DATAW) -> bool {
    // `dwReserved0` n'est l'étiquette que d'un point d'analyse.
    trouve.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        && trouve.dwReserved0 & AUTRE_NOM != 0
}

fn est_un_dossier(trouve: &WIN32_FIND_DATAW) -> bool {
    trouve.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0
}

/// `nom` dans le dossier `sous`, depuis le dossier montré.
fn dans(sous: &OsStr, nom: &OsStr) -> OsString {
    Path::new(sous).join(nom).into_os_string()
}

/// Ce qu'un parcours rencontre dans le dossier `sous`.
enum Rencontre<'a> {
    Element(&'a WIN32_FIND_DATAW),
    /// Le dossier est fini ; `lu` : en partie au moins.
    Fin {
        lu: bool,
    },
}

/// Ce que le parcours fait ensuite.
enum Pas {
    Suivant,
    /// Lire aussi cet élément, un dossier, à son tour.
    Entrer,
    /// Le lire quand tout le reste est fini.
    EntrerApres,
    Arreter,
}

/// Ce que compte une descente.
#[derive(Default)]
struct Descente {
    /// Les sous-dossiers que Windows n'a pas laissé lire en entier.
    illisibles: usize,
    /// Les éléments protégés de Windows, jamais rendus.
    proteges: usize,
}

/// Parcourt `dossier` et les sous-dossiers où `visite` dit d'entrer, lui d'abord, puis niveau par niveau.
/// S'arrête quand `visite` le dit, ou dès que `suite` rend faux, lu à chaque dossier au moins : le dossier
/// en cours n'a alors pas de fin.
///
/// Seul l'échec de `dossier` est une erreur : un sous-dossier illisible est sauté et compté, et celui
/// qui a disparu entre-temps n'est plus à lire. Un partage devenu muet en est une aussi : chaque
/// sous-dossier suivant attendrait autant que le premier.
fn descendre(
    dossier: &Path,
    voir_caches: bool,
    suite: &dyn Fn() -> bool,
    visite: &mut dyn FnMut(&OsStr, Rencontre) -> Pas,
) -> Result<Descente, ErreurListe> {
    let mut descente = Descente::default();
    let mut arretee = false;
    let mut a_lire = VecDeque::from([OsString::new()]);
    let mut apres = VecDeque::new();
    while let Some(sous) = a_lire.pop_front().or_else(|| apres.pop_front()) {
        if !suite() {
            break;
        }
        let mut vus = 0;
        let lecture = parcourir(&dossier.join(&sous), voir_caches, &mut |trouve| {
            vus += 1;
            if vus % ENTRE_DEUX_REGARDS == 0 && !suite() {
                arretee = true;
                return ControlFlow::Break(());
            }
            let file = match visite(&sous, Rencontre::Element(trouve)) {
                Pas::Suivant => return ControlFlow::Continue(()),
                Pas::Entrer => &mut a_lire,
                Pas::EntrerApres => &mut apres,
                Pas::Arreter => {
                    arretee = true;
                    return ControlFlow::Break(());
                }
            };
            file.push_back(dans(&sous, &OsString::from_wide(nom_trouve(trouve))));
            ControlFlow::Continue(())
        });
        descente.proteges += lecture.unwrap_or_default();
        if arretee {
            break;
        }
        let lu = match lecture {
            Ok(_) => true,
            Err(ErreurListe::Introuvable) => false,
            Err(_) => vus > 0,
        };
        arretee = matches!(visite(&sous, Rencontre::Fin { lu }), Pas::Arreter);
        match lecture {
            Err(e) if sous.is_empty() || e == ErreurListe::NeRepondPas => return Err(e),
            Err(ErreurListe::Introuvable) | Ok(_) => {}
            Err(_) => descente.illisibles += 1,
        }
        if arretee {
            break;
        }
    }
    Ok(descente)
}

/// Liste les fichiers de `dossier` et de ses sous-dossiers, lui d'abord, puis niveau par niveau, et les
/// remet au `rappel` par lots de `lot` au plus ; un lot part aussi à la fin de chaque dossier. Les
/// dossiers eux-mêmes ne sont pas rendus, les liens et jonctions ne sont pas suivis, et ce qui est
/// caché, dossier compris, ne se lit qu'avec `voir_caches`. La lecture s'arrête après `limite`
/// fichiers, quand le `rappel` rend `Break`, ou dès que `suite` rend faux. Un échec est celui de
/// [`descendre`].
pub fn lister_a_plat(
    dossier: &Path,
    voir_caches: bool,
    lot: usize,
    limite: usize,
    suite: &dyn Fn() -> bool,
    rappel: &mut dyn FnMut(Vec<Entree>) -> ControlFlow<()>,
) -> Result<BilanAPlat, ErreurListe> {
    let lot = lot.max(1);
    let mut bilan = BilanAPlat::default();
    let mut en_cours = Vec::with_capacity(lot);
    let mut fichiers = 0;
    let mut remettre = |en_cours: &mut Vec<Entree>| {
        let plein = std::mem::replace(en_cours, Vec::with_capacity(lot));
        match rappel(plein) {
            ControlFlow::Break(()) => Pas::Arreter,
            ControlFlow::Continue(()) => Pas::Suivant,
        }
    };
    let descente = descendre(dossier, voir_caches, suite, &mut |sous, rencontre| {
        let trouve = match rencontre {
            Rencontre::Element(trouve) => trouve,
            Rencontre::Fin { lu } => {
                if lu {
                    bilan.dossiers.insert(sous.to_os_string());
                }
                return match en_cours.is_empty() {
                    true => Pas::Suivant,
                    false => remettre(&mut en_cours),
                };
            }
        };
        if est_un_dossier(trouve) {
            return match est_un_lien(trouve) {
                true => Pas::Suivant,
                false => Pas::Entrer,
            };
        }
        if fichiers == limite {
            bilan.limite_atteinte = true;
            bilan.dossiers.insert(sous.to_os_string());
            if !en_cours.is_empty() {
                remettre(&mut en_cours);
            }
            return Pas::Arreter;
        }
        fichiers += 1;
        en_cours.push(vers_entree_a_plat(trouve, sous));
        if en_cours.len() < lot {
            return Pas::Suivant;
        }
        remettre(&mut en_cours)
    })?;
    bilan.illisibles = descente.illisibles;
    Ok(bilan)
}

/// Un lien rencontré, jamais suivi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LienTrouve {
    pub(crate) chemin: PathBuf,
    pub(crate) vers_un_dossier: bool,
    /// De Windows, et jamais montré : « Ma musique » dans Documents.
    pub(crate) protege: bool,
}

/// Un nom que Windows change, dans `dossier` ou ses sous-dossiers, éléments protégés compris : le premier rencontré.
/// Aucun lien n'est suivi, chacun va à `lien` ; un dossier illisible ne dit rien. `None` aussi dès que `suite` rend faux.
pub(crate) fn nom_change_dans(
    dossier: &Path,
    suite: &dyn Fn() -> bool,
    lien: &mut dyn FnMut(LienTrouve),
) -> Option<OsString> {
    let mut a_lire = vec![dossier.to_path_buf()];
    let (mut vus, mut change) = (0, None);
    while let Some(ici) = a_lire.pop().filter(|_| suite()) {
        let mut arretee = false;
        // Illisible, Windows en décidera à la copie.
        let _ = parcourir_tout(&ici, &mut |trouve| {
            vus += 1;
            arretee = vus % ENTRE_DEUX_REGARDS == 0 && !suite();
            let nom = OsString::from_wide(nom_trouve(trouve));
            if nom_que_windows_change(Path::new(&nom)).is_some() {
                change = Some(nom);
            } else if est_un_lien(trouve) {
                lien(LienTrouve {
                    chemin: ici.join(nom),
                    vers_un_dossier: est_un_dossier(trouve),
                    protege: attr::est_protege(trouve.dwFileAttributes),
                });
            } else if est_un_dossier(trouve) {
                a_lire.push(ici.join(nom));
            }
            match arretee || change.is_some() {
                true => ControlFlow::Break(()),
                false => ControlFlow::Continue(()),
            }
        });
        if arretee || change.is_some() {
            break;
        }
    }
    change
}

/// Quand une fouille lit un dossier qu'elle rencontre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entrer {
    Maintenant,
    /// Une fois le reste fini.
    Apres,
    Non,
}

/// Ce qu'a donné une fouille.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BilanDeFouille {
    /// Les éléments regardés, rendus ou non par la suite.
    pub regardes: usize,
    /// Les sous-dossiers que Windows n'a pas laissé lire en entier.
    pub illisibles: usize,
    /// Les éléments protégés de Windows rencontrés : ni regardés, ni rendus.
    pub proteges: usize,
    /// Il y avait plus d'éléments à regarder que la limite.
    pub limite_atteinte: bool,
}

/// Remet au `rappel`, un par un, les éléments de `dossier` et de ses sous-dossiers, dossiers et éléments
/// cachés compris, niveau par niveau. `entrer` dit quand lire chaque dossier ; un lien ou une jonction
/// n'est jamais suivi. S'arrête après `limite` éléments, quand le `rappel` rend `Break`, ou dès que `suite`
/// rend faux. Un échec est celui de [`descendre`].
pub fn fouiller(
    dossier: &Path,
    limite: usize,
    suite: &dyn Fn() -> bool,
    entrer: &dyn Fn(&Entree) -> Entrer,
    rappel: &mut dyn FnMut(Entree) -> ControlFlow<()>,
) -> Result<BilanDeFouille, ErreurListe> {
    let mut bilan = BilanDeFouille::default();
    let descente = descendre(dossier, true, suite, &mut |sous, rencontre| {
        let Rencontre::Element(trouve) = rencontre else {
            return Pas::Suivant;
        };
        if bilan.regardes == limite {
            bilan.limite_atteinte = true;
            return Pas::Arreter;
        }
        bilan.regardes += 1;
        let entree = vers_entree_a_plat(trouve, sous);
        let pas = match est_un_dossier(trouve) && !est_un_lien(trouve) {
            true => match entrer(&entree) {
                Entrer::Maintenant => Pas::Entrer,
                Entrer::Apres => Pas::EntrerApres,
                Entrer::Non => Pas::Suivant,
            },
            false => Pas::Suivant,
        };
        match rappel(entree) {
            ControlFlow::Break(()) => Pas::Arreter,
            ControlFlow::Continue(()) => pas,
        }
    })?;
    bilan.illisibles = descente.illisibles;
    bilan.proteges = descente.proteges;
    Ok(bilan)
}

fn vers_entree_a_plat(trouve: &WIN32_FIND_DATAW, sous: &OsStr) -> Entree {
    let entree = vers_entree(trouve);
    Entree {
        nom: dans(sous, &entree.nom),
        ..entree
    }
}

/// L'entrée de `nom` (son chemin depuis `dossier`) telle que [`lister_a_plat`] la rendrait ; un
/// sous-dossier qu'elle lirait est rendu aussi. `None` s'il a disparu ou ne se montre pas ;
/// une erreur ne dit rien de lui, comme celle de [`lire_entree`](super::lire_entree).
pub fn lire_entree_a_plat(
    dossier: &Path,
    nom: &OsStr,
    voir_caches: bool,
) -> io::Result<Option<Entree>> {
    let Some(trouve) = trouver(&dossier.join(nom))? else {
        return Ok(None);
    };
    let lien_de_dossier = est_un_dossier(&trouve) && est_un_lien(&trouve);
    if lien_de_dossier || !attr::est_montre(trouve.dwFileAttributes, voir_caches) {
        return Ok(None);
    }
    let sous = sous_dossier(nom).unwrap_or_default();
    Ok(Some(vers_entree_a_plat(&trouve, sous)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::liste::chemin_etendu;

    #[test]
    fn un_nom_que_windows_change_se_trouve_a_toute_profondeur() {
        let t = tempfile::tempdir().unwrap();
        let ailleurs = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(t.path().join(r"b\c")).unwrap();
        std::fs::write(chemin_etendu(&ailleurs.path().join("a.")), "").unwrap();
        crate::essais::jonction(&t.path().join("lien"), ailleurs.path());
        let cherche = |suite: bool| nom_change_dans(t.path(), &|| suite, &mut |_| {});
        assert_eq!(cherche(true), None, "une jonction ne se suit pas");
        let change = chemin_etendu(&t.path().join(r"b\c\d "));
        std::fs::write(&change, "").unwrap();
        assert_eq!(cherche(true), Some("d ".into()));
        assert_eq!(cherche(false), None, "arrêtée");
        // Un élément protégé se copie aussi.
        crate::attributs::poser(Path::new(&change), attr::CACHE | attr::SYSTEME).unwrap();
        assert_eq!(cherche(true), Some("d ".into()));
        let absent = nom_change_dans(&t.path().join("absent"), &|| true, &mut |_| {});
        assert_eq!(absent, None);
    }

    /// `cargo nextest run -p recif-sys mesure_du_parcours_avant_copie --run-ignored only --no-capture`
    #[test]
    #[ignore = "mesure, à lancer à la main"]
    fn mesure_du_parcours_avant_copie() {
        let t = tempfile::tempdir().unwrap();
        for d in 0..1000 {
            let dossier = t.path().join(d.to_string());
            std::fs::create_dir(&dossier).unwrap();
            for f in 0..100 {
                std::fs::write(dossier.join(format!("fichier {f}.txt")), "").unwrap();
            }
        }
        for _ in 0..3 {
            let debut = std::time::Instant::now();
            assert_eq!(nom_change_dans(t.path(), &|| true, &mut |_| {}), None);
            println!(
                "100 000 fichiers, 1 000 dossiers : {} ms",
                debut.elapsed().as_millis()
            );
        }
    }

    #[test]
    fn seul_un_autre_nom_est_un_lien() {
        let dossier = FILE_ATTRIBUTE_DIRECTORY.0;
        let analyse = FILE_ATTRIBUTE_REPARSE_POINT.0;
        for (attributs, etiquette, lien, quoi) in [
            (dossier | analyse, 0xA000_0003, true, "jonction"),
            (dossier | analyse, 0xA000_000C, true, "lien symbolique"),
            (dossier | analyse, 0x9000_001A, false, "OneDrive"),
            (dossier | analyse, 0x9000_701A, false, "OneDrive"),
            // Sans point d'analyse, le champ est quelconque.
            (dossier, 0xA000_0003, false, "dossier ordinaire"),
        ] {
            let trouve = WIN32_FIND_DATAW {
                dwFileAttributes: attributs,
                dwReserved0: etiquette,
                ..Default::default()
            };
            assert_eq!(est_un_lien(&trouve), lien, "{quoi}");
        }
    }
}
