//! Le dossier d'essai d'un rendu, `%TEMP%\recif-rendu\<nom du scénario>` : refait à neuf à
//! chaque rendu (fichiers et dossiers du scénario, tailles données, date fixe), gardé par un
//! verrou exclusif, supprimé à la fin, même après une erreur.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use recif_apercu::com::ComDuFil;
use recif_apercu::programme::creer_raccourci;
use recif_core::apercu::{Genre, genre_de};
use recif_core::entree::attr;
use recif_core::groupes::Jour;
use recif_sys::attributs;

use super::medias::{Media, Origine};
use super::scenario::Element;
use crate::journal;

/// La date de chaque élément : le 1er décembre 2026 à 10 h UTC. La colonne Modifié montre la
/// date locale : 01/12/2026 de UTC−10 à UTC+13:45 ; le 30/11 à UTC−11 et −12, le 02/12 à
/// UTC+14.
pub(super) const DATE_FIXE: Duration = Duration::from_secs(1_796_119_200);
/// Le jour du rendu, un jeudi : la date fixe est dans son mois, avant sa semaine.
pub(super) const JOUR: Jour = Jour {
    annee: 2026,
    mois: 12,
    jour: 10,
};

// `FILE_WRITE_ATTRIBUTES` et `FILE_FLAG_BACKUP_SEMANTICS` (winnt.h, winbase.h) : de quoi
// changer la date d'un dossier comme d'un fichier.
const ECRIRE_LES_ATTRIBUTS: u32 = 0x0100;
const OUVRIR_UN_DOSSIER: u32 = 0x0200_0000;
/// `ERROR_SHARING_VIOLATION` : le verrou est tenu par un autre rendu.
const VIOLATION_DE_PARTAGE: i32 = 32;

/// Le dossier d'essai d'un scénario, gardé par son verrou ; il est supprimé quand on le lâche.
pub(super) struct DossierEssai {
    pub chemin: PathBuf,
    verrou: Option<File>,
    chemin_du_verrou: PathBuf,
}

impl DossierEssai {
    /// Prend le verrou du scénario `nom`, vide ce qui reste d'un rendu précédent, puis crée
    /// les `elements` à la date fixe.
    pub fn preparer(nom: &str, elements: &[Element], medias: &[Media]) -> Result<Self, String> {
        Self::preparer_sous(
            &std::env::temp_dir().join("recif-rendu"),
            nom,
            elements,
            medias,
        )
    }

    /// [`Self::preparer`] sous `racine`, que les essais posent dans un dossier à eux.
    pub(super) fn preparer_sous(
        racine: &Path,
        nom: &str,
        elements: &[Element],
        medias: &[Media],
    ) -> Result<Self, String> {
        let mut essais = 0;
        let (racine, chemin_du_verrou, verrou) = loop {
            std::fs::create_dir_all(racine)
                .map_err(|e| format!("Dossier {} non créé : {e}", racine.display()))?;
            // Le nom long : `%TEMP%` peut contenir des noms courts (« PETITR~1 »), que la barre
            // d'adresse montrerait.
            let racine = chemin_long(racine);
            let chemin_du_verrou = racine.join(format!("{nom}.verrou"));
            // Exclusif : un second rendu du même scénario échoue ici ; le verrou d'un rendu
            // mort, que plus rien ne tient, se reprend.
            match File::options()
                .write(true)
                .create(true)
                .truncate(false)
                .share_mode(0)
                .open(&chemin_du_verrou)
            {
                Ok(verrou) => break (racine, chemin_du_verrou, verrou),
                // Le dernier autre rendu a retiré la racine entre sa création et le verrou
                // (R248) : elle se recrée.
                Err(e) if e.kind() == io::ErrorKind::NotFound && essais < 5 => essais += 1,
                Err(e) => {
                    return Err(match e.raw_os_error() {
                        Some(VIOLATION_DE_PARTAGE) => {
                            format!("Un autre rendu de « {nom} » est en cours ({e})")
                        }
                        _ => format!("Verrou {} non pris : {e}", chemin_du_verrou.display()),
                    });
                }
            }
        };
        let essai = Self {
            chemin: racine.join(nom),
            verrou: Some(verrou),
            chemin_du_verrou,
        };
        essai.remplir(elements, medias)?;
        Ok(essai)
    }

    fn remplir(&self, elements: &[Element], medias: &[Media]) -> Result<(), String> {
        match std::fs::remove_dir_all(&self.chemin) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                return Err(format!(
                    "Reste d'un rendu précédent non supprimé, {}",
                    erreur(&self.chemin, e)
                ));
            }
            _ => {}
        }
        std::fs::create_dir(&self.chemin).map_err(|e| erreur(&self.chemin, e))?;
        ajouter(&self.chemin, elements, medias)
    }
}

/// Dit au journal chaque fichier de `dossier`, relatif à `racine`, et sa taille.
pub(super) fn noter_les_fichiers(racine: &Path, dossier: &Path) -> io::Result<()> {
    for entree in std::fs::read_dir(dossier)? {
        let entree = entree?;
        let chemin = entree.path();
        if entree.file_type()?.is_dir() {
            noter_les_fichiers(racine, &chemin)?;
        } else {
            journal::info(format_args!(
                "Sur le disque : {} ({})",
                chemin.strip_prefix(racine).unwrap_or(&chemin).display(),
                entree.metadata()?.len()
            ));
        }
    }
    Ok(())
}

/// Crée le fichier `chemin`, de `taille` octets nuls. Un document Office commence comme un vrai : l'aperçu
/// dirait sinon que c'en est un faux (R931).
fn creer(chemin: &Path, taille: u64) -> io::Result<()> {
    let mut fichier = File::create(chemin)?;
    if chemin.file_name().map(genre_de) == Some(Genre::Office) {
        fichier.write_all(b"PK\x03\x04")?;
    }
    fichier.set_len(taille)
}

/// Crée `elements` dans `racine` et y copie `medias`, puis les date, eux, les dossiers créés en
/// route et `racine`, à la date fixe, décalée pour un élément qui le demande. Aussi le geste `apparait` : un élément qu'un autre
/// programme crée pendant le rendu.
pub(super) fn ajouter(racine: &Path, elements: &[Element], medias: &[Media]) -> Result<(), String> {
    // Tout est créé avant de dater : créer dans un dossier change sa date.
    let mut a_dater = vec![racine.to_path_buf()];
    let mut dates = HashMap::new();
    // Les dossiers parents créés en route sont datés aussi.
    let mut retenir = |chemin: &Path| {
        a_dater.extend(
            chemin
                .ancestors()
                .take_while(|p| *p != racine)
                .map(Path::to_path_buf),
        );
    };
    for element in elements {
        let chemin = racine.join(&element.chemin);
        let dossier = match element.taille {
            None => chemin.as_path(),
            Some(_) => chemin.parent().unwrap_or(racine),
        };
        std::fs::create_dir_all(dossier).map_err(|e| erreur(dossier, e))?;
        if let Some(taille) = element.taille {
            creer(&chemin, taille).map_err(|e| erreur(&chemin, e))?;
        }
        if element.attributs != 0 {
            attributs::poser(&chemin, element.attributs).map_err(|e| erreur(&chemin, e))?;
        }
        retenir(&chemin);
        dates.insert(chemin, element.decalage);
    }
    for media in medias {
        let chemin = racine.join(&media.chemin);
        let dossier = chemin.parent().unwrap_or(racine);
        std::fs::create_dir_all(dossier).map_err(|e| erreur(dossier, e))?;
        match &media.origine {
            Origine::Copie(source) => std::fs::copy(source, &chemin).map(drop).map_err(|e| {
                format!(
                    "Média {} non copié, {}",
                    source.display(),
                    erreur(&chemin, e)
                )
            })?,
            // L'attribut se pose à la création : le fichier refuserait ensuite de se récrire.
            Origine::CopieCachee(source) => File::open(source)
                .and_then(|mut de| {
                    let mut vers = File::options()
                        .write(true)
                        .create_new(true)
                        .attributes(attr::CACHE)
                        .open(&chemin)?;
                    std::io::copy(&mut de, &mut vers).map(drop)
                })
                .map_err(|e| format!("Média caché non copié, {}", erreur(&chemin, e)))?,
            Origine::Raccourci(cible) => raccourci(&chemin, &racine.join(cible))
                .map_err(|e| format!("Raccourci non créé, {}", erreur(&chemin, e)))?,
        }
        retenir(&chemin);
    }
    a_dater.sort();
    a_dater.dedup();
    for chemin in a_dater {
        let decalage = dates.get(&chemin).copied().unwrap_or(0);
        let secondes = DATE_FIXE.as_secs().saturating_add_signed(decalage);
        let date = SystemTime::UNIX_EPOCH + Duration::from_secs(secondes);
        File::options()
            .access_mode(ECRIRE_LES_ATTRIBUTS)
            .custom_flags(OUVRIR_UN_DOSSIER)
            .open(&chemin)
            .and_then(|f| f.set_modified(date))
            .map_err(|e| format!("Date non posée, {}", erreur(&chemin, e)))?;
    }
    Ok(())
}

/// Crée le raccourci `lien` vers `cible`, sur un fil à lui : COM y entre sans toucher au fil de
/// l'interface.
fn raccourci(lien: &Path, cible: &Path) -> io::Result<()> {
    std::thread::scope(|fils| {
        let cree = fils.spawn(|| {
            let _com = ComDuFil::initialiser().map_err(io::Error::from)?;
            creer_raccourci(lien, cible)
        });
        cree.join()
            .unwrap_or_else(|_| Err(io::Error::other("le fil du raccourci a paniqué")))
    })
}

/// Le texte d'une erreur sur `chemin`.
fn erreur(chemin: &Path, e: io::Error) -> String {
    format!("{} : {e}", chemin.display())
}

impl Drop for DossierEssai {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.chemin)
            && e.kind() != io::ErrorKind::NotFound
        {
            journal::avertissement(format_args!(
                "Dossier d'essai {} non supprimé : {e}",
                self.chemin.display()
            ));
        }
        drop(self.verrou.take());
        // Repris entre-temps par un autre rendu, il est tenu : la suppression échoue sans mal.
        let _ = std::fs::remove_file(&self.chemin_du_verrou);
        // La racine, si plus rien n'y est : `remove_dir` échoue sans dégât sur un dossier où un
        // autre rendu (ou son verrou) est encore, jamais `remove_dir_all` (R248).
        if let Some(racine) = self.chemin.parent() {
            let _ = std::fs::remove_dir(racine);
        }
    }
}

/// `chemin` sous son nom long, sans le préfixe `\\?\` d'un disque local ; tel quel si
/// Windows ne le résout pas.
fn chemin_long(chemin: &Path) -> PathBuf {
    let Ok(complet) = std::fs::canonicalize(chemin) else {
        return chemin.to_path_buf();
    };
    let texte = complet.to_string_lossy();
    match texte.strip_prefix(r"\\?\") {
        Some(local) if local.as_bytes().get(1) == Some(&b':') => PathBuf::from(local),
        _ => chemin.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendu::scenario::Scenario;

    fn elements(fichiers: &str) -> Vec<Element> {
        Scenario::lire(&format!(
            "largeur = 1\nhauteur = 1\nfichiers = [{fichiers}]"
        ))
        .unwrap()
        .elements()
        .unwrap()
    }

    #[test]
    fn dossier_d_essai_date_fixe_puis_supprime() {
        let elements =
            elements(r#""Photos/vacances.jpg:52000", "Vide/", "notes.txt:2048@90", "zero.txt""#);
        let nom = format!("essai-unitaire-{}", std::process::id());
        let essai = DossierEssai::preparer(&nom, &elements, &[]).unwrap();
        let chemin = essai.chemin.clone();
        assert!(
            !chemin.to_string_lossy().contains('~'),
            "nom long : {}",
            chemin.display()
        );
        let date = SystemTime::UNIX_EPOCH + DATE_FIXE;
        for (relatif, taille) in [
            ("", None),
            ("Photos", None),
            ("Photos/vacances.jpg", Some(52_000)),
            ("Vide", None),
            ("notes.txt", Some(2048)),
            ("zero.txt", Some(0)),
        ] {
            let meta = std::fs::metadata(chemin.join(relatif)).unwrap();
            let plus = Duration::from_secs(if relatif == "notes.txt" { 90 } else { 0 });
            assert_eq!(meta.modified().unwrap(), date + plus, "{relatif}");
            match taille {
                None => assert!(meta.is_dir(), "{relatif}"),
                Some(t) => assert_eq!(meta.len(), t, "{relatif}"),
            }
        }
        // Un second rendu du même scénario pendant le premier sort en erreur.
        let e = DossierEssai::preparer(&nom, &elements, &[]).err().unwrap();
        assert!(e.contains("Un autre rendu"), "{e}");
        let verrou = essai.chemin_du_verrou.clone();
        drop(essai);
        assert!(!chemin.exists(), "dossier supprimé");
        assert!(!verrou.exists(), "verrou supprimé");
    }

    /// Une racine à ce test seul, sous `%TEMP%`, que le test supprime lui-même.
    fn racine_d_essai(nom: &str) -> PathBuf {
        std::env::temp_dir().join(format!("recif-rendu-essai-{nom}-{}", std::process::id()))
    }

    #[test]
    fn la_racine_vide_est_retiree_a_la_fin_du_rendu() {
        let racine = racine_d_essai("vide");
        let essai =
            DossierEssai::preparer_sous(&racine, "scenario", &elements(r#""a.txt:1""#), &[])
                .unwrap();
        assert!(racine.is_dir(), "la racine existe pendant le rendu");
        drop(essai);
        assert!(
            !racine.exists(),
            "racine vide retirée : {}",
            racine.display()
        );
    }

    #[test]
    fn la_racine_tenue_par_un_autre_rendu_reste() {
        let racine = racine_d_essai("occupee");
        let premier =
            DossierEssai::preparer_sous(&racine, "premier", &elements(r#""a.txt:1""#), &[])
                .unwrap();
        let second =
            DossierEssai::preparer_sous(&racine, "second", &elements(r#""b.txt:1""#), &[]).unwrap();
        drop(premier);
        assert!(racine.is_dir(), "le second rendu tient encore la racine");
        assert!(second.chemin.join("b.txt").exists(), "rien n'est abîmé");
        drop(second);
        assert!(!racine.exists(), "le dernier rendu la retire");
    }

    #[test]
    fn verrou_d_un_rendu_mort_repris_et_reste_vide() {
        let elements = elements(r#""a.txt:1""#);
        let nom = "essai-unitaire-mort";
        let racine = racine_d_essai("mort");
        let longue = chemin_long(&racine);
        std::fs::create_dir_all(longue.join(nom).join("ancien")).unwrap();
        std::fs::write(longue.join(format!("{nom}.verrou")), b"").unwrap();
        let essai = DossierEssai::preparer_sous(&racine, nom, &elements, &[]).unwrap();
        assert!(!essai.chemin.join("ancien").exists(), "reste vidé");
        assert!(essai.chemin.join("a.txt").exists());
        drop(essai);
        assert!(!longue.join(nom).exists());
        assert!(!racine.exists(), "la racine d'essai est retirée aussi");
    }
}
