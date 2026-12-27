//! Le coup d'œil à la racine d'un projet (R1205) : les noms qui s'y trouvent, et le `HEAD` de son dépôt. Aucun
//! programme n'est lancé, rien n'est téléchargé, et un lien vers un autre disque ou un partage ne se suit pas :
//! éteint, il bloquerait le fil.

use std::fs::{self, Metadata};
use std::io::{self, Read};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

use recif_core::depot::meme_volume;
use recif_core::entree::attr;
use recif_core::projet::{self, Projet, Tete};

use crate::liste::chemin_etendu;

/// Au-delà, le reste de la racine ne dit rien : un dossier de cent mille fichiers n'est pas un projet.
const ELEMENTS_LUS: usize = 1000;
/// Un `HEAD` ou un fichier `.git` tient en une ligne.
const OCTETS_LUS: u64 = 4096;
/// Des liens qui se suivent ; au-delà, c'est une boucle.
const LIENS_SUIVIS: usize = 8;

/// Ce que la racine de `dossier` en dit. L'erreur : elle n'a pas pu se lire.
pub fn regarder(dossier: &Path) -> io::Result<Projet> {
    let Some((dossier, lu)) = sur_ce_disque(dossier)? else {
        return Ok(Projet::default());
    };
    let dossier = &*dossier;
    if attr::dans_le_nuage(lu.file_attributes()) {
        return Ok(Projet::default());
    }
    let racine: Vec<(String, bool)> = (fs::read_dir(chemin_etendu(dossier))?.take(ELEMENTS_LUS))
        .filter_map(|element| {
            let element = element.ok()?;
            let est_dossier = element.file_type().ok()?.is_dir();
            // Aucun nom de la table n'est hors de l'Unicode.
            Some((element.file_name().into_string().ok()?, est_dossier))
        })
        .collect();
    Ok(Projet {
        sorte: projet::sorte(
            racine
                .iter()
                .map(|(nom, est_dossier)| (&**nom, *est_dossier)),
        ),
        tete: tete(dossier),
    })
}

/// Où en est le dépôt de `dossier` ; `None` s'il n'en a pas, ou qu'il ne se lit pas.
fn tete(dossier: &Path) -> Option<Tete> {
    let (git, lu) = sur_ce_disque(&dossier.join(".git")).ok()??;
    let depot = if lu.is_dir() {
        git
    } else {
        let depot = projet::depot_designe(dossier, &lire_une_ligne(&git)?)?;
        if !meme_volume(&depot, dossier) {
            return None;
        }
        sur_ce_disque(&depot).ok()??.0
    };
    Tete::lire(&lire_une_ligne(&depot.join("HEAD"))?)
}

/// Où mène `chemin`, et ce qui y est, sans jamais ouvrir ce qui serait ailleurs : `None` s'il est un lien vers
/// un autre disque ou un partage.
fn sur_ce_disque(chemin: &Path) -> io::Result<Option<(PathBuf, Metadata)>> {
    let mut chemin = chemin.to_path_buf();
    for _ in 0..=LIENS_SUIVIS {
        let lu = fs::symlink_metadata(chemin_etendu(&chemin))?;
        if !lu.is_symlink() {
            return Ok(Some((chemin, lu)));
        }
        let cible = fs::read_link(chemin_etendu(&chemin))?;
        let cible = chemin.parent().unwrap_or(&chemin).join(cible);
        if !meme_volume(&cible, &chemin) {
            return Ok(None);
        }
        chemin = cible;
    }
    Err(io::Error::other("des liens sans fin"))
}

fn lire_une_ligne(chemin: &Path) -> Option<String> {
    let (chemin, lu) = sur_ce_disque(chemin).ok()??;
    if attr::dans_le_nuage(lu.file_attributes()) || !(1..=OCTETS_LUS).contains(&lu.len()) {
        return None;
    }
    let mut contenu = String::new();
    let fichier = fs::File::open(chemin_etendu(&chemin)).ok()?;
    fichier.take(OCTETS_LUS).read_to_string(&mut contenu).ok()?;
    Some(contenu)
}

#[cfg(test)]
mod tests {
    use recif_core::projet::Sorte;
    use tempfile::TempDir;

    use super::*;
    use crate::{attributs, jonction};

    fn ecrire(racine: &TempDir, chemin: &str, contenu: &str) {
        let chemin = racine.path().join(chemin);
        fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        fs::write(chemin, contenu).unwrap();
    }

    fn vu(racine: &TempDir, dossier: &str) -> (Option<Sorte>, Option<Tete>) {
        let projet = regarder(&racine.path().join(dossier)).unwrap();
        (projet.sorte, projet.tete)
    }

    fn branche(nom: &str) -> Option<Tete> {
        Some(Tete::Branche(nom.into()))
    }

    #[test]
    fn un_nom_que_windows_change_n_est_pas_le_projet_de_son_voisin() {
        let t = tempfile::tempdir().unwrap();
        ecrire(&t, r"d\Cargo.toml", "");
        ecrire(&t, r"d\.git\HEAD", "ref: refs/heads/main\n");
        fs::create_dir(chemin_etendu(&t.path().join("d."))).unwrap();
        assert_eq!(vu(&t, "d"), (Some(Sorte::Rust), branche("main")));
        assert_eq!(vu(&t, "d."), (None, None));
    }

    #[test]
    fn la_racine_et_le_depot_se_lisent() {
        let t = tempfile::tempdir().unwrap();
        ecrire(&t, r"depot\Cargo.toml", "");
        ecrire(&t, r"depot\.git\HEAD", "ref: refs/heads/carte\n");
        ecrire(&t, r"sans-git\package.json", "");
        ecrire(&t, r"ordinaire\note.txt", "");
        // Ce qui est plus bas ne compte pas.
        ecrire(&t, r"ordinaire\dedans\Cargo.toml", "");
        assert_eq!(vu(&t, "depot"), (Some(Sorte::Rust), branche("carte")));
        assert_eq!(vu(&t, "sans-git"), (Some(Sorte::Web), None));
        assert_eq!(vu(&t, "ordinaire"), (None, None));
        assert!(regarder(&t.path().join("parti")).is_err());
    }

    #[test]
    fn un_arbre_de_travail_et_un_sous_module_ont_leur_propre_tete() {
        let t = tempfile::tempdir().unwrap();
        let arbre = t.path().join(r"depot\.git\worktrees\arbre");
        let designe = arbre.to_str().unwrap().replace('\\', "/");
        ecrire(&t, r"depot\.git\HEAD", "ref: refs/heads/main\n");
        ecrire(
            &t,
            r"depot\.git\worktrees\arbre\HEAD",
            "ref: refs/heads/essai\n",
        );
        ecrire(&t, r"arbre\.git", &format!("gitdir: {designe}\n"));
        let numero = "0123456789abcdef0123456789abcdef01234567\n";
        ecrire(&t, r"depot\.git\modules\outil\HEAD", numero);
        ecrire(&t, r"depot\outil\.git", "gitdir: ../.git/modules/outil\n");
        assert_eq!(vu(&t, "arbre"), (None, branche("essai")));
        let detachee = Some(Tete::Detachee("0123456".into()));
        assert_eq!(vu(&t, r"depot\outil"), (None, detachee));
    }

    /// Le fil qui lit ce disque ne va pas attendre un partage éteint.
    #[test]
    fn un_depot_range_sur_un_autre_disque_ne_se_lit_pas() {
        let t = tempfile::tempdir().unwrap();
        ecrire(&t, r"arbre\.git", r"gitdir: \\muet\partage\depot");
        assert_eq!(vu(&t, "arbre"), (None, None));
    }

    /// Git écrit la forme longue d'un chemin trop profond : c'est le même disque.
    #[test]
    fn un_depot_designe_par_sa_forme_longue_se_lit() {
        let t = tempfile::tempdir().unwrap();
        ecrire(&t, r"depot\HEAD", "ref: refs/heads/carte\n");
        let depot = t.path().join("depot");
        ecrire(
            &t,
            r"arbre\.git",
            &format!(r"gitdir: \\?\{}", depot.display()),
        );
        assert_eq!(vu(&t, "arbre"), (None, branche("carte")));
    }

    /// Le même dossier, sous un nom qui n'est pas celui de son disque : ce que le lien suivi montrerait se
    /// voit, sans second disque.
    fn d_ailleurs(chemin: &Path) -> PathBuf {
        PathBuf::from(format!(r"\\?\GLOBALROOT\??\{}", chemin.display()))
    }

    /// Un partage éteint au bout du lien bloquerait le fil ; un lien vers le même disque se lit.
    #[test]
    fn un_lien_vers_ailleurs_ne_se_lit_pas() {
        let t = tempfile::tempdir().unwrap();
        ecrire(&t, r"vrai\Cargo.toml", "");
        ecrire(&t, r"vrai\.git\HEAD", "ref: refs/heads/carte\n");
        ecrire(&t, r"a\go.mod", "");
        ecrire(&t, r"b\go.mod", "");
        let vrai = t.path().join("vrai");
        let lier = |nom: &str, cible: &Path| jonction::creer(&t.path().join(nom), cible).unwrap();
        lier("ici", &vrai);
        lier("ailleurs", &d_ailleurs(&vrai));
        lier("deux-pas", &t.path().join("ailleurs"));
        lier(r"a\.git", &vrai.join(".git"));
        lier(r"b\.git", &d_ailleurs(&vrai.join(".git")));
        assert!(t.path().join(r"ailleurs\Cargo.toml").exists(), "il mène là");
        assert!(t.path().join(r"b\.git\HEAD").exists(), "il mène là");

        assert_eq!(vu(&t, "ici"), (Some(Sorte::Rust), branche("carte")));
        assert_eq!(vu(&t, "ailleurs"), (None, None));
        assert_eq!(vu(&t, "deux-pas"), (None, None));
        assert_eq!(vu(&t, "a"), (Some(Sorte::Go), branche("carte")));
        assert_eq!(vu(&t, "b"), (Some(Sorte::Go), None));
    }

    /// Deux liens qui se renvoient l'un à l'autre.
    #[test]
    fn une_boucle_de_liens_s_arrete() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        jonction::creer(&a, &b).unwrap();
        jonction::creer(&b, &a).unwrap();
        assert!(regarder(&a).is_err());
    }

    #[test]
    fn un_depot_abime_ne_dit_rien() {
        let t = tempfile::tempdir().unwrap();
        ecrire(&t, r"vide\.git\HEAD", "");
        ecrire(&t, r"binaire\.git\HEAD", "");
        fs::write(t.path().join(r"binaire\.git\HEAD"), [0xFF, 0xFE, 0, 1]).unwrap();
        ecrire(&t, r"sans-tete\.git\config", "");
        ecrire(&t, r"perdu\.git", "gitdir: ../parti");
        let long = format!("ref: refs/heads/{}", "a".repeat(5000));
        ecrire(&t, r"long\.git\HEAD", &long);
        for dossier in ["vide", "binaire", "sans-tete", "perdu", "long"] {
            assert_eq!(vu(&t, dossier), (None, None), "{dossier}");
        }
    }

    /// Le lire le téléchargerait (R396).
    #[test]
    fn rien_du_nuage_ne_se_lit() {
        let t = tempfile::tempdir().unwrap();
        ecrire(&t, r"depot\Cargo.toml", "");
        ecrire(&t, r"depot\.git\HEAD", "ref: refs/heads/carte\n");
        attributs::poser(&t.path().join(r"depot\.git\HEAD"), attr::HORS_LIGNE).unwrap();
        assert_eq!(vu(&t, "depot"), (Some(Sorte::Rust), None));
        attributs::poser(&t.path().join("depot"), attr::HORS_LIGNE).unwrap();
        assert_eq!(vu(&t, "depot"), (None, None));
    }

    #[test]
    fn une_racine_immense_ne_se_lit_pas_en_entier() {
        let t = tempfile::tempdir().unwrap();
        for i in 0..=ELEMENTS_LUS {
            fs::write(t.path().join(format!("a{i:05}")), "").unwrap();
        }
        // Le disque range les noms dans l'ordre : ces deux-là viennent après.
        ecrire(&t, "z.py", "");
        assert_eq!(vu(&t, "").0, None);
        ecrire(&t, "a.py", "");
        assert_eq!(vu(&t, "").0, Some(Sorte::Python));
    }
}
