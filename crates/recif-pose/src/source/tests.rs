use std::cell::{Cell, RefCell};

use super::*;
use crate::coupure::{Accident, Fin, essayer, poser_la_place};
use crate::essais::*;

/// Ce que servirait GitHub, et ce qui lui arrive.
struct SourceFictive {
    etiquette: Version,
    manifeste: Vec<u8>,
    signature: String,
    /// Change les octets d'un fichier en route.
    abimer: Option<fn(&str, &mut Vec<u8>)>,
    /// Le réseau se coupe après tant d'octets.
    coupe_apres: Cell<Option<usize>>,
    pris: RefCell<Vec<String>>,
}

impl SourceFictive {
    fn neuve() -> Self {
        Self {
            etiquette: version("0.2.0"),
            manifeste: crate::essais::MANIFESTE.to_vec(),
            signature: USUELLE.into(),
            abimer: None,
            coupe_apres: Cell::new(None),
            pris: RefCell::default(),
        }
    }
}

fn contenu(nom: &str) -> Vec<u8> {
    fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/donnees/neuve")
            .join(nom),
    )
    .unwrap()
}

impl Source for SourceFictive {
    fn derniere(&self, _: Version) -> Result<Option<Offre>, Panne> {
        Ok(Some(Offre {
            etiquette: self.etiquette,
            manifeste: self.manifeste.clone(),
            signature: self.signature.clone(),
        }))
    }

    fn prendre(&self, _: Version, quoi: &Fichier, vers: &mut dyn Write) -> Result<(), Panne> {
        self.pris.borrow_mut().push(quoi.nom.clone());
        let mut octets = contenu(&quoi.envoye());
        if let Some(abimer) = self.abimer {
            abimer(&quoi.nom, &mut octets);
        }
        for octet in octets {
            if let Some(reste) = self.coupe_apres.get() {
                if reste == 0 {
                    return Err(Panne::Reseau("coupé".into()));
                }
                self.coupe_apres.set(Some(reste - 1));
            }
            vers.write_all(&[octet])
                .map_err(|e| Panne::Reseau(e.to_string()))?;
        }
        Ok(())
    }
}

/// Rien n'est prêt, rien ne traîne, et le Récif installé n'a pas bougé.
fn rien_n_a_bouge(poste: &Poste) {
    assert_eq!(Prete::retrouver(&poste.lieux), None);
    assert_eq!(disque::noms(&poste.lieux.maj), [""; 0]);
    assert_eq!(poste.exe(), ANCIEN);
    assert_eq!(disque::noms(&poste.lieux.programme).len(), 2);
}

#[test]
fn une_version_se_prepare_sans_toucher_a_l_installee() {
    let poste = Poste::installe();
    let source = SourceFictive::neuve();
    let prete = preparer(&source, &poste.lieux).unwrap();
    assert_eq!((prete.version, prete.fichiers.len()), (version("0.2.0"), 3));
    for fichier in &prete.fichiers {
        assert_eq!(fs::read(&fichier.source).unwrap(), contenu(&fichier.nom));
    }
    assert_eq!(poste.exe(), ANCIEN);
    // Retrouvée au lancement suivant, et pas reprise.
    assert_eq!(Prete::retrouver(&poste.lieux), Some(prete.clone()));
    assert_eq!(preparer(&source, &poste.lieux), Ok(prete));
    assert_eq!(source.pris.borrow().len(), 3);
    // Installée, elle n'est plus à poser.
    let apres = Lieux {
        actuelle: version("0.2.0"),
        ..poste.lieux.clone()
    };
    assert_eq!(Prete::retrouver(&apres), None);
}

#[test]
fn signature_fausse_ou_absente_rien_ne_bouge() {
    for fausse in ["", ETRANGERE, VIEUX_SIGNE] {
        let poste = Poste::installe();
        let source = SourceFictive {
            signature: fausse.into(),
            ..SourceFictive::neuve()
        };
        assert_eq!(
            preparer(&source, &poste.lieux),
            Err(Panne::Refusee(Refus::Signature))
        );
        assert!(
            source.pris.borrow().is_empty(),
            "rien ne se télécharge avant la signature"
        );
        rien_n_a_bouge(&poste);
    }
    let poste = Poste::installe();
    let source = SourceFictive {
        signature: SECOURS.into(),
        ..SourceFictive::neuve()
    };
    assert!(
        preparer(&source, &poste.lieux).is_ok(),
        "la clé de secours vaut l'usuelle"
    );
}

/// Signée par une clé inconnue, puis par une des nôtres : elle se prépare, et se retrouve au départ suivant.
#[test]
fn une_version_a_deux_signatures_se_prepare_et_se_retrouve() {
    let poste = Poste::installe();
    let source = SourceFictive {
        signature: [ETRANGERE, SECOURS].concat(),
        ..SourceFictive::neuve()
    };
    let prete = preparer(&source, &poste.lieux).unwrap();
    assert_eq!(Prete::retrouver(&poste.lieux), Some(prete));
}

#[test]
fn une_version_plus_ancienne_ou_mal_rangee_ne_se_prepare_pas() {
    let poste = Poste::installe();
    let vieille = SourceFictive {
        etiquette: version("0.3.0"),
        manifeste: VIEUX.to_vec(),
        signature: VIEUX_SIGNE.into(),
        ..SourceFictive::neuve()
    };
    let refus = Refus::PasPlusRecente(version("0.0.9"));
    assert_eq!(preparer(&vieille, &poste.lieux), Err(refus.into()));
    let mal_rangee = SourceFictive {
        etiquette: version("0.3.0"),
        ..SourceFictive::neuve()
    };
    let refus = Refus::Etiquette(version("0.2.0"));
    assert_eq!(preparer(&mal_rangee, &poste.lieux), Err(refus.into()));
    rien_n_a_bouge(&poste);
}

#[test]
fn un_octet_change_est_refuse() {
    let changer: fn(&str, &mut Vec<u8>) = |nom, octets| {
        if nom == "recif.exe" {
            octets[0] ^= 1;
        }
    };
    let couper: fn(&str, &mut Vec<u8>) = |nom, octets| {
        if nom == "recif.exe" {
            octets.pop();
        }
    };
    for abimer in [changer, couper] {
        let poste = Poste::installe();
        let source = SourceFictive {
            abimer: Some(abimer),
            ..SourceFictive::neuve()
        };
        let refus = Refus::Fichier("recif.exe".into());
        assert_eq!(preparer(&source, &poste.lieux), Err(refus.into()));
        rien_n_a_bouge(&poste);
    }
    // Un fichier sans fin s'arrête à la taille promise.
    let poste = Poste::installe();
    let grossir: fn(&str, &mut Vec<u8>) = |_, octets| octets.extend([0; 5000]);
    let source = SourceFictive {
        abimer: Some(grossir),
        ..SourceFictive::neuve()
    };
    let refus = Refus::Illisible("un fichier plus long que promis");
    assert_eq!(preparer(&source, &poste.lieux), Err(refus.into()));
    rien_n_a_bouge(&poste);
}

/// Ce qui est signé se décompresse quand même sous surveillance : ni plus long que promis, ni un autre contenu, ni une
/// mémoire sans fin.
#[test]
fn la_decompression_est_bornee() {
    struct Un(Vec<u8>);
    impl Source for Un {
        fn derniere(&self, _: Version) -> Result<Option<Offre>, Panne> {
            unreachable!()
        }
        fn prendre(&self, _: Version, _: &Fichier, vers: &mut dyn Write) -> Result<(), Panne> {
            Ok(vers.write_all(&self.0)?)
        }
    }
    let poste = Poste::installe();
    let essai = |octets: Vec<u8>, taille: u64, contenu: &[u8]| {
        let empreinte = |octets: &[u8]| {
            let fichier = poste.racine.path().join("somme");
            fs::write(&fichier, octets).unwrap();
            disque::empreinte(&fichier).unwrap()
        };
        let fichier = Fichier {
            nom: "recif.exe".into(),
            taille,
            sha256: empreinte(contenu),
            comprime: crate::manifeste::Comprime {
                taille: octets.len() as u64,
                sha256: empreinte(&octets),
            },
        };
        let cible = poste.racine.path().join("sorti.exe");
        prendre(&Un(octets), version("0.2.0"), &fichier, &cible)
    };
    let (exe, envoye) = (contenu("recif.exe"), contenu("recif.exe.xz"));
    let taille = exe.len() as u64;
    assert_eq!(essai(envoye.clone(), taille, &exe), Ok(()));
    let long = Refus::Illisible("un fichier plus long que promis");
    assert_eq!(essai(envoye.clone(), taille - 1, &exe), Err(long.into()));
    let autre = || Err(Refus::Fichier("recif.exe".into()).into());
    assert_eq!(essai(envoye.clone(), taille + 1, &exe), autre());
    assert_eq!(essai(envoye, taille, b"autre chose"), autre());
    assert_eq!(essai(exe.clone(), taille, &exe), autre(), "pas du xz");
    let gourmand = include_bytes!("../../tests/donnees/dictionnaire-de-64-mio.xz");
    assert_eq!(essai(gourmand.to_vec(), taille, &exe), autre());
}

#[test]
fn reseau_coupe_au_milieu() {
    let poste = Poste::installe();
    let source = SourceFictive::neuve();
    let tout: usize = ["recif.exe", "recif-porte.exe", "libmpv-0123456789ab.dll"]
        .iter()
        .map(|nom| contenu(&format!("{nom}.xz")).len())
        .sum();
    for apres in 0..tout {
        source.coupe_apres.set(Some(apres));
        assert_eq!(
            preparer(&source, &poste.lieux),
            Err(Panne::Reseau("coupé".into())),
            "{apres}"
        );
        rien_n_a_bouge(&poste);
    }
    // Il revient : tout repart de zéro.
    source.coupe_apres.set(None);
    assert!(preparer(&source, &poste.lieux).is_ok());
}

#[test]
fn disque_plein() {
    let poste = Poste::installe();
    let source = SourceFictive::neuve();
    let envoyes = [
        "recif.exe.xz",
        "recif-porte.exe.xz",
        "libmpv-0123456789ab.dll.xz",
    ];
    let envoye = envoyes
        .map(|nom| contenu(nom).len() as u64)
        .into_iter()
        .max();
    let voulus = (11 + 11 + 12) * 2 + envoye.unwrap() + ANCIEN.len() as u64 + MARGE;
    poser_la_place(Some(voulus - 1));
    assert_eq!(preparer(&source, &poste.lieux), Err(Panne::DisquePlein(1)));
    assert!(
        source.pris.borrow().is_empty(),
        "la place se regarde avant de télécharger"
    );
    rien_n_a_bouge(&poste);
    poser_la_place(Some(voulus));
    // Il se remplit pendant le téléchargement, à n'importe quelle écriture.
    let mut pannes = 0;
    for quand in 0.. {
        let plein = Accident::Erreur(112);
        let fin = essayer(quand, plein, || preparer(&source, &poste.lieux));
        match fin {
            Fin::Entiere(Ok(_), appels) if appels <= quand => break,
            // Un fichier comprimé qui ne s'efface pas n'empêche rien.
            Fin::Entiere(Ok(_), _) => {
                fs::remove_dir_all(poste.lieux.telechargee(version("0.2.0"))).unwrap();
            }
            Fin::Entiere(Err(panne), _) => assert_eq!(panne, Panne::DisquePlein(0), "{quand}"),
            Fin::Coupee => unreachable!(),
        }
        pannes += 1;
        rien_n_a_bouge(&poste);
    }
    poser_la_place(None);
    assert!(pannes > 30, "{pannes}");
}

/// Récif tué pendant le téléchargement : une version à moitié prise n'est jamais prête.
#[test]
fn coupe_pendant_la_preparation_rien_n_est_pret() {
    let poste = Poste::installe();
    let source = SourceFictive::neuve();
    let mut coupes = 0;
    for quand in 0.. {
        match essayer(quand, Accident::Arret, || preparer(&source, &poste.lieux)) {
            Fin::Coupee => assert_eq!(Prete::retrouver(&poste.lieux), None, "{quand}"),
            Fin::Entiere(prete, _) => {
                assert!(prete.is_ok(), "{prete:?}");
                break;
            }
        }
        coupes += 1;
    }
    assert!(coupes > 30, "{coupes}");
    assert!(Prete::retrouver(&poste.lieux).is_some());
}

#[test]
fn le_lecteur_deja_la_ne_se_retelecharge_pas() {
    let poste = Poste::installe();
    fs::write(
        poste.lieux.programme.join("libmpv-0123456789ab.dll"),
        "le sien",
    )
    .unwrap();
    let source = SourceFictive::neuve();
    let prete = preparer(&source, &poste.lieux).unwrap();
    assert_eq!(*source.pris.borrow(), ["recif-porte.exe", "recif.exe"]);
    assert_eq!(Prete::retrouver(&poste.lieux), Some(prete));
}

#[test]
fn une_version_refusee_ne_se_reprend_jamais() {
    let poste = Poste::installe();
    let source = SourceFictive::neuve();
    preparer(&source, &poste.lieux).unwrap();
    crate::veilleur::noter_le_refus(&poste.lieux, version("0.2.0")).unwrap();
    assert_eq!(Prete::retrouver(&poste.lieux), None);
    assert!(!poste.lieux.telechargee(version("0.2.0")).exists());
    let panne = Panne::DejaRefusee(version("0.2.0"));
    assert_eq!(preparer(&source, &poste.lieux), Err(panne));
    assert_eq!(
        source.pris.borrow().len(),
        3,
        "aucun nouveau téléchargement"
    );
}

/// Publiée, préparée ici, puis retirée : elle ne se pose plus.
#[test]
fn une_version_retiree_s_efface() {
    struct Dit(Result<Option<&'static str>, Panne>);
    impl Source for Dit {
        fn derniere(&self, _: Version) -> Result<Option<Offre>, Panne> {
            let offre = |etiquette| Offre {
                etiquette: version(etiquette),
                manifeste: Vec::new(),
                signature: String::new(),
            };
            self.0.clone().map(|dite| dite.map(offre))
        }
        fn prendre(&self, _: Version, _: &Fichier, _: &mut dyn Write) -> Result<(), Panne> {
            unreachable!()
        }
    }
    let poste = Poste::installe();
    let la = || Prete::retrouver(&poste.lieux).is_some();
    let demander = |dit| encore_proposee(&Dit(dit), &poste.lieux, version("0.2.0"));
    preparer(&SourceFictive::neuve(), &poste.lieux).unwrap();
    assert!(demander(Ok(Some("0.2.0"))) && la());
    // Sans réseau, rien ne dit qu'elle est retirée, et elle est signée.
    assert!(demander(Err(Panne::Reseau("coupé".into()))) && la());
    // Absent : la Release est là, son manifeste n'y est plus.
    for retiree in [Ok(None), Ok(Some("0.3.0")), Err(Panne::Absent)] {
        preparer(&SourceFictive::neuve(), &poste.lieux).unwrap();
        assert!(!demander(retiree.clone()) && !la(), "{retiree:?}");
    }
    // La recherche ordinaire l'apprend aussi.
    for (dit, panne) in [
        (Ok(None), Panne::RienDeNeuf),
        (Err(Panne::Absent), Panne::Absent),
    ] {
        preparer(&SourceFictive::neuve(), &poste.lieux).unwrap();
        let rendu = preparer(&Dit(dit), &poste.lieux);
        assert_eq!((rendu, la()), (Err(panne), false));
    }
    // Une panne, elle, n'efface rien.
    preparer(&SourceFictive::neuve(), &poste.lieux).unwrap();
    let coupe = Panne::Reseau("coupé".into());
    assert_eq!(preparer(&Dit(Err(coupe.clone())), &poste.lieux), Err(coupe));
    assert!(la());
}

/// La fausse Release d'un dossier, par le même chemin que la vraie.
#[test]
fn une_release_dans_un_dossier_se_prepare() {
    let poste = Poste::installe();
    let dossier = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/donnees");
    let neuve = Dossier::nouveau(dossier.join("neuve")).unwrap();
    assert_eq!(
        preparer(&neuve, &poste.lieux).unwrap().version,
        version("0.2.0")
    );
    let vieille = Dossier::nouveau(dossier.join("vieille")).unwrap();
    assert_eq!(preparer(&vieille, &poste.lieux), Err(Panne::RienDeNeuf));
}

/// Windows compte par tranches d'environ 16 ms. Répéter la lecture pour en connaître le coût moyen.
#[test]
#[ignore = "mesure du processeur hors réseau, à lancer seule avec --nocapture"]
fn cout_d_une_recherche_sans_nouveaute() {
    use recif_sys::systeme::temps_du_fil;

    const FOIS: u32 = 10_000;
    let poste = Poste::installe();
    let chemin = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/donnees/vieille");
    let offre = Dossier::nouveau(chemin).unwrap();
    let debut = temps_du_fil().unwrap();
    for _ in 0..FOIS {
        assert_eq!(preparer(&offre, &poste.lieux), Err(Panne::RienDeNeuf));
    }
    let total = temps_du_fil().unwrap() - debut;
    eprintln!(
        "Recherche locale sans nouveauté : {total:?} pour {FOIS}, soit {:?} par recherche",
        total / FOIS
    );
}
