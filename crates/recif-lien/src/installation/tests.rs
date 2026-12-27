//! Ce que l'installation garantit, avec un registre et des paquets en mémoire, et
//! de vrais fichiers dans un dossier temporaire. Le dernier essai, à la main, refait le tour au vrai registre.

use std::cell::{Cell, RefCell};
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::rc::Rc;

use tempfile::TempDir;

use super::*;
use crate::essais::RacineDEssai;
use crate::explorateur::SansVue;
use crate::faux::{Image, Panne, PaquetsFaux, Refus, RegistreFaux};
use crate::fichiers::noms;
use crate::fichiers::tests::QuiTourne;
use crate::paquets::COMPAGNONS;
use crate::pose::Etat;

struct Banc {
    registre: Rc<RegistreFaux>,
    paquets: PaquetsFaux,
    racine: TempDir,
    installes: Cell<Assistants>,
    premier_niveau: Cell<bool>,
    allume: Cell<bool>,
    raccourcis: RefCell<usize>,
    /// Les copies ouvertes qui portent un travail que leur hôte n'a pas.
    changees: Cell<usize>,
}

/// Les entrées simples des dossiers, celles des disques, et le paquet, de chaque assistant.
type Entrees = [(bool, bool, bool); 2];
const RIEN: Entrees = [(false, false, false); 2];
const SIMPLES: Entrees = [(true, true, false); 2];
const PAQUET: Entrees = [(false, false, true); 2];
const DOUBLE: Entrees = [(true, true, true); 2];
const NOMS: [&str; 2] = ["Recif.MenuDeWindows", "Recif.MenuDeWindows.Codex"];
const AUTRE: &str = r"Folder\shell\autre\command";

fn simples(registre: &dyn RegistreEcrit) -> [(bool, bool); 2] {
    ["ClaudeCode", "Codex"].map(|nom| {
        let la = |lieu: &str| {
            let cle = format!(r"{lieu}\shell\Recif.{nom}");
            registre.sous_cles(&cle).unwrap().is_some()
        };
        assert_eq!(la("Directory"), la(r"Directory\Background"));
        (la("Directory"), la("Drive"))
    })
}

/// Ces gestes sur le paquet de chacun, avec son entrée simple en place à ce moment.
fn sur_les_deux(gestes: &[&str]) -> Vec<String> {
    let un = |rang: usize| {
        let gestes = gestes.iter();
        gestes.map(move |geste| format!("{geste} {} [simple]", NOMS[rang]))
    };
    un(0).chain(un(1)).collect()
}

impl Banc {
    fn nouveau() -> Self {
        let registre = Rc::new(RegistreFaux::default());
        // Ce qu'un autre logiciel y a mis.
        registre.ailleurs(AUTRE, "", Brut::texte("autre.exe"));
        registre.ailleurs(DEMARRAGE, "Autre", Brut::texte("autre.exe"));
        let vu = registre.clone();
        // Son entrée simple est en place.
        let temoin = move |nom: &str| {
            let rang = usize::from(nom == NOMS[1]);
            let la = simples(&*vu)[rang] == (true, true);
            (if la { "simple" } else { "rien" }).to_owned()
        };
        let mut paquets = PaquetsFaux::default();
        paquets.temoin = Some(Box::new(temoin));
        let banc = Self {
            registre,
            paquets,
            racine: tempfile::tempdir().unwrap(),
            installes: Cell::new(Assistants::TOUS),
            premier_niveau: Cell::new(true),
            allume: Cell::new(false),
            raccourcis: RefCell::default(),
            changees: Cell::new(0),
        };
        let packaging = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\packaging");
        fs::create_dir_all(banc.lieux().compagnons).unwrap();
        fs::create_dir_all(banc.lieux().menu_demarrer.unwrap()).unwrap();
        for nom in COMPAGNONS {
            let contenu = fs::read(packaging.join(nom)).unwrap_or_else(|_| nom.into());
            banc.venu(nom, &contenu);
        }
        banc
    }

    /// Ce que cette version de Récif apporte.
    fn venu(&self, nom: &str, contenu: impl AsRef<[u8]>) {
        fs::write(self.lieux().compagnons.join(nom), contenu).unwrap();
    }

    fn lieux(&self) -> Lieux {
        let racine = self.racine.path();
        let local = racine.join("à moi [1]");
        Lieux {
            exe: racine.join(r"Récif\recif.exe"),
            compagnons: racine.join("compagnons"),
            porte: local.join("porte"),
            menu_demarrer: Some(racine.join("menu")),
            nuanceurs: local.join("nuanceurs"),
            maj: local.join("maj"),
            apercus: local.join("apercus"),
            copies: local.join("ailleurs"),
        }
    }

    fn avec<T>(&self, geste: impl FnOnce(&Installation) -> T) -> T {
        let raccourci = |lien: &Path, exe: &Path| {
            *self.raccourcis.borrow_mut() += 1;
            fs::write(lien, exe.to_str().unwrap())
        };
        geste(&Installation {
            classes: &*self.registre,
            reglages: &*self.registre,
            demarrage: &*self.registre,
            vue: &SansVue,
            paquets: &self.paquets,
            raccourci: &raccourci,
            ranger_les_copies: &|dossier| {
                let changees = self.changees.get();
                if changees == 0 {
                    fs::remove_dir_all(dossier).unwrap();
                }
                changees
            },
            lieux: self.lieux(),
            installes: self.installes.get(),
            naissance: Some(1),
            premier_niveau: self.premier_niveau.get(),
            allume: self.allume.get(),
        })
    }

    #[track_caller]
    fn installer(&self, attendues: Entrees) -> Compte {
        let compte = self.avec(|i| i.installer(true));
        assert!(compte.manques.is_empty(), "{compte:?}");
        assert_eq!(self.entrees(), attendues, "{compte:?}");
        compte
    }

    #[track_caller]
    fn mettre_a_jour(&self, attendues: Entrees) -> Compte {
        let compte = self.avec(|i| i.mettre_a_jour());
        assert!(compte.manques.is_empty(), "{compte:?}");
        assert_eq!(self.entrees(), attendues, "{compte:?}");
        compte
    }

    #[track_caller]
    fn desinstaller(&self) {
        let compte = self.avec(|i| i.desinstaller(|| Ok(())));
        assert!(compte.manques.is_empty(), "{compte:?}");
        assert!(compte.avis.is_empty(), "{compte:?}");
        assert_eq!(self.entrees(), RIEN);
        assert!(!self.lieux().porte.parent().unwrap().exists());
    }

    fn entrees(&self) -> Entrees {
        let simples = simples(&*self.registre);
        let inscrits = self.paquets.inscrits.borrow();
        [0, 1].map(|rang| {
            let (dossiers, disques) = simples[rang];
            (dossiers, disques, inscrits.contains_key(NOMS[rang]))
        })
    }

    /// Une inscription que Récif n'attendait plus finit.
    fn inscrits_trop_tard(&self) {
        for (place, nom) in [("paquet", NOMS[0]), ("paquet-codex", NOMS[1])] {
            let inscrit = crate::paquets::Inscrit {
                nom_entier: nom.into(),
                dossier: self.lieux().porte.with_file_name(place),
                entier: true,
            };
            let mut inscrits = self.paquets.inscrits.borrow_mut();
            inscrits.insert(nom.into(), inscrit);
        }
    }

    fn dlls(&self) -> Vec<String> {
        let mut noms = noms(&self.lieux().porte);
        noms.retain(|nom| nom.ends_with(".dll"));
        noms
    }

    fn manifeste(&self, place: &str) -> String {
        let dossier = self.lieux().porte.with_file_name(place);
        fs::read_to_string(dossier.join("AppxManifest.xml")).unwrap()
    }

    fn etat(&self) -> Etat {
        self.avec(|i| i.interrupteur().etat()).unwrap()
    }

    fn valeur(&self, cle: &str) -> Option<Brut> {
        self.registre.lire(&Valeur::nouvelle(cle, NOM)).unwrap()
    }

    /// Une clé de Windows vise la porte.
    fn vise(&self) -> bool {
        let image: Image = self.registre.image();
        let mut valeurs = image.values().flat_map(|cle| cle.valeurs.values());
        valeurs.any(|(_, brut)| brut.vise_la_porte())
    }
}

fn tenir(fichier: &Path, partage: u32) -> fs::File {
    let mut ouvrir = OpenOptions::new();
    ouvrir.read(true).share_mode(partage).open(fichier).unwrap()
}

#[test]
fn desinstaller_rend_le_registre_d_avant() {
    for sans_mode in [false, true] {
        let banc = Banc::nouveau();
        banc.paquets.sans_mode_developpeur.set(sans_mode);
        let avant = banc.registre.image();
        banc.installer(if sans_mode { SIMPLES } else { PAQUET });
        let exe = banc.lieux().exe;
        let commande = format!("\"{}\" --fond", exe.display());
        assert_eq!(banc.valeur(DEMARRAGE), Some(Brut::texte(commande)));
        let raccourci = banc.lieux().menu_demarrer.unwrap().join("Récif.lnk");
        assert!(raccourci.is_file());
        let porte = banc.lieux().porte;
        let chemin = fs::read_to_string(porte.join("chemin-recif.txt")).unwrap();
        assert_eq!(chemin, exe.to_str().unwrap());
        assert!(porte.with_file_name("rendre-windows.ps1").is_file());
        banc.avec(|i| i.interrupteur().allumer()).unwrap();
        // Ce que la porte et mpv ont laissé.
        fs::write(porte.join("rendu-1.txt"), "").unwrap();
        fs::write(porte.join("recif-porte.exe.neuf"), "cou").unwrap();
        fs::create_dir_all(banc.lieux().nuanceurs.join("a")).unwrap();
        fs::create_dir_all(banc.lieux().maj.join("0.2.0")).unwrap();
        fs::create_dir_all(banc.lieux().apercus.join("1")).unwrap();
        fs::create_dir_all(banc.lieux().copies.join("1")).unwrap();
        banc.desinstaller();
        assert_eq!(banc.registre.image(), avant);
        assert!(!raccourci.exists());
        assert!(!banc.lieux().nuanceurs.exists() && !banc.lieux().maj.exists());
        // Sans rien à retirer : sans effet.
        banc.desinstaller();
        assert_eq!(banc.registre.image(), avant);
    }
}

/// Le reste part ; elles restent, et cela se dit une seule fois. Une fois renvoyées, une nouvelle désinstallation finit.
#[test]
fn les_copies_changees_restent_et_se_disent() {
    let banc = Banc::nouveau();
    banc.installer(PAQUET);
    fs::create_dir_all(banc.lieux().copies.join("1")).unwrap();
    for (changees, dit) in [(1, "1 fichier ouvert"), (2, "2 fichiers ouverts")] {
        banc.changees.set(changees);
        let compte = banc.avec(|i| i.desinstaller(|| Ok(())));
        assert!(compte.manques.is_empty(), "{compte:?}");
        assert_eq!(compte.avis.len(), 1, "{compte:?}");
        assert!(compte.avis[0].starts_with(dit), "{compte:?}");
        assert!(compte.avis[0].contains(r"%LOCALAPPDATA%\Recif\ailleurs"));
        let restes = fs::read_dir(banc.lieux().porte.parent().unwrap()).unwrap();
        let restes: Vec<_> = restes.map(|reste| reste.unwrap().path()).collect();
        assert_eq!(restes, [banc.lieux().copies]);
    }
    banc.changees.set(0);
    banc.desinstaller();
}

/// Refusée au départ, elle n'a rien effacé.
#[test]
fn une_desinstallation_refusee_ne_touche_pas_aux_copies() {
    let banc = Banc::nouveau();
    banc.installer(PAQUET);
    fs::create_dir_all(banc.lieux().copies.join("1")).unwrap();
    let fige = || Err(io::Error::other("figé"));
    assert!(!banc.avec(|i| i.desinstaller(fige)).manques.is_empty());
    assert!(banc.lieux().copies.join("1").exists());
}

#[test]
fn un_choix_eteint_reste_eteint() {
    let banc = Banc::nouveau();
    banc.paquets.sans_mode_developpeur.set(true);
    banc.installer(SIMPLES);
    let codex_eteint = [SIMPLES[0], RIEN[1]];
    banc.avec(|i| i.clic_droit().choisir(Assistant::Codex, false))
        .unwrap();
    Reglages(&*banc.registre).regler_win_e(false).unwrap();
    for _ in 0..2 {
        banc.venu(PORTE, "une porte neuve");
        banc.mettre_a_jour(codex_eteint);
        banc.installer(codex_eteint);
    }
    assert!(!Reglages(&*banc.registre).lire().unwrap().win_e);
    let compte = banc.avec(|i| {
        i.clic_droit()
            .choisir(Assistant::ClaudeCode, false)
            .unwrap();
        i.installer(true)
    });
    assert!(
        compte
            .avis
            .iter()
            .any(|avis| avis.contains("Tout est éteint"))
    );
    assert_eq!(banc.entrees(), RIEN);
}

#[test]
fn sans_mode_developpeur_les_cles_simples() {
    let banc = Banc::nouveau();
    let couper = |coupe: bool| banc.paquets.sans_mode_developpeur.set(coupe);
    couper(true);
    let compte = banc.installer(SIMPLES);
    assert!(compte.dits[0].contains("plus d'options"), "{compte:?}");
    assert!(banc.paquets.gestes().is_empty() && banc.dlls().is_empty());
    // Rétabli, le menu court ; coupé, le paquet part et les clés étaient déjà revenues. De même s'il est écarté par choix.
    for choix in [false, true] {
        couper(false);
        banc.premier_niveau.set(true);
        banc.mettre_a_jour(PAQUET);
        banc.paquets.gestes();
        couper(!choix);
        banc.premier_niveau.set(!choix);
        banc.mettre_a_jour(SIMPLES);
        let retraits = banc.paquets.gestes();
        assert!(retraits.iter().all(|geste| geste.starts_with("retrait")));
        assert_eq!(retraits.len(), 2);
        assert!(banc.dlls().is_empty());
        assert!(!banc.lieux().porte.with_file_name("paquet").exists());
    }
}

#[test]
fn demarrage_coupe_reste_coupe() {
    let banc = Banc::nouveau();
    banc.installer(PAQUET);
    let coupe = Brut {
        genre: 3,
        octets: vec![3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8],
    };
    banc.registre.ailleurs(COUPURE, NOM, coupe.clone());
    banc.mettre_a_jour(PAQUET);
    assert_eq!(banc.valeur(COUPURE), Some(coupe));
    // Enlevé tout à fait par l'utilisateur : une mise à jour ne le remet pas non plus, ni le menu Démarrer.
    let raccourci = banc.lieux().menu_demarrer.unwrap().join(RACCOURCI);
    fs::remove_file(&raccourci).unwrap();
    banc.registre.enlever(DEMARRAGE, NOM);
    banc.mettre_a_jour(PAQUET);
    assert!(banc.valeur(DEMARRAGE).is_none() && !raccourci.exists());
    // Une installation voulue rallume.
    banc.installer(PAQUET);
    assert!(banc.valeur(COUPURE).is_none());
    assert!(banc.valeur(DEMARRAGE).is_some() && raccourci.exists());
}

#[test]
fn un_demarrage_d_avant_est_a_nous_celui_d_un_autre_non() {
    let banc = Banc::nouveau();
    let avant = banc.registre.image();
    // Posé par le script, ailleurs, sans sauvegarde.
    let ancien = Brut::texte(r#""D:\Ailleurs\Recif.exe" --fond"#);
    banc.registre.ailleurs(DEMARRAGE, NOM, ancien);
    banc.installer(PAQUET);
    banc.desinstaller();
    assert_eq!(banc.registre.image(), avant);

    let autre = Brut::texte(r"C:\autre.exe");
    banc.registre.ailleurs(DEMARRAGE, NOM, autre.clone());
    banc.installer(PAQUET);
    assert_ne!(banc.valeur(DEMARRAGE).as_ref(), Some(&autre));
    banc.desinstaller();
    assert_eq!(banc.valeur(DEMARRAGE), Some(autre));
}

#[test]
fn sans_le_lien_ni_porte_ni_clic_droit() {
    let banc = Banc::nouveau();
    let compte = banc.avec(|i| i.installer(false));
    assert!(compte.manques.is_empty() && banc.valeur(DEMARRAGE).is_some());
    let rien_de_lie = || {
        assert_eq!(banc.entrees(), RIEN);
        assert!(!banc.lieux().porte.exists());
    };
    rien_de_lie();
    // Une mise à jour garde ce choix.
    banc.mettre_a_jour(RIEN);
    rien_de_lie();
    // Installé avec, la porte perdue depuis revient.
    banc.installer(PAQUET);
    fs::remove_file(banc.lieux().porte.join(PORTE)).unwrap();
    banc.mettre_a_jour(PAQUET);
    assert!(banc.lieux().porte.join(PORTE).is_file());
    banc.desinstaller();
}

/// Les clés d'abord ; elles ne cèdent qu'à un paquet inscrit. Une DLL tenue par l'Explorateur vit à côté de la neuve.
#[test]
fn le_menu_court_attend_les_cles_et_se_renouvelle() {
    let banc = Banc::nouveau();
    banc.installer(PAQUET);
    let ajouts = banc.paquets.gestes();
    assert_eq!(ajouts, sur_les_deux(&["ajout"]));
    let premiere = banc.dlls();
    assert_eq!(premiere.len(), 1);
    for (place, nom) in [("paquet", NOMS[0]), ("paquet-codex", NOMS[1])] {
        let manifeste = banc.manifeste(place);
        assert!(manifeste.contains(&format!("Name=\"{nom}\"")));
        assert!(manifeste.contains(&format!("Path=\"{}\"", premiere[0])));
        let image = banc.lieux().porte.with_file_name(place).join("recif.png");
        assert!(image.is_file());
    }
    // Rien de neuf : rien ne bouge.
    let avant = banc.registre.image();
    banc.mettre_a_jour(PAQUET);
    assert!(banc.paquets.gestes().is_empty() && banc.registre.image() == avant);

    let tenue = tenir(&banc.lieux().porte.join(&premiere[0]), 1);
    banc.venu("recif_menu.dll", "seconde");
    banc.mettre_a_jour(PAQUET);
    assert_eq!(banc.paquets.gestes(), sur_les_deux(&["retrait", "ajout"]));
    assert_eq!(banc.dlls().len(), 2);
    drop(tenue);
    banc.mettre_a_jour(PAQUET);
    assert!(banc.dlls().len() == 1 && banc.dlls() != premiere);
}

#[test]
fn une_installation_d_avant_gagne_codex() {
    let banc = Banc::nouveau();
    banc.installer(PAQUET);
    banc.avec(|i| {
        i.clic_droit().retirer(Assistant::Codex).unwrap();
        i.menu().desinscrire(Assistant::Codex).unwrap();
        i.menu().oublier_le_dossier(Assistant::Codex).unwrap();
    });
    banc.paquets.gestes();
    banc.mettre_a_jour(PAQUET);
    assert_eq!(banc.paquets.gestes(), sur_les_deux(&["ajout"])[1..]);
}

#[test]
fn l_echec_de_l_un_ne_retient_pas_l_autre() {
    let banc = Banc::nouveau();
    banc.installer(PAQUET);
    banc.paquets.sans_mode_developpeur.set(true);
    // Une sauvegarde illisible : Claude Code ne peut pas poser ses clés, et garde son paquet.
    let sauvegarde = banc.lieux().porte.join("claude.json");
    fs::create_dir(&sauvegarde).unwrap();
    let compte = banc.avec(|i| i.mettre_a_jour());
    assert_eq!(compte.manques.len(), 1, "{compte:?}");
    assert!(compte.manques[0].contains("Claude Code"));
    let [claude, codex] = banc.entrees();
    assert!(claude.2);
    assert_eq!(codex, SIMPLES[1]);
    // Sa DLL reste : son paquet la nomme.
    assert_eq!(banc.dlls().len(), 1);
}

#[test]
fn une_inscription_refusee_laisse_les_cles_simples() {
    let banc = Banc::nouveau();
    for panne in [Panne::Ajout, Panne::AjoutMuet] {
        banc.paquets.panne.set(panne);
        let compte = banc.installer(SIMPLES);
        assert!(compte.dits.iter().all(|dit| dit.contains("plus d'options")));
        assert_eq!(banc.paquets.gestes(), sur_les_deux(&["ajout"]));
        assert!(banc.dlls().is_empty());
    }
    banc.paquets.panne.set(Panne::Aucune);
    fs::remove_file(banc.lieux().compagnons.join("recif_menu.dll")).unwrap();
    let compte = banc.installer(SIMPLES);
    assert!(compte.dits[0].contains("la DLL du menu manque"));
    assert!(banc.paquets.gestes().is_empty());
}

/// L'ancien paquet ne se retire pas, ou on ne sait plus : l'entrée simple ne part que s'il en montre vraiment une.
#[test]
fn un_retrait_en_panne_ne_perd_ni_ne_double_l_entree() {
    let banc = Banc::nouveau();
    let en_panne = |panne: Panne, attendues: Entrees| {
        banc.paquets.gestes();
        banc.paquets.panne.set(panne);
        // Voulue : un refus déjà noté ne la retient pas.
        let compte = banc.avec(|i| i.installer(true));
        assert_eq!(compte.manques.len(), 2, "{compte:?}");
        for manque in &compte.manques {
            assert!(manque.contains("en panne"), "{manque}");
            assert_eq!(manque.contains("deux fois"), attendues != PAQUET);
        }
        assert_eq!(banc.entrees(), attendues);
        banc.paquets.panne.set(Panne::Aucune);
    };
    banc.installer(PAQUET);
    let ancienne = banc.dlls();
    banc.venu("recif_menu.dll", "neuve");
    en_panne(Panne::Retrait, PAQUET);
    assert!(banc.dlls().contains(&ancienne[0]));
    // Sans le mode développeur, Windows peut ne plus la montrer.
    banc.paquets.sans_mode_developpeur.set(true);
    en_panne(Panne::Retrait, DOUBLE);
    banc.paquets.sans_mode_developpeur.set(false);
    en_panne(Panne::Retrait, PAQUET);
    // Abîmé : Windows le dit, ou sa DLL manque.
    let abimer = |entier: bool| {
        let mut inscrits = banc.paquets.inscrits.borrow_mut();
        inscrits.values_mut().for_each(|i| i.entier = entier);
    };
    abimer(false);
    en_panne(Panne::Retrait, DOUBLE);
    abimer(true);
    en_panne(Panne::Retrait, PAQUET);
    fs::remove_file(banc.lieux().porte.join(&ancienne[0])).unwrap();
    en_panne(Panne::Retrait, DOUBLE);
    // Parti, mais Windows ne le confirme pas.
    banc.installer(PAQUET);
    banc.venu("recif_menu.dll", "encore neuve");
    en_panne(Panne::LectureApresRetrait, SIMPLES);
}

/// Le secours, ou une désinstallation qu'un paquet arrête : les lancements suivants renouvellent la porte, et rien d'autre.
#[test]
fn ce_qui_est_retire_ne_revient_que_par_une_installation_voulue() {
    let secours = |banc: &Banc| {
        for nom in ["ClaudeCode", "Codex"] {
            banc.registre.ailleurs("Reglages", nom, Brut::nombre(0));
            let note = format!("{nom}.ClesSimples");
            banc.registre.enlever("Reglages", &note);
        }
        banc.paquets.inscrits.borrow_mut().clear();
    };
    let coupee = |banc: &Banc| {
        banc.paquets.panne.set(Panne::Retrait);
        let compte = banc.avec(|i| i.desinstaller(|| Ok(())));
        assert_eq!(compte.manques.len(), 1, "{compte:?}");
        banc.paquets.panne.set(Panne::Aucune);
    };
    for retirer in [&secours as &dyn Fn(&Banc), &coupee] {
        let banc = Banc::nouveau();
        banc.installer(PAQUET);
        retirer(&banc);
        banc.paquets.gestes();
        let (avant, entrees) = (banc.registre.image(), banc.entrees());
        banc.venu(PORTE, "neuve");
        banc.venu("recif_menu.dll", "neuve");
        for _ in 0..2 {
            banc.mettre_a_jour(entrees);
        }
        assert!(banc.paquets.gestes().is_empty());
        assert_eq!(banc.registre.image(), avant);
        let porte = fs::read(banc.lieux().porte.join(PORTE)).unwrap();
        assert_eq!(porte, b"neuve");
        // Voulue, elle remet tout, et les mises à jour reprennent.
        banc.installer(PAQUET);
        banc.paquets.gestes();
        banc.venu("recif_menu.dll", "encore neuve");
        banc.mettre_a_jour(PAQUET);
        assert_eq!(banc.paquets.gestes().len(), 4);
    }
}

#[test]
fn un_refus_de_windows_ne_se_rejoue_qu_au_changement() {
    let changements: [&dyn Fn(&Banc); 3] = [
        &|banc| *banc.paquets.version.borrow_mut() = "un Windows neuf".into(),
        &|banc| banc.venu("recif_menu.dll", "un Récif neuf"),
        // À la demande : l'installation voulue, plus bas.
        &|_| {},
    ];
    for (rang, changer) in changements.into_iter().enumerate() {
        for panne in [Panne::Ajout, Panne::AjoutMuet, Panne::Retrait] {
            let banc = Banc::nouveau();
            if panne == Panne::Retrait {
                banc.installer(PAQUET);
                banc.venu("recif_menu.dll", "neuve");
            }
            banc.paquets.panne.set(panne);
            banc.avec(|i| i.installer(true));
            banc.paquets.gestes();
            let (avant, entrees) = (banc.registre.image(), banc.entrees());
            let fichiers = banc.dlls();
            for encore in [panne, Panne::Aucune] {
                banc.paquets.panne.set(encore);
                banc.mettre_a_jour(entrees);
                assert!(banc.paquets.gestes().is_empty(), "{panne:?}");
                assert_eq!(banc.registre.image(), avant, "{panne:?}");
                assert_eq!(banc.dlls(), fichiers);
            }
            changer(&banc);
            if rang == 2 {
                banc.installer(PAQUET);
            } else {
                banc.mettre_a_jour(PAQUET);
            }
            assert!(!banc.paquets.gestes().is_empty());
        }
    }
}

/// Un fichier qui manque, ou que Windows ne sait pas dire, n'est pas un refus : le lancement suivant reprend.
#[test]
fn ce_qui_n_est_pas_un_refus_se_reprend() {
    let banc = Banc::nouveau();
    let image = banc.lieux().compagnons.join("recif.png");
    let gardee = fs::read(&image).unwrap();
    fs::remove_file(&image).unwrap();
    banc.installer(SIMPLES);
    fs::write(&image, gardee).unwrap();
    banc.mettre_a_jour(PAQUET);
    banc.venu("recif_menu.dll", "neuve");
    banc.paquets.gestes();
    banc.paquets.panne.set(Panne::LectureApresRetrait);
    banc.avec(|i| i.mettre_a_jour());
    assert_eq!(banc.entrees(), SIMPLES);
    banc.paquets.gestes();
    banc.paquets.panne.set(Panne::Aucune);
    banc.mettre_a_jour(PAQUET);
}

/// Trop longue, l'inscription peut finir plus tard : ses fichiers restent, l'entrée simple aussi, et cela se dit.
#[test]
fn windows_qui_ne_repond_pas_se_dit_et_garde_les_fichiers() {
    let banc = Banc::nouveau();
    banc.paquets.panne.set(Panne::Attente);
    let compte = banc.avec(|i| i.installer(true));
    assert!(compte.delai && compte.manques.len() == 2, "{compte:?}");
    assert_eq!(banc.entrees(), SIMPLES);
    assert_eq!(banc.dlls().len(), 1);
    for (place, nom) in [("paquet", NOMS[0]), ("paquet-codex", NOMS[1])] {
        assert!(banc.manifeste(place).contains(nom));
    }
    banc.inscrits_trop_tard();
    banc.paquets.gestes();
    banc.mettre_a_jour(PAQUET);
    assert!(banc.paquets.gestes().is_empty());
    let compte = banc.avec(|i| i.desinstaller(|| Ok(())));
    assert!(compte.delai && banc.lieux().porte.join(PORTE).is_file());
    // Récif qui finit une copie, de même.
    let trop_long = || Err(io::Error::new(io::ErrorKind::TimedOut, "occupé"));
    assert!(banc.avec(|i| i.desinstaller(trop_long)).delai);
}

#[test]
fn un_delai_passe_n_est_pas_un_refus() {
    let banc = Banc::nouveau();
    banc.paquets.panne.set(Panne::Attente);
    for geste in [
        &|i: &Installation| i.installer(true) as Compte,
        &|i: &Installation| i.mettre_a_jour(),
    ] as [&dyn Fn(&Installation) -> Compte; 2]
    {
        banc.paquets.gestes();
        assert!(banc.avec(geste).delai);
        assert_eq!(banc.paquets.gestes().len(), 2);
    }
    banc.paquets.panne.set(Panne::Aucune);
    banc.mettre_a_jour(PAQUET);
    // Le retrait de même : il peut finir plus tard, l'entrée simple attend donc à côté.
    banc.venu("recif_menu.dll", "neuve");
    banc.paquets.panne.set(Panne::Attente);
    assert!(banc.avec(|i| i.mettre_a_jour()).delai);
    assert_eq!(banc.entrees(), DOUBLE);
    banc.paquets.inscrits.borrow_mut().clear();
    banc.paquets.panne.set(Panne::Aucune);
    banc.mettre_a_jour(PAQUET);
}

/// Inscrit après que ses fichiers sont partis : le lancement suivant le refait, ou au moins le retire.
#[test]
fn un_paquet_inscrit_trop_tard_ne_reste_pas_casse() {
    for (panne, attendues) in [(Panne::Aucune, PAQUET), (Panne::Ajout, SIMPLES)] {
        let banc = Banc::nouveau();
        banc.paquets.panne.set(Panne::Attente);
        banc.avec(|i| i.installer(true));
        // Elle court encore : Windows refuse la suivante.
        banc.paquets.panne.set(Panne::Ajout);
        banc.mettre_a_jour(SIMPLES);
        assert!(banc.dlls().is_empty());
        banc.inscrits_trop_tard();
        banc.paquets.panne.set(panne);
        banc.mettre_a_jour(attendues);
        assert_eq!(banc.dlls().len(), usize::from(attendues == PAQUET));
        // Et cela s'arrête là.
        banc.paquets.gestes();
        banc.mettre_a_jour(attendues);
        assert!(banc.paquets.gestes().is_empty());
    }
}

#[test]
fn un_retrait_refuse_qui_finit_laisse_la_place_au_neuf() {
    let banc = Banc::nouveau();
    banc.installer(PAQUET);
    banc.venu("recif_menu.dll", "neuve");
    banc.paquets.panne.set(Panne::Retrait);
    banc.avec(|i| i.mettre_a_jour());
    banc.paquets.inscrits.borrow_mut().clear();
    banc.paquets.panne.set(Panne::Aucune);
    banc.mettre_a_jour(PAQUET);
}

#[test]
fn un_lancement_sans_rien_de_neuf_ne_dit_rien() {
    for (sans_mode, attendues) in [(false, PAQUET), (true, SIMPLES)] {
        let banc = Banc::nouveau();
        banc.paquets.sans_mode_developpeur.set(sans_mode);
        assert_eq!(banc.installer(attendues).dits.len(), 2);
        banc.paquets.lectures.set(0);
        let compte = banc.mettre_a_jour(attendues);
        assert!(
            compte.dits.is_empty() && compte.avis.is_empty(),
            "{compte:?}"
        );
        assert!(banc.paquets.lectures.get() <= 4);
        // Ce qui change se dit.
        banc.paquets.sans_mode_developpeur.set(!sans_mode);
        let autres = if sans_mode { PAQUET } else { SIMPLES };
        assert_eq!(banc.mettre_a_jour(autres).dits.len(), 2);
    }
}

#[test]
fn ce_qui_reste_apres_la_desinstallation_se_dit() {
    let banc = Banc::nouveau();
    banc.installer(PAQUET);
    let a_nous = banc.lieux().porte.parent().unwrap().to_owned();
    fs::write(a_nous.join("demarrage.json.abime"), "").unwrap();
    let compte = banc.avec(|i| i.desinstaller(|| Ok(())));
    assert!(compte.manques.is_empty(), "{compte:?}");
    assert!(
        compte
            .avis
            .iter()
            .any(|a| a.contains("demarrage.json.abime")),
        "{compte:?}"
    );
}

/// Windows ne dit plus ses paquets : l'entrée simple revient, et rien de celui qui est peut-être inscrit ne part.
#[test]
fn des_paquets_illisibles_gardent_leurs_fichiers() {
    let banc = Banc::nouveau();
    banc.installer(PAQUET);
    let avant = (banc.dlls(), banc.manifeste("paquet"));
    banc.paquets.panne.set(Panne::Lecture);
    let compte = banc.mettre_a_jour(DOUBLE);
    assert!(compte.dits[0].contains("lecture en panne"), "{compte:?}");
    assert!(compte.avis.iter().any(|avis| avis.contains("deux fois")));
    assert_eq!((banc.dlls(), banc.manifeste("paquet")), avant);
}

#[test]
fn un_paquet_sans_les_disques_laisse_leur_cle() {
    let banc = Banc::nouveau();
    for nom in ["AppxManifest.xml", "AppxManifest-Codex.xml"] {
        let modele = fs::read_to_string(banc.lieux().compagnons.join(nom)).unwrap();
        banc.venu(nom, modele.replace("Type=\"Drive\"", "Type=\"Rien\""));
    }
    banc.installer([(false, true, true); 2]);
    banc.mettre_a_jour([(false, true, true); 2]);
    banc.desinstaller();
}

#[test]
fn un_assistant_absent_le_dit_et_n_a_pas_d_entree() {
    let banc = Banc::nouveau();
    banc.paquets.sans_mode_developpeur.set(true);
    banc.installes
        .set(Assistants::TOUS.avec(Assistant::Codex, false));
    let compte = banc.installer([SIMPLES[0], RIEN[1]]);
    assert!(compte.dits[1].contains("seulement par npm"), "{compte:?}");
    banc.installes.set(Assistants::TOUS);
    banc.paquets.sans_mode_developpeur.set(false);
    banc.avec(|i| i.clic_droit().choisir(Assistant::Codex, false))
        .unwrap();
    let compte = banc.installer(PAQUET);
    assert!(compte.dits[0].contains("rouvrir la session"), "{compte:?}");
    let codex = &compte.dits[1];
    assert!(codex.contains("éteint") && codex.contains("premier niveau"));
    assert!(!codex.contains("rouvrir la session"));
}

#[test]
fn seule_une_premiere_installation_allume_l_ouverture_des_dossiers() {
    let banc = Banc::nouveau();
    banc.installer(PAQUET);
    assert_eq!(banc.etat(), Etat::Eteint);
    // Déjà posée, le choix changé n'y fait rien ; ni une mise à jour, à un interrupteur allumé.
    banc.allume.set(true);
    banc.installer(PAQUET);
    banc.mettre_a_jour(PAQUET);
    assert_eq!(banc.etat(), Etat::Eteint);
    banc.avec(|i| i.interrupteur().allumer()).unwrap();
    banc.mettre_a_jour(PAQUET);
    banc.installer(PAQUET);
    assert_eq!(banc.etat(), Etat::Allume);
    banc.desinstaller();
    banc.installer(PAQUET);
    assert_eq!(banc.etat(), Etat::Allume);
    // La porte perdue, une mise à jour la remet sans rien allumer.
    banc.avec(|i| i.interrupteur().eteindre()).unwrap();
    fs::remove_file(banc.lieux().porte.join(PORTE)).unwrap();
    banc.mettre_a_jour(PAQUET);
    assert_eq!(banc.etat(), Etat::Eteint);
}

/// Refusée à partir de chaque geste : une clé ne vise jamais une porte partie, et relancée, la désinstallation finit.
#[test]
fn une_desinstallation_coupee_laisse_les_dossiers_s_ouvrir() {
    let prepare = || {
        let banc = Banc::nouveau();
        let avant = banc.registre.image();
        banc.paquets.sans_mode_developpeur.set(true);
        banc.installer(SIMPLES);
        banc.avec(|i| i.interrupteur().allumer()).unwrap();
        banc.registre.gestes();
        (banc, avant)
    };
    let (banc, _) = prepare();
    banc.desinstaller();
    let combien = banc.registre.gestes().len();
    assert!(combien > 10, "{combien}");
    for rang in 0..combien {
        for refus in [Refus::Le(rang), Refus::DepuisLe(rang)] {
            let (banc, avant) = prepare();
            banc.registre.refus.set(refus);
            let compte = banc.avec(|i| i.desinstaller(|| Ok(())));
            assert!(!compte.manques.is_empty(), "{refus:?}");
            let porte = banc.lieux().porte.join(PORTE);
            assert!(!banc.vise() || porte.is_file(), "{refus:?} {compte:?}");
            // L'ouverture des dossiers refusée : rien d'autre n'a changé.
            if banc.etat() != Etat::Eteint {
                assert!(banc.valeur(DEMARRAGE).is_some(), "{refus:?}");
                assert_eq!(banc.entrees(), SIMPLES);
            }
            banc.registre.refus.set(Refus::Aucun);
            banc.desinstaller();
            assert_eq!(banc.registre.image(), avant, "{refus:?}");
        }
    }
}

#[test]
fn un_paquet_qui_reste_retient_la_porte() {
    let banc = Banc::nouveau();
    banc.installer(PAQUET);
    for panne in [Panne::Retrait, Panne::Lecture] {
        banc.paquets.panne.set(panne);
        let compte = banc.avec(|i| i.desinstaller(|| Ok(())));
        assert_eq!(compte.manques.len(), 1, "{compte:?}");
        assert_eq!(banc.entrees(), PAQUET);
        assert!(banc.lieux().porte.join(PORTE).is_file());
        assert!(!banc.dlls().is_empty());
    }
    // La porte tourne et l'Explorateur tient la DLL : tout part quand même.
    banc.paquets.panne.set(Panne::Aucune);
    let porte = banc.lieux().porte;
    let tourne = QuiTourne::a(&porte.join(PORTE));
    let dll = QuiTourne::a(&porte.join(&banc.dlls()[0]));
    banc.desinstaller();
    drop((tourne, dll));
    // Jamais posé : une panne de Windows n'est qu'un avis.
    banc.paquets.panne.set(Panne::Lecture);
    let compte = banc.avec(|i| i.desinstaller(|| Ok(())));
    assert!(compte.manques.is_empty() && !compte.avis.is_empty());
}

#[test]
fn une_sauvegarde_illisible_garde_la_porte_et_ses_cles() {
    let banc = Banc::nouveau();
    banc.paquets.sans_mode_developpeur.set(true);
    let avant = banc.registre.image();
    banc.installer(SIMPLES);
    let sauvegarde = banc.lieux().porte.join("claude.json");
    let gardee = fs::read(&sauvegarde).unwrap();
    fs::remove_file(&sauvegarde).unwrap();
    fs::create_dir(&sauvegarde).unwrap();
    let compte = banc.avec(|i| i.desinstaller(|| Ok(())));
    assert_eq!(compte.manques.len(), 1, "{compte:?}");
    assert!(banc.vise() && banc.lieux().porte.join(PORTE).is_file());
    fs::remove_dir(&sauvegarde).unwrap();
    fs::write(&sauvegarde, gardee).unwrap();
    // Et sans la porte, partie d'ailleurs : ses clés se rendent quand même.
    fs::remove_file(banc.lieux().porte.join(PORTE)).unwrap();
    banc.desinstaller();
    assert_eq!(banc.registre.image(), avant);
}

/// La porte neuve ne se pose pas : l'ancienne et ses clés restent, et rien d'autre ne manque.
#[test]
fn une_porte_refusee_laisse_l_ancienne() {
    let banc = Banc::nouveau();
    banc.installer(PAQUET);
    let porte = banc.lieux().porte.join(PORTE);
    let ancienne = fs::read(&porte).unwrap();
    banc.venu(PORTE, "neuve");
    let tenue = tenir(&porte, 1);
    let compte = banc.avec(|i| i.installer(true));
    assert_eq!(compte.manques.len(), 1, "{compte:?}");
    assert!(compte.manques[0].starts_with("la porte"));
    assert_eq!(fs::read(&porte).unwrap(), ancienne);
    assert_eq!(banc.entrees(), PAQUET);
    drop(tenue);
    // Le lancement suivant la reprend.
    banc.mettre_a_jour(PAQUET);
    assert_eq!(fs::read(&porte).unwrap(), b"neuve");
    // Version incomplète : de même.
    fs::remove_file(banc.lieux().compagnons.join(PORTE)).unwrap();
    assert!(!banc.avec(|i| i.mettre_a_jour()).manques.is_empty());
    assert_eq!(banc.entrees(), PAQUET);
}

#[test]
fn la_marque_ne_vit_que_le_temps_du_retrait() {
    let racine = tempfile::tempdir().unwrap();
    assert!(Marque::poser(&racine.path().join("absente"), Some(1)).is_none());
    let marque = Marque::poser(racine.path(), Some(7)).unwrap();
    let ecrite = fs::read_to_string(racine.path().join("installation.txt")).unwrap();
    assert_eq!(ecrite, format!("{} 7", process::id()));
    drop(marque);
    assert!(noms(racine.path()).is_empty());
}

/// Récif figé : rien n'a changé. La porte, elle, sait déjà ne pas le relancer.
#[test]
fn sans_l_arret_de_recif_rien_ne_change() {
    let banc = Banc::nouveau();
    banc.installer(PAQUET);
    banc.avec(|i| i.interrupteur().allumer()).unwrap();
    let marque = banc.lieux().porte.join(MARQUE);
    let avant = banc.registre.image();
    let fige = || {
        assert!(marque.is_file());
        Err(io::Error::other("figé"))
    };
    let compte = banc.avec(|i| i.desinstaller(fige));
    assert_eq!(compte.manques, ["l'arrêt de Récif : figé"]);
    assert_eq!(banc.registre.image(), avant);
    assert!(banc.lieux().porte.join(PORTE).is_file() && !marque.exists());
}

/// Sans installeur, rien ne s'invente ; avec lui, Windows ne montre pas une vieille version.
#[test]
fn la_liste_des_applications_suit_la_mise_a_jour() {
    let banc = Banc::nouveau();
    let ligne = Valeur::nouvelle(APPLICATION, "DisplayVersion");
    banc.installer(PAQUET);
    banc.mettre_a_jour(PAQUET);
    assert_eq!(banc.registre.lire(&ligne).unwrap(), None);
    let vieille = Brut::texte("0.0.1");
    banc.registre
        .ailleurs(APPLICATION, "DisplayVersion", vieille);
    banc.mettre_a_jour(PAQUET);
    let actuelle = Brut::texte(env!("CARGO_PKG_VERSION"));
    assert_eq!(banc.registre.lire(&ligne).unwrap(), Some(actuelle));
}

#[test]
#[ignore = "écrit au registre, sous Software\\Recif-Essais"]
fn essai_au_vrai_registre() {
    let essai = RacineDEssai::nouvelle();
    let banc = Banc::nouveau();
    let autre = Valeur::nouvelle(AUTRE, "");
    essai.0.ecrire(&autre, &Brut::texte("autre.exe")).unwrap();
    let reglages = Reglages(&essai.0);
    let demarre = Valeur::nouvelle(DEMARRAGE, NOM);
    let geste = |quoi: fn(&Installation) -> Compte| {
        banc.avec(|modele| {
            let compte = quoi(&Installation {
                classes: &essai.0,
                reglages: &essai.0,
                demarrage: &essai.0,
                lieux: banc.lieux(),
                ..*modele
            });
            assert!(compte.manques.is_empty(), "{compte:?}");
        });
    };
    for sans_mode in [true, false] {
        banc.paquets.sans_mode_developpeur.set(sans_mode);
        geste(|i| i.installer(true));
        geste(|i| {
            i.interrupteur().allumer().unwrap();
            i.mettre_a_jour()
        });
        assert_eq!(simples(&essai.0), [(sans_mode, sans_mode); 2]);
        assert!(essai.0.lire(&demarre).unwrap().is_some());
        reglages.regler_win_e(false).unwrap();
        essai.0.ecrire(&coupure(), &Brut::nombre(3)).unwrap();
        geste(|i| i.desinstaller(|| Ok(())));
        assert_eq!(simples(&essai.0), [(false, false); 2]);
        assert_eq!(essai.0.lire(&coupure()).unwrap(), None);
        for cle in ["Directory", "Drive", "Reglages", "Run"] {
            assert_eq!(essai.0.sous_cles(cle).unwrap(), None, "{cle}");
        }
        assert_eq!(
            essai.0.sous_cles(r"Folder\shell").unwrap().unwrap(),
            ["autre"]
        );
    }
}
