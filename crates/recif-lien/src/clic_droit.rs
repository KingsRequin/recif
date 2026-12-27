//! L'entrée d'un assistant au clic droit de Windows, accordée au réglage. L'installation dit quelles clés simples elle
//! doit avoir ([`Simples`]) ; elles sont en place si l'assistant est voulu et installé, retirées sinon. Le menu court
//! lit le réglage lui-même (`recif-menu`).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use recif_core::assistants::Assistant;

use crate::assistants::{Lot, lots};
use crate::cles::{Cle, PORTE};
use crate::pose::{Etat, Pose};
use crate::registre::RegistreEcrit;
use crate::reglages::{Reglages, Simples};

/// La page de réglages et une mise à jour peuvent changer les mêmes clés à la fois, sur deux ouvriers : chacune son tour.
static TOUR: Mutex<()> = Mutex::new(());

pub struct ClicDroit<'a> {
    /// Les clés que Windows lit.
    pub classes: &'a dyn RegistreEcrit,
    pub reglages: Reglages<'a>,
    /// Celui de la porte.
    pub dossier: &'a Path,
}

impl ClicDroit<'_> {
    /// L'installation place l'entrée : ces clés simples, et le menu court pour le reste.
    pub fn placer(&self, assistant: Assistant, voulues: Simples, installe: bool) -> io::Result<()> {
        let _tour = TOUR.lock().unwrap_or_else(PoisonError::into_inner);
        self.reglages.noter_installe(assistant, installe)?;
        self.reglages.noter_simples(assistant, Some(voulues))?;
        self.accorder(assistant)
    }

    /// Il ne reste rien de l'entrée, que le choix.
    pub fn retirer(&self, assistant: Assistant) -> io::Result<()> {
        let _tour = TOUR.lock().unwrap_or_else(PoisonError::into_inner);
        self.poser(assistant, Simples::Aucune)?;
        self.reglages.noter_simples(assistant, None)
    }

    /// Le choix de l'utilisateur, tout de suite. En erreur, il redevient celui d'avant.
    pub fn choisir(&self, assistant: Assistant, oui: bool) -> io::Result<()> {
        let _tour = TOUR.lock().unwrap_or_else(PoisonError::into_inner);
        let avant = self.reglages.lire()?.voulus.a(assistant);
        self.reglages.vouloir(assistant, oui)?;
        let issue = self.accorder(assistant);
        if issue.is_err() && avant != oui {
            self.reglages.vouloir(assistant, avant)?;
            // Le premier échec est celui qui se dit ; ce retour fait ce qu'il peut.
            let _ = self.accorder(assistant);
        }
        issue
    }

    /// Un assistant installé ou parti depuis.
    pub fn constater(&self, assistant: Assistant, installe: bool) -> io::Result<()> {
        let _tour = TOUR.lock().unwrap_or_else(PoisonError::into_inner);
        if self.reglages.lire()?.installes.a(assistant) == installe {
            return Ok(());
        }
        self.reglages.noter_installe(assistant, installe)?;
        self.accorder(assistant)
    }

    /// Sans l'installation, rien ne se pose : la porte n'est peut-être pas là.
    fn accorder(&self, assistant: Assistant) -> io::Result<()> {
        let simples = self.reglages.simples(assistant)?;
        let montre = self.reglages.montre(assistant)?;
        let voulues = simples.filter(|_| montre);
        self.poser(assistant, voulues.unwrap_or(Simples::Aucune))
    }

    /// Va au bout des deux lots, et rend le premier échec : un lot qui échoue est comme avant, et l'autre n'en dépend
    /// pas.
    fn poser(&self, assistant: Assistant, voulues: Simples) -> io::Result<()> {
        let dossiers = self.regler(assistant, 0, voulues == Simples::Toutes);
        dossiers.and(self.regler(assistant, 1, voulues != Simples::Aucune))
    }

    /// Prend ou rend le lot de ce `rang`. Les deux assistants partagent les clés qui portent les leurs
    /// (« Directory\shell ») : seul le premier posé sait qu'il les a créées. C'est toujours Claude Code : quand le sien
    /// change, celui de Codex s'enlève d'abord et revient après. Le dernier parti ne laisse ainsi rien.
    fn regler(&self, assistant: Assistant, rang: usize, pose: bool) -> io::Result<()> {
        let [claude, codex] = Assistant::TOUS.map(|a| self.a_poser(&lots(a)[rang]));
        let changer = |lot: &APoser| {
            if pose {
                lot.pose().prendre(self.classes)
            } else {
                lot.pose().rendre(self.classes)
            }
        };
        if assistant == Assistant::Codex {
            return changer(&codex);
        }
        let en_place =
            |lot: &APoser| Ok::<_, io::Error>(lot.pose().etat(self.classes)? == Etat::Allume);
        let a_remettre = en_place(&claude)? != pose && en_place(&codex)?;
        if a_remettre {
            codex.pose().rendre(self.classes)?;
        }
        let issue = changer(&claude);
        if a_remettre {
            let remis = codex.pose().prendre(self.classes);
            return issue.and(remis);
        }
        issue
    }

    fn a_poser(&self, lot: &Lot) -> APoser {
        APoser {
            cles: lot.cles(&self.dossier.join(PORTE)),
            sauvegarde: self.dossier.join(lot.sauvegarde),
        }
    }
}

/// Un lot, prêt à se prendre ou à se rendre.
struct APoser {
    cles: Vec<Cle>,
    sauvegarde: PathBuf,
}

impl APoser {
    fn pose(&self) -> Pose<'_> {
        Pose {
            cles: &self.cles,
            sauvegarde: &self.sauvegarde,
        }
    }
}

#[cfg(test)]
mod tests {
    use recif_core::assistants::Assistants;
    use tempfile::TempDir;

    use super::*;
    use crate::cles::{Brut, Valeur};
    use crate::faux::{Refus, RegistreFaux};

    struct Banc {
        classes: RegistreFaux,
        reglages: RegistreFaux,
        dossier: TempDir,
    }

    impl Banc {
        fn nouveau() -> Self {
            Self {
                classes: RegistreFaux::default(),
                reglages: RegistreFaux::default(),
                dossier: tempfile::tempdir().unwrap(),
            }
        }

        fn clic_droit(&self) -> ClicDroit<'_> {
            ClicDroit {
                classes: &self.classes,
                reglages: Reglages(&self.reglages),
                dossier: self.dossier.path(),
            }
        }

        /// Les entrées simples en place, par lieu et par nom.
        fn entrees(&self) -> Vec<String> {
            let image = self.classes.image();
            let entrees = image.keys().filter(|cle| cle.ends_with(r"\command"));
            let sans = |cle: &String| cle.replace(r"\shell\recif.", " ").replace(r"\command", "");
            entrees.map(sans).collect()
        }
    }

    const CLAUDE: [&str; 3] = [
        r"directory\background claudecode",
        "directory claudecode",
        "drive claudecode",
    ];
    const CODEX: [&str; 3] = [
        r"directory\background codex",
        "directory codex",
        "drive codex",
    ];

    /// Les quatre combinaisons, dans les clés simples, sans rien laisser derrière.
    #[test]
    fn les_cles_simples_suivent_le_reglage() {
        let banc = Banc::nouveau();
        banc.classes.creer(r"Directory\shell\Autre");
        let avant = banc.classes.image();
        let clic = banc.clic_droit();
        for assistant in Assistant::TOUS {
            clic.placer(assistant, Simples::Toutes, true).unwrap();
        }
        for (claude, codex) in [(true, true), (true, false), (false, true), (false, false)] {
            clic.choisir(Assistant::ClaudeCode, claude).unwrap();
            clic.choisir(Assistant::Codex, codex).unwrap();
            let mut attendues: Vec<&str> = Vec::new();
            attendues.extend(CLAUDE.iter().filter(|_| claude));
            attendues.extend(CODEX.iter().filter(|_| codex));
            attendues.sort();
            let mut entrees = banc.entrees();
            entrees.sort();
            assert_eq!(entrees, attendues, "{claude} {codex}");
        }
        assert_eq!(banc.classes.image(), avant);
        assert_eq!(banc.dossier.path().read_dir().unwrap().count(), 0);
        // Une installation qui met à jour respecte le choix.
        clic.placer(Assistant::Codex, Simples::Toutes, true)
            .unwrap();
        assert!(banc.entrees().is_empty());
    }

    /// Dans quelque ordre que les entrées viennent et partent, les clés qui les portaient partent avec la dernière.
    #[test]
    fn les_cles_communes_partent_avec_la_derniere_entree() {
        let [claude, codex] = Assistant::TOUS;
        for pose in [[claude, codex], [codex, claude]] {
            for retrait in [[claude, codex], [codex, claude]] {
                let banc = Banc::nouveau();
                let clic = banc.clic_droit();
                for assistant in pose {
                    clic.placer(assistant, Simples::Toutes, true).unwrap();
                }
                assert_eq!(banc.entrees().len(), 6);
                clic.retirer(retrait[0]).unwrap();
                assert_eq!(banc.entrees().len(), 3, "{pose:?} {retrait:?}");
                clic.retirer(retrait[1]).unwrap();
                assert!(banc.classes.image().is_empty(), "{pose:?} {retrait:?}");
            }
        }
    }

    #[test]
    fn le_menu_court_prend_la_place_des_cles_simples() {
        let banc = Banc::nouveau();
        let clic = banc.clic_droit();
        let codex = Assistant::Codex;
        clic.placer(codex, Simples::Toutes, true).unwrap();
        clic.placer(codex, Simples::Disques, true).unwrap();
        assert_eq!(banc.entrees(), ["drive codex"]);
        clic.placer(codex, Simples::Aucune, true).unwrap();
        assert!(banc.entrees().is_empty());
        // Éteint puis rallumé, il n'y revient pas : le paquet le montre déjà.
        clic.choisir(codex, false).unwrap();
        clic.choisir(codex, true).unwrap();
        assert!(banc.entrees().is_empty());
        assert!(clic.reglages.lire().unwrap().au_clic_droit.a(codex));
        clic.retirer(codex).unwrap();
        assert!(!clic.reglages.lire().unwrap().au_clic_droit.a(codex));
    }

    #[test]
    fn un_assistant_absent_n_a_pas_d_entree() {
        let banc = Banc::nouveau();
        let clic = banc.clic_droit();
        let codex = Assistant::Codex;
        clic.placer(codex, Simples::Toutes, false).unwrap();
        assert!(banc.entrees().is_empty());
        // Installé depuis, il l'a ; parti, il ne l'a plus. Le choix n'a pas bougé.
        clic.constater(codex, true).unwrap();
        assert_eq!(banc.entrees().len(), 3);
        clic.constater(codex, false).unwrap();
        assert!(banc.entrees().is_empty());
        assert_eq!(clic.reglages.lire().unwrap().voulus, Assistants::TOUS);
    }

    /// `-SansLien` : ni porte, ni entrée ; le choix se garde pour plus tard.
    #[test]
    fn sans_l_installation_rien_ne_se_pose() {
        let banc = Banc::nouveau();
        let clic = banc.clic_droit();
        clic.choisir(Assistant::ClaudeCode, false).unwrap();
        clic.choisir(Assistant::Codex, true).unwrap();
        assert!(banc.classes.image().is_empty());
        assert!(!clic.reglages.montre(Assistant::ClaudeCode).unwrap());
    }

    #[test]
    fn un_choix_refuse_par_windows_redevient_celui_d_avant() {
        let banc = Banc::nouveau();
        let clic = banc.clic_droit();
        let claude = Assistant::ClaudeCode;
        clic.placer(claude, Simples::Toutes, true).unwrap();
        let avant = banc.classes.image();
        banc.classes.gestes();
        banc.classes.refus.set(Refus::DepuisLe(0));
        assert!(clic.choisir(claude, false).is_err());
        assert!(clic.reglages.montre(claude).unwrap());
        assert_eq!(banc.classes.image(), avant);
    }

    /// Une entrée d'une version d'avant, posée sans note, avec sa sauvegarde : reprise, puis rendue en entier.
    #[test]
    fn une_entree_d_avant_se_reprend() {
        let banc = Banc::nouveau();
        let porte = banc.dossier.path().join(PORTE);
        for lot in &lots(Assistant::ClaudeCode) {
            let pose = Pose {
                cles: &lot.cles(&porte),
                sauvegarde: &banc.dossier.path().join(lot.sauvegarde),
            };
            pose.prendre(&banc.classes).unwrap();
        }
        let posees = banc.classes.image();
        let clic = banc.clic_droit();
        clic.placer(Assistant::ClaudeCode, Simples::Toutes, true)
            .unwrap();
        assert_eq!(banc.classes.image(), posees);
        clic.choisir(Assistant::ClaudeCode, false).unwrap();
        assert!(banc.classes.image().is_empty());
    }

    #[test]
    fn un_lot_refuse_ne_retient_pas_l_autre() {
        let banc = Banc::nouveau();
        let clic = banc.clic_droit();
        clic.placer(Assistant::ClaudeCode, Simples::Toutes, true)
            .unwrap();
        let commande = Valeur::nouvelle(r"Drive\shell\Recif.ClaudeCode\command", "");
        let porte = banc.dossier.path().join(PORTE);
        let attendue = format!(r#""{}" --claude "%V""#, porte.display());
        assert_eq!(
            banc.classes.lire(&commande).unwrap(),
            Some(Brut::texte(attendue))
        );
        // Une sauvegarde illisible : ce lot reste entier.
        let sauvegarde = banc.dossier.path().join("claude.json");
        std::fs::remove_file(&sauvegarde).unwrap();
        std::fs::create_dir(&sauvegarde).unwrap();
        assert!(clic.retirer(Assistant::ClaudeCode).is_err());
        assert_eq!(banc.entrees(), CLAUDE[..2]);
    }
}
