//! Ce qui se trouve à un chemin du disque, avant et après une opération.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::os::windows::fs::FileTypeExt;
use std::path::{Path, PathBuf};

use recif_core::annulation::{Faite, Inverse};
use recif_core::chemin::{CleDeChemin, ClesDesAncetres, meme_chemin, rebaser};

use super::recolte::{Trace, departs};
use super::{Bilan, Demande, corbeille};
use crate::erreurs::dit_introuvable;
use crate::liste::chemin_etendu;

/// La trace de `chemin` sur le disque, sans suivre un lien (voir [`trace_lue`]).
pub(super) fn trace(chemin: &Path) -> Option<Trace> {
    trace_lue(fs::symlink_metadata(chemin_etendu(chemin)))
}

/// La trace d'une lecture de `symlink_metadata` : `None` seulement si Windows dit l'élément
/// introuvable (`ERROR_FILE_NOT_FOUND`, `ERROR_PATH_NOT_FOUND`). Toute autre erreur rend
/// `Trace::Illisible`, y compris celles que std range aussi sous `ErrorKind::NotFound`
/// (`ERROR_BAD_NETPATH`, `ERROR_BAD_NET_NAME`, `ERROR_INVALID_DRIVE` : un partage qui hoquette), qui ne
/// prouvent pas l'absence. Un disque débranché, lui, rend `ERROR_PATH_NOT_FOUND` : voir [`disparu`].
pub(super) fn trace_lue(lecture: io::Result<fs::Metadata>) -> Option<Trace> {
    let infos = match lecture {
        Ok(infos) => infos,
        Err(e) if dit_introuvable(&e) => return None,
        Err(_) => return Some(Trace::Illisible),
    };
    let sorte = infos.file_type();
    Some(if sorte.is_dir() || sorte.is_symlink_dir() {
        Trace::Dossier
    } else if sorte.is_file() {
        Trace::Fichier(infos.modified().ok(), infos.len())
    } else {
        Trace::Lien
    })
}

/// Vrai seulement si `chemin` a sûrement disparu : Windows le dit introuvable, et le plus proche
/// dossier qui reste au-dessus de lui s'ouvre. Un disque débranché dit aussi « introuvable » de tout ce
/// qu'il porte, jusqu'à sa racine. Dans le doute, il est là : c'est le sens sûr pour chaque appelant,
/// qui dit un fichier perdu ou « effacé pour de bon », efface une fiche `$I…`, ou tient un élément pour
/// parti.
pub(crate) fn disparu(chemin: &Path) -> bool {
    let sans_doute =
        |dossier: &Path| fs::read_dir(chemin_etendu(dossier)).is_ok() || disparu(dossier);
    trace(chemin).is_none() && chemin.parent().is_some_and(sans_doute)
}

/// Les éléments que `demande` n'a pas fini de prendre : encore là d'où ils partent, en entier ou en
/// partie, ou peut-être (voir [`disparu`]). `faite` : ce que ses événements disent fait ; un dossier
/// fondu dans un autre y a laissé ses éléments, dont un sous-dossier annoncé avant son contenu. Un renommage
/// en lot dit lui-même les siens (`lot.rs`).
pub(super) fn restes(demande: &Demande, faite: Option<&Faite>) -> Vec<PathBuf> {
    if let Demande::Inverse(Inverse::Restaurer(elements)) = demande {
        let restent = elements.iter().filter(|element| {
            let contenu = &*element.dans_la_corbeille;
            match trace(contenu) {
                None => !disparu(contenu),
                Some(Trace::Illisible) => true,
                // Son nom a pu servir à un autre élément depuis.
                Some(_) => corbeille::reperer(element).is_some(),
            }
        });
        return restent.map(|e| e.dans_la_corbeille.clone()).collect();
    }
    let mut chemins = departs(demande);
    if let Some(Faite::Deplacement { paires } | Faite::Restauration { paires }) = faite {
        let demandes: HashSet<_> = chemins.iter().map(CleDeChemin::de).collect();
        let dedans = paires.iter().map(|(avant, _)| avant);
        chemins.extend(
            dedans
                .filter(|avant| !demandes.contains(&CleDeChemin::de(avant)))
                .cloned(),
        );
    }
    chemins.retain(|chemin| !disparu(chemin));
    chemins
}

/// Les chemins dont un élément est parti, et où il y a de nouveau quelque chose une fois l'opération finie : un autre y
/// est venu pendant qu'elle courait. Seulement ce que ses événements disent parti (`bilan.repris` : d'où est venu ce qui
/// est `douteux`), ou tout ce qui devait l'être si `tout_fait`. Dans un lot, un nom quitté peut être l'arrivée d'un
/// autre ; un renommage peut ne changer que la casse.
pub(super) fn repris(demande: &Demande, bilan: &Bilan, tout_fait: bool) -> Vec<PathBuf> {
    repris_selon(demande, bilan, tout_fait, trace)
}

/// [`repris`], où `trace` lit le disque.
fn repris_selon(
    demande: &Demande,
    bilan: &Bilan,
    tout_fait: bool,
    trace: impl Fn(&Path) -> Option<Trace>,
) -> Vec<PathBuf> {
    let paires: Vec<(&PathBuf, &PathBuf)> = match &bilan.faite {
        Some(
            Faite::Deplacement { paires }
            | Faite::RenommageEnLot { paires }
            | Faite::Restauration { paires },
        ) => paires.iter().map(|(avant, apres)| (avant, apres)).collect(),
        Some(Faite::Renommage { avant, apres }) => vec![(avant, apres)],
        Some(
            Faite::Copie { .. }
            | Faite::Archive { .. }
            | Faite::Creation { .. }
            | Faite::Corbeille { .. }
            | Faite::RenommageDistant { .. },
        )
        | None => Vec::new(),
    };
    let mut partis = bilan.repris.clone();
    partis.extend(paires.iter().map(|&(avant, _)| avant.clone()));
    if tout_fait {
        let mut departs = departs(demande);
        if let Demande::Deplacer { dossier, .. } = demande {
            // Déjà là, il y est resté.
            departs.retain(|depart| !depart.parent().is_some_and(|d| meme_chemin(d, dossier)));
        }
        partis.extend(departs);
    }
    // Le nouveau venu a pu partir à son tour, avec un dossier du même lot.
    let rangs: HashMap<_, _> = (paires.iter().enumerate())
        .map(|(rang, (avant, _))| (CleDeChemin::des_composants(avant), rang))
        .collect();
    let emmene = |parti: &Path| {
        let dossier = parti.parent()?;
        let cles = ClesDesAncetres::de(dossier);
        let &rang = cles.iter().find_map(|cle| rangs.get(cle))?;
        rebaser(parti, paires[rang].0, paires[rang].1)
    };
    let arrivees: HashSet<_> = paires.iter().map(|(_, b)| CleDeChemin::de(b)).collect();
    let pris_ailleurs = |parti: &Path| {
        emmene(parti)
            .is_some_and(|c| !arrivees.contains(&CleDeChemin::de(&c)) && trace(&c).is_some())
    };
    let restes: HashSet<_> = bilan.restes.iter().map(CleDeChemin::de).collect();
    let mut vus = HashSet::new();
    partis.retain(|parti| {
        let nom = CleDeChemin::de(parti);
        // La demande et ses événements disent souvent le même : il ne se lit qu'une fois.
        if !vus.insert(nom.clone()) {
            return false;
        }
        let pris = !arrivees.contains(&nom)
            && match trace(parti) {
                None => false,
                // Il n'a peut-être pas fini de partir : Windows l'annonce avant son contenu.
                Some(Trace::Dossier) => !restes.contains(&nom),
                Some(_) => true,
            };
        pris || pris_ailleurs(parti)
    });
    partis
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_depart_n_est_repris_que_par_un_autre() {
        let racine = tempfile::tempdir().unwrap();
        let p = |nom: &str| racine.path().join(nom);
        for nom in ["x", "arrive", "a", "b", "X2"] {
            fs::write(p(nom), nom).unwrap();
        }
        fs::create_dir(p("d")).unwrap();
        let paires =
            |noms: &[(&str, &str)]| -> Vec<_> { noms.iter().map(|(a, b)| (p(a), p(b))).collect() };
        let rien = Demande::Copier {
            sources: Vec::new(),
            dossier: p("d"),
        };
        let repris = |faite: Faite, restes: &[PathBuf]| {
            let bilan = Bilan {
                faite: Some(faite),
                restes: restes.to_vec(),
                ..Bilan::default()
            };
            super::repris(&rien, &bilan, true)
        };
        let deplacement = |noms: &[(&str, &str)]| Faite::Deplacement {
            paires: paires(noms),
        };
        // `parti` n'est plus là, `x` si.
        let faite = deplacement(&[("parti", "arrive"), ("x", "arrive")]);
        assert_eq!(repris(faite, &[]), [p("x")]);
        // Un dossier qui n'a pas fini de partir ; un fichier, lui, part d'un coup.
        let faite = deplacement(&[("d", "arrive"), ("x", "arrive")]);
        assert_eq!(repris(faite.clone(), &[p("d"), p("x")]), [p("x")]);
        assert_eq!(repris(faite, &[]), [p("d"), p("x")]);
        // Le nouveau venu est parti avec son dossier, qui suivait dans le même lot.
        fs::write(p(r"d\x"), "autre").unwrap();
        let faite = deplacement(&[(r"parti\x", "arrive"), ("parti", "d")]);
        assert_eq!(repris(faite, &[]), [p(r"parti\x")]);
        let faite = deplacement(&[(r"parti\z", "arrive"), ("parti", "d")]);
        assert!(repris(faite, &[]).is_empty());
        // La casse seule, et deux noms échangés.
        let (avant, apres) = (p("x2"), p("X2"));
        assert!(repris(Faite::Renommage { avant, apres }, &[]).is_empty());
        let paires = paires(&[("a", "b"), ("b", "a")]);
        assert!(repris(Faite::RenommageEnLot { paires }, &[]).is_empty());
    }

    /// Un départ que disent à la fois la demande et ses événements ne se lit qu'une fois.
    #[test]
    fn chaque_depart_se_lit_une_fois() {
        let p = |nom: &str| PathBuf::from(r"C:\a").join(nom);
        let noms = ["x", "y", "z"];
        let demande = Demande::Deplacer {
            sources: noms.map(p).to_vec(),
            dossier: PathBuf::from(r"C:\b"),
        };
        let paires = noms.map(|nom| (p(&nom.to_uppercase()), PathBuf::from(r"C:\b").join(nom)));
        let bilan = Bilan {
            faite: Some(Faite::Deplacement {
                paires: paires.to_vec(),
            }),
            ..Bilan::default()
        };
        let lus = std::cell::Cell::new(0);
        let lire = |_: &Path| {
            lus.set(lus.get() + 1);
            None
        };
        assert!(repris_selon(&demande, &bilan, true, lire).is_empty());
        assert_eq!(lus.get(), noms.len());
    }

    /// Un élément effacé, ou arrivé sans certitude, a aussi quitté son nom ; pas celui qui était déjà là.
    #[test]
    fn un_depart_sans_paire_est_repris_aussi() {
        let racine = tempfile::tempdir().unwrap();
        let x = racine.path().join("x");
        fs::write(&x, "autre").unwrap();
        let bilan = Bilan::default();
        let effacer = Demande::Supprimer {
            cibles: vec![x.clone()],
        };
        assert_eq!(repris(&effacer, &bilan, true), std::slice::from_ref(&x));
        assert!(repris(&effacer, &bilan, false).is_empty());
        let douteux = Bilan {
            repris: vec![x.clone()],
            restes: vec![x.clone()],
            ..Bilan::default()
        };
        assert_eq!(repris(&effacer, &douteux, false), std::slice::from_ref(&x));
        let sur_place = Demande::Deplacer {
            sources: vec![x],
            dossier: racine.path().to_owned(),
        };
        assert!(repris(&sur_place, &bilan, true).is_empty());
    }
}
