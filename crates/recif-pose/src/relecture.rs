//! Relire une Release avant de l'envoyer, comme le fera le Récif de quelqu'un d'autre : mêmes clés, mêmes limites, même
//! décompression. `recif.exe --relire <dossier>` le fait pour `scripts/empaqueter.ps1` et `scripts/publier.ps1` ; il ne pose et
//! ne retient rien, une version publiée le sait donc aussi.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::cles::{CLES, Cle};
use crate::disque;
use crate::epreuve::lecteur_de;
use crate::manifeste::{self, EXE, Fichier, LECTEUR, Version};
use crate::source::{self, Dossier, MANIFESTE, Panne, SIGNATURE};

pub const RELIRE: &str = "--relire";
/// Le code de sortie d'une Release juste, que personne n'a encore signée.
const SANS_SIGNATURE: u8 = 3;

/// Ce qu'une Release contient, tout vérifié.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relue {
    pub version: Version,
    /// Faux : il n'y a pas de signature. Une signature fausse, elle, arrête la relecture.
    pub signee: bool,
    /// Celle que `recif.exe` porte dans ses ressources.
    portee: Option<Version>,
    /// La DLL que `recif.exe` charge.
    voulu: Option<String>,
    fichiers: Vec<Fichier>,
}

/// Vérifie tout ce qui est dans `dossier`, en passant par `temporaire`, qui doit être à nous.
pub fn relire(dossier: &Path, cles: &[Cle], temporaire: &Path) -> Result<Relue, Panne> {
    const AUCUNE: Version = Version {
        majeure: 0,
        mineure: 0,
        correctif: 0,
    };
    let octets = fs::read(dossier.join(MANIFESTE))?;
    let signature = match fs::read(dossier.join(SIGNATURE)) {
        Ok(lue) => Some(source::en_signature(lue)?),
        Err(erreur) if erreur.kind() == io::ErrorKind::NotFound => None,
        Err(erreur) => return Err(erreur.into()),
    };
    let manifeste = match &signature {
        Some(signature) => manifeste::lire(&octets, signature, cles, AUCUNE)?,
        None => manifeste::analyser(&octets)?,
    };
    let source = Dossier::a_relire(dossier.to_owned());
    for fichier in &manifeste.fichiers {
        let cible = temporaire.join(&fichier.nom);
        source::prendre(&source, manifeste.version, fichier, &cible)?;
    }
    let exe = temporaire.join(EXE);
    Ok(Relue {
        version: manifeste.version,
        signee: signature.is_some(),
        portee: disque::version_de(&exe),
        voulu: lecteur_de(&fs::read(&exe)?),
        fichiers: manifeste.fichiers,
    })
}

impl Relue {
    /// Ce que le Récif d'un autre n'accepterait pas, ou accepterait à tort.
    fn defaut(&self) -> Option<String> {
        if self.portee != Some(self.version) {
            // Se croyant plus vieille, elle se reposerait sans fin.
            return Some(match self.portee {
                Some(portee) => format!(
                    "recif.exe est de la version {portee}, le manifeste de la {}",
                    self.version
                ),
                None => "recif.exe ne dit pas sa version".into(),
            });
        }
        let lecteurs = || {
            let dll = |f: &&Fichier| f.nom.starts_with(LECTEUR) && f.nom.ends_with(".dll");
            self.fichiers.iter().filter(dll)
        };
        for lecteur in lecteurs() {
            if self.voulu.as_ref() != Some(&lecteur.nom) {
                return Some(format!("recif.exe ne charge pas {}", lecteur.nom));
            }
            let debut = lecteur.nom[LECTEUR.len()..].trim_end_matches(".dll");
            if !lecteur.sha256.starts_with(debut) {
                return Some(format!("{} n'a pas l'empreinte de son nom", lecteur.nom));
            }
            // La licence de la DLL demande que ses textes l'accompagnent.
            let textes = textes_du_lecteur(&lecteur.nom);
            if !self.fichiers.iter().any(|fichier| fichier.nom == textes) {
                return Some(format!("{textes} manque"));
            }
        }
        None
    }
}

/// Le fichier des licences de cette DLL, posé à côté d'elle.
pub(crate) fn textes_du_lecteur(dll: &str) -> String {
    format!("{}-licences.txt", dll.trim_end_matches(".dll"))
}

/// `--relire <dossier>`, si c'est ce que demande la ligne. Code 0 : tout est juste et signé, 3 : juste et pas signé, 1 : refusé.
/// La version va sur la sortie ordinaire, le refus sur celle des erreurs.
pub fn servir(mut arguments: impl Iterator<Item = OsString>) -> Option<ExitCode> {
    if arguments.next()? != RELIRE {
        return None;
    }
    let dossier = arguments.next().filter(|_| arguments.next().is_none());
    let temporaire = std::env::temp_dir().join(format!("recif-relire-{}", std::process::id()));
    let issue = match dossier.map(PathBuf::from) {
        None => Err("--relire : un dossier est attendu".to_owned()),
        Some(dossier) => disque::creer_dossier_neuf(&temporaire)
            .map_err(Panne::from)
            .and_then(|()| {
                let resultat = relire(&dossier, &CLES, &temporaire);
                disque::effacer_dossier(&temporaire)?;
                resultat
            })
            .map_err(|panne| panne.to_string())
            .and_then(|relue| relue.defaut().map_or(Ok(relue), Err)),
    };
    Some(match issue {
        Ok(relue) => {
            println!("{}", relue.version);
            ExitCode::from(if relue.signee { 0 } else { SANS_SIGNATURE })
        }
        Err(quoi) => {
            eprintln!("{quoi}");
            ExitCode::FAILURE
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::essais::version;
    use crate::manifeste::Refus;
    use tempfile::TempDir;

    fn neuve() -> TempDir {
        let ici = tempfile::tempdir().unwrap();
        let vraie = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/donnees/neuve");
        for entree in fs::read_dir(vraie).unwrap() {
            let entree = entree.unwrap();
            fs::copy(entree.path(), ici.path().join(entree.file_name())).unwrap();
        }
        ici
    }

    fn relue(dossier: &TempDir) -> Result<Relue, Panne> {
        let temporaire = tempfile::tempdir().unwrap();
        relire(dossier.path(), &CLES, temporaire.path())
    }

    #[test]
    fn relire_ne_touche_pas_a_un_dossier_deja_la() {
        let dossier = std::env::temp_dir().join(format!("recif-relire-{}", std::process::id()));
        fs::create_dir(&dossier).unwrap();
        let temoin = dossier.join("a-garder.txt");
        fs::write(&temoin, "à quelqu'un").unwrap();
        let source = neuve();
        for argument in [None, Some(source.path().as_os_str().to_owned())] {
            let mots = std::iter::once(OsString::from(RELIRE)).chain(argument);
            assert_eq!(servir(mots), Some(ExitCode::FAILURE));
            assert_eq!(fs::read_to_string(&temoin).unwrap(), "à quelqu'un");
        }
        fs::remove_file(temoin).unwrap();
        fs::remove_dir(dossier).unwrap();
    }

    #[test]
    fn une_release_se_relit_signee_ou_pas_encore() {
        let dossier = neuve();
        let lue = relue(&dossier).unwrap();
        assert_eq!((lue.version, lue.signee), (version("0.2.0"), true));
        assert_eq!(lue.fichiers.len(), 3);
        fs::remove_file(dossier.path().join(SIGNATURE)).unwrap();
        assert!(!relue(&dossier).unwrap().signee);
    }

    #[test]
    fn une_release_changee_ne_se_relit_pas() {
        let dossier = neuve();
        let refusee = |refus| Err(Panne::Refusee(refus));
        fs::copy(
            dossier.path().join("etrangere.minisig"),
            dossier.path().join(SIGNATURE),
        )
        .unwrap();
        assert_eq!(relue(&dossier), refusee(Refus::Signature));
        // Pas encore signée, un fichier changé se voit quand même.
        fs::remove_file(dossier.path().join(SIGNATURE)).unwrap();
        let porte = dossier.path().join("recif-porte.exe.xz");
        let mut octets = fs::read(&porte).unwrap();
        octets[30] ^= 1;
        fs::write(&porte, octets).unwrap();
        let refus = Refus::Fichier("recif-porte.exe".into());
        assert_eq!(relue(&dossier), refusee(refus));
        fs::remove_file(porte).unwrap();
        assert!(matches!(relue(&dossier), Err(Panne::Disque(_))));
    }

    #[test]
    fn la_version_et_le_lecteur_de_l_exe_sont_ceux_du_manifeste() {
        let fichier = |nom: &str| Fichier {
            nom: nom.into(),
            taille: 1,
            sha256: format!("0123456789ab{:052}", 0),
            comprime: manifeste::Comprime {
                taille: 1,
                sha256: String::new(),
            },
        };
        let juste = Relue {
            version: version("0.2.0"),
            signee: false,
            portee: Some(version("0.2.0")),
            voulu: Some("libmpv-0123456789ab.dll".into()),
            fichiers: [
                "recif.exe",
                "libmpv-0123456789ab.dll",
                "libmpv-0123456789ab-licences.txt",
            ]
            .map(fichier)
            .into(),
        };
        assert_eq!(juste.defaut(), None);
        // Publiée sans vidéo (R3024).
        let sans = vec![fichier("recif.exe")];
        assert_eq!(
            Relue {
                fichiers: sans,
                ..juste.clone()
            }
            .defaut(),
            None
        );
        let autre = || vec![fichier("recif.exe"), fichier("libmpv-ffffffffffff.dll")];
        let fausses = [
            Relue {
                portee: None,
                ..juste.clone()
            },
            Relue {
                portee: Some(version("0.1.0")),
                ..juste.clone()
            },
            Relue {
                voulu: None,
                ..juste.clone()
            },
            Relue {
                fichiers: autre(),
                ..juste.clone()
            },
            Relue {
                fichiers: autre(),
                voulu: Some("libmpv-ffffffffffff.dll".into()),
                ..juste.clone()
            },
            Relue {
                fichiers: juste.fichiers[..2].to_vec(),
                ..juste.clone()
            },
        ];
        for fausse in fausses {
            assert!(fausse.defaut().is_some(), "{fausse:?}");
        }
    }
}
