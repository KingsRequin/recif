use std::cell::Cell;
use std::fs;

use tempfile::TempDir;

use super::*;
use crate::cles::Valeur;
use crate::faux::{Refus, RegistreFaux};

/// Ce que Windows verrait d'un registre où vivent les verbes de la machine.
struct FausseVue<'a> {
    registre: &'a RegistreFaux,
    /// Une clé « shell » de l'utilisateur y cache celle de la machine.
    cache: bool,
    prevenu: Cell<u32>,
}

impl Vue for FausseVue<'_> {
    fn verbes(&self) -> io::Result<Vec<String>> {
        if self.cache && self.registre.sous_cles(VERBES)?.is_some() {
            return Ok(vec![r"Folder\shell\open".into()]);
        }
        Ok(vec![
            r"Folder\shell\Open".into(),
            r"Folder\shell\pintohome".into(),
        ])
    }

    fn prevenir(&self) {
        self.prevenu.set(self.prevenu.get() + 1);
    }
}

struct Banc {
    registre: RegistreFaux,
    dossier: TempDir,
}

impl Banc {
    fn nouveau() -> Self {
        let dossier = tempfile::tempdir().unwrap();
        fs::write(dossier.path().join(PORTE), "porte").unwrap();
        let registre = RegistreFaux::default();
        registre.creer("CLSID");
        Self { registre, dossier }
    }

    /// Fait ce geste ; rend aussi combien de fois Windows a été prévenu.
    fn faire<T>(&self, cache: bool, geste: impl FnOnce(&Interrupteur) -> T) -> (T, u32) {
        let vue = FausseVue {
            registre: &self.registre,
            cache,
            prevenu: Cell::new(0),
        };
        let rendu = geste(&Interrupteur {
            registre: &self.registre,
            vue: &vue,
            dossier: self.dossier.path(),
        });
        (rendu, vue.prevenu.get())
    }

    fn etat(&self) -> Etat {
        self.faire(false, |i| i.etat()).0.unwrap()
    }

    fn fichiers(&self) -> usize {
        self.dossier.path().read_dir().unwrap().count()
    }
}

/// Les dossiers, et eux seuls : Win+E a son réglage et son écoute.
#[test]
fn les_cles_de_l_interrupteur() {
    let cles = cles(Path::new(r"C:\a b\recif-porte.exe"));
    let dites: Vec<_> = cles.iter().map(|c| (&*c.chemin, &c.valeurs[..])).collect();
    let valeurs = |commande: &str| {
        [
            ("", Brut::texte(commande)),
            ("DelegateExecute", Brut::texte("")),
        ]
    };
    let dossier = valeurs(r#""C:\a b\recif-porte.exe" "%1""#);
    assert_eq!(
        dites,
        [
            (r"Folder\shell\open\command", &dossier[..]),
            (r"Folder\shell\explore\command", &dossier[..]),
        ]
    );
}

#[test]
fn allumer_puis_eteindre_rend_le_registre() {
    let banc = Banc::nouveau();
    let avant = banc.registre.image();
    let (issue, prevenu) = banc.faire(false, |i| i.allumer());
    issue.unwrap();
    assert_eq!((banc.etat(), prevenu), (Etat::Allume, 1));
    let (issue, prevenu) = banc.faire(false, |i| i.eteindre());
    issue.unwrap();
    assert_eq!((banc.etat(), prevenu), (Etat::Eteint, 1));
    assert_eq!(banc.registre.image(), avant);
    assert_eq!(banc.fichiers(), 1);
}

#[test]
fn eteint_eteindre_ne_previent_personne() {
    let banc = Banc::nouveau();
    let (issue, prevenu) = banc.faire(false, |i| i.eteindre());
    issue.unwrap();
    assert_eq!(prevenu, 0);
    assert!(banc.registre.gestes().is_empty());
}

#[test]
fn des_verbes_caches_eteignent_aussitot() {
    let banc = Banc::nouveau();
    let avant = banc.registre.image();
    let (issue, _) = banc.faire(true, |i| i.allumer());
    assert!(issue.unwrap_err().to_string().contains("pintohome"));
    assert_eq!(banc.registre.image(), avant);
    assert_eq!(banc.fichiers(), 1);
}

#[test]
fn sans_porte_rien_ne_s_ecrit() {
    let banc = Banc::nouveau();
    fs::remove_file(banc.dossier.path().join(PORTE)).unwrap();
    assert!(banc.faire(false, |i| i.allumer()).0.is_err());
    assert!(banc.registre.gestes().is_empty());
    assert_eq!(banc.fichiers(), 0);
}

/// Supprimée, ou en quarantaine : Windows lancerait un programme absent.
#[test]
fn la_porte_partie_les_cles_se_rendent() {
    let banc = Banc::nouveau();
    let avant = banc.registre.image();
    assert!(!banc.faire(false, |i| i.eteindre_sans_porte()).0.unwrap());
    banc.faire(false, |i| i.allumer()).0.unwrap();
    let (fait, prevenu) = banc.faire(false, |i| i.eteindre_sans_porte());
    assert_eq!((fait.unwrap(), prevenu), (false, 0), "elle est là");
    fs::remove_file(banc.dossier.path().join(PORTE)).unwrap();
    assert_eq!(banc.etat(), Etat::SansPorte);
    let (fait, prevenu) = banc.faire(false, |i| i.eteindre_sans_porte());
    assert_eq!((fait.unwrap(), prevenu), (true, 1));
    assert_eq!(banc.etat(), Etat::Eteint);
    assert_eq!(banc.registre.image(), avant);
}

#[test]
fn un_allumage_refuse_a_chaque_rang_laisse_tout_comme_avant() {
    for rang in 0.. {
        let banc = Banc::nouveau();
        let avant = banc.registre.image();
        banc.registre.refus.set(Refus::Le(rang));
        let (issue, _) = banc.faire(false, |i| i.allumer());
        banc.registre.refus.set(Refus::Aucun);
        if issue.is_ok() {
            assert!(rang >= 6, "{rang} écritures");
            return;
        }
        assert_eq!(banc.registre.image(), avant, "rang {rang}");
        assert_eq!(banc.fichiers(), 1, "rang {rang}");
    }
}

#[test]
fn une_valeur_reprise_par_un_autre_se_dit_et_reste() {
    let banc = Banc::nouveau();
    banc.faire(false, |i| i.allumer()).0.unwrap();
    let autre = Brut::texte(r#""C:\autre.exe" "%1""#);
    let cle = r"Folder\shell\explore\command";
    banc.registre.ailleurs(cle, "", autre.clone());
    assert_eq!(banc.etat(), Etat::EnPartie);
    banc.faire(false, |i| i.eteindre()).0.unwrap();
    assert_eq!(banc.etat(), Etat::Eteint);
    let lue = banc.registre.lire(&Valeur::nouvelle(cle, "")).unwrap();
    assert_eq!(lue, Some(autre));
}

/// Lit le vrai registre, sans y écrire.
#[test]
fn windows_dit_ses_verbes() {
    let verbes = VueDeWindows.verbes().unwrap();
    for verbe in [r"Folder\shell\open", r"Folder\shell\pintohome"] {
        assert!(verbes.iter().any(|v| meme_nom(v, verbe)), "{verbes:?}");
    }
}

#[test]
#[should_panic(expected = "garde-fou du registre")]
fn un_essai_ne_previent_pas_windows() {
    VueDeWindows.prevenir();
}
