//! Poser et retirer les clés de la porte, à la demande des scripts : les entrées des assistants, et
//! l'interrupteur « Ouvrir les dossiers de Windows dans Récif ».

use std::env;
use std::io;
use std::path::{Path, PathBuf};

use recif_core::assistants::{Assistant, Assistants};
use recif_lien::cles::PORTE;
use recif_lien::clic_droit::ClicDroit;
use recif_lien::explorateur::{Interrupteur, SansVue, Vue, VueDeWindows};
use recif_lien::lieu;
use recif_lien::pose::Etat;
use recif_lien::registre::{RegistreDeWindows, RegistreEcrit};
use recif_lien::reglages::{Lus, Reglages, Simples};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Geste {
    /// L'entrée de cet assistant, par ces clés simples ; un paquet du menu court montre le reste. Éteint ou absent de ce
    /// PC, il n'en a aucune.
    Placer(Assistant, Simples),
    /// Tout ce que cet assistant a au clic droit.
    Retirer(Assistant),
    /// L'interrupteur.
    Allumer,
    Rendre,
}

/// Où les clés s'écrivent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Racine {
    Windows,
    /// Celle d'un essai, que Windows ne lit pas ; la porte agit alors là où elle est.
    Essai(u32),
}

pub fn faire(geste: Geste, racine: Racine) -> io::Result<()> {
    let (registre, vue, dossier) = ou(racine)?;
    if racine == Racine::Windows && matches!(geste, Geste::Placer(..) | Geste::Allumer) {
        exiger_installee(&env::current_exe()?, &dossier)?;
    }
    let reglages = registre_des_reglages(racine);
    let lien = Lien {
        classes: &registre,
        reglages: &reglages,
        vue,
        dossier: &dossier,
    };
    lien.appliquer(geste, installes)
}

fn installes() -> Assistants {
    if !recif_lien::EN_ESSAI {
        return recif_sys::ouvrir::assistants_et_terminal().0;
    }
    Assistants::TOUS
}

/// L'interrupteur, tel que le registre le montre.
pub fn etat(racine: Racine) -> io::Result<Etat> {
    let (registre, vue, dossier) = ou(racine)?;
    interrupteur(&registre, vue, &dossier).etat()
}

/// Ce que disent les réglages : le script dit ainsi ce qui se montre vraiment.
pub fn reglages(racine: Racine) -> io::Result<Lus> {
    Reglages(&registre_des_reglages(racine)).lire()
}

fn registre_des_reglages(racine: Racine) -> RegistreDeWindows {
    match racine {
        Racine::Windows => RegistreDeWindows::a_nous(),
        Racine::Essai(numero) => RegistreDeWindows::d_essai(numero),
    }
}

/// Éteint l'interrupteur d'une porte qui vit dans `dossier` : le sien, sans rien lire de l'environnement que lui donne
/// l'appli qui ouvre un dossier.
pub fn rendre_les_cles(dossier: &Path) -> io::Result<()> {
    let registre = RegistreDeWindows::des_classes();
    interrupteur(&registre, &VueDeWindows, dossier).eteindre()
}

/// Les clés, ce que Windows en voit, et le dossier de la porte.
fn ou(racine: Racine) -> io::Result<(RegistreDeWindows, &'static dyn Vue, PathBuf)> {
    Ok(match racine {
        Racine::Essai(numero) => {
            let exe = env::current_exe()?;
            let ici = exe.parent().unwrap_or(&exe).to_owned();
            (RegistreDeWindows::d_essai(numero), &SansVue, ici)
        }
        Racine::Windows => (
            RegistreDeWindows::des_classes(),
            &VueDeWindows,
            lieu::dossier_de_la_porte()?,
        ),
    })
}

fn interrupteur<'a>(
    registre: &'a dyn RegistreEcrit,
    vue: &'a dyn Vue,
    dossier: &'a Path,
) -> Interrupteur<'a> {
    Interrupteur {
        registre,
        vue,
        dossier,
    }
}

/// Une porte lancée d'ailleurs (une compilation) sait retirer les clés, mais n'en pose pas : elles la viseraient, et
/// mourraient avec elle.
fn exiger_installee(exe: &Path, dossier: &Path) -> io::Result<()> {
    if exe.as_os_str().eq_ignore_ascii_case(dossier.join(PORTE)) {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "la porte ne pose ses clés que depuis {}",
        dossier.display()
    )))
}

struct Lien<'a> {
    classes: &'a dyn RegistreEcrit,
    reglages: &'a dyn RegistreEcrit,
    vue: &'a dyn Vue,
    dossier: &'a Path,
}

impl Lien<'_> {
    fn appliquer(&self, geste: Geste, installes: impl FnOnce() -> Assistants) -> io::Result<()> {
        let interrupteur = interrupteur(self.classes, self.vue, self.dossier);
        let clic_droit = ClicDroit {
            classes: self.classes,
            reglages: Reglages(self.reglages),
            dossier: self.dossier,
        };
        match geste {
            Geste::Allumer => interrupteur.allumer(),
            Geste::Rendre => interrupteur.eteindre(),
            Geste::Placer(assistant, simples) => {
                clic_droit.placer(assistant, simples, installes().a(assistant))
            }
            Geste::Retirer(assistant) => clic_droit.retirer(assistant),
        }
    }
}

#[cfg(test)]
mod tests {
    use recif_lien::cles::{Brut, Valeur};
    use recif_lien::faux::RegistreFaux;

    use super::*;

    #[test]
    fn placer_puis_retirer_rend_le_registre() {
        let dossier = tempfile::tempdir().unwrap();
        let (classes, reglages) = (RegistreFaux::default(), RegistreFaux::default());
        classes.creer("Directory");
        let avant = classes.image();
        let lien = Lien {
            classes: &classes,
            reglages: &reglages,
            vue: &SansVue,
            dossier: dossier.path(),
        };
        let faire = |geste| lien.appliquer(geste, || Assistants::TOUS).unwrap();
        for assistant in Assistant::TOUS {
            faire(Geste::Placer(assistant, Simples::Toutes));
        }
        let porte = dossier.path().join("recif-porte.exe");
        for (nom, option) in [("ClaudeCode", "claude"), ("Codex", "codex")] {
            let cle = format!(r"Drive\shell\Recif.{nom}\command");
            let attendue = format!(r#""{}" --{option} "%V""#, porte.display());
            assert_eq!(
                classes.lire(&Valeur::nouvelle(&cle, "")).unwrap(),
                Some(Brut::texte(attendue))
            );
        }
        for assistant in Assistant::TOUS {
            faire(Geste::Retirer(assistant));
        }
        assert_eq!(classes.image(), avant);
        assert_eq!(dossier.path().read_dir().unwrap().count(), 0);
        // Absent de ce PC, un assistant n'a pas de clé.
        let sans_codex = || Assistants::TOUS.avec(Assistant::Codex, false);
        let codex = Geste::Placer(Assistant::Codex, Simples::Toutes);
        lien.appliquer(codex, sans_codex).unwrap();
        assert_eq!(classes.image(), avant);
    }

    #[test]
    fn seule_la_porte_installee_pose_les_cles_de_windows() {
        let ici = Path::new(r"C:\Local\Recif\porte");
        let installee = |exe: &str| exiger_installee(Path::new(exe), ici).is_ok();
        assert!(installee(r"c:\local\recif\porte\RECIF-PORTE.exe"));
        assert!(!installee(r"D:\target\release\recif-porte.exe"));
    }
}
