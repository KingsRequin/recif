//! Le RAR lu par un enfant : un fil de ce processus tient sa place, derrière de vrais tubes.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use recif_core::extraction::{Borne, Mot};

use super::super::enfant::{envoyer, lire_par_un_enfant, servir};
use super::*;
use crate::processus::{Controle, Lancer, Processus};

#[derive(Default)]
struct EnFil(AtomicBool);

impl Controle for EnFil {
    fn numero(&self) -> u32 {
        0
    }

    fn tuer(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    fn fini(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    fn code_de_fin(&self) -> Option<u32> {
        None
    }

    fn memoire(&self) -> Option<u64> {
        None
    }
}

type Role = fn(io::PipeReader, io::PipeWriter);

/// Un enfant qui tient `role`, et de quoi savoir s'il a été tué.
fn enfant(role: Role) -> (Lancer, Arc<EnFil>) {
    let controle = Arc::new(EnFil::default());
    let tenu = Arc::clone(&controle);
    let lancer = move || {
        let (demandes, entree) = io::pipe()?;
        let (sortie, reponses) = io::pipe()?;
        std::thread::spawn(move || role(demandes, reponses));
        Ok(Processus {
            entree: Box::new(entree),
            sortie: Box::new(sortie),
            controle: Arc::clone(&tenu) as Arc<dyn Controle>,
        })
    };
    (Box::new(lancer), controle)
}

fn le_vrai(demandes: io::PipeReader, reponses: io::PipeWriter) {
    let _ = servir(demandes, reponses);
}

/// Ce que rend une lecture dont l'enfant dit `dite`, et meurt.
fn lire_ce_qui_est_dit(dite: Vec<u8>) -> Result<(), EchecDExtraction> {
    let lancer: Lancer = Box::new(move || {
        Ok(Processus {
            entree: Box::new(io::sink()),
            sortie: Box::new(io::Cursor::new(dite.clone())),
            controle: Arc::new(EnFil::default()),
        })
    });
    lire_par_un_enfant(
        &lancer,
        &donnees("version.rar"),
        &Secret::default(),
        MEMOIRE,
        &jeton(),
        &mut Recu::default(),
    )
}

/// Ce qu'une lecture a donné, dans l'ordre.
#[derive(Debug, Default, PartialEq)]
struct Recu {
    annonces: Vec<u64>,
    entrees: Vec<(Entete, Vec<u8>)>,
    jetes: u64,
    fin_incertaine: bool,
    /// Au-delà, le taux est dépassé.
    jetes_max: Option<u64>,
    refuser: bool,
}

impl Puits for Recu {
    fn annoncer(&mut self, octets: u64) {
        self.annonces.push(octets);
    }

    fn entree(&mut self, entete: &Entete) -> Result<(), EchecDExtraction> {
        self.entrees.push((entete.clone(), Vec::new()));
        Ok(())
    }

    fn octets(&mut self, octets: &[u8]) -> Result<(), EchecDExtraction> {
        if self.refuser {
            return Err(EchecDExtraction::Plein);
        }
        self.entrees.last_mut().unwrap().1.extend(octets);
        Ok(())
    }

    fn jeter(&mut self, octets: u64) -> Result<(), EchecDExtraction> {
        self.jetes += octets;
        match self.jetes_max {
            Some(max) if self.jetes > max => Err(Borne::Taux.into()),
            _ => Ok(()),
        }
    }

    fn fin_incertaine(&mut self) {
        self.fin_incertaine = true;
    }
}

const MEMOIRE: u32 = 160 << 10;

fn par_l_enfant(
    role: Role,
    nom: &str,
    secret: &str,
    memoire_kio: u32,
    recu: &mut Recu,
) -> Result<(), EchecDExtraction> {
    let (lancer, controle) = enfant(role);
    let secret = Secret::new(secret.to_owned());
    let lue = lire_par_un_enfant(&lancer, &donnees(nom), &secret, memoire_kio, &jeton(), recu);
    assert!(controle.fini(), "il ne survit jamais à la lecture");
    lue
}

/// L'enfant dit exactement ce que dirait une lecture ici : noms, dates, octets et raison de l'échec.
#[test]
fn l_enfant_dit_la_meme_chose() {
    for (nom, secret, memoire_kio) in [
        ("version.rar", "", MEMOIRE),
        ("version.rar", "", 1),
        ("archive.part1.rar", "", MEMOIRE),
        ("comment-hpw-password.rar", "", MEMOIRE),
        ("comment-hpw-password.rar", "faux", MEMOIRE),
        ("comment-hpw-password.rar", "password", MEMOIRE),
        ("absent.rar", "", MEMOIRE),
    ] {
        let mut ici = Recu::default();
        let secret_ici = Secret::new(secret.to_owned());
        let attendu = lire(&donnees(nom), &secret_ici, memoire_kio, &jeton(), &mut ici);
        let mut la = Recu::default();
        let lue = par_l_enfant(le_vrai, nom, secret, memoire_kio, &mut la);
        assert_eq!((lue, la), (attendu, ici), "{nom}, « {secret} »");
    }
}

#[test]
fn un_enfant_mort_rend_une_archive_abimee() {
    let roles: [Role; 5] = [
        // Mort avant d'avoir lu.
        |_, _| {},
        // Mort au milieu d'un message.
        |_, mut reponses| {
            let _ = reponses.write_all(&[40, 0, 0, 0, b'{']);
        },
        // Un message démesuré : rien ne se réserve pour lui.
        |_, mut reponses| {
            let _ = reponses.write_all(&u32::MAX.to_le_bytes());
        },
        // Une fin qui dépasse la taille d'un message.
        |_, mut reponses| {
            let mut fin = b"{\"Fin\":null}".to_vec();
            fin.resize((1 << 20) + 1, b' ');
            let _ = reponses.write_all(&(fin.len() as u32).to_le_bytes());
            let _ = reponses.write_all(&fin);
        },
        // Du texte qui n'est pas un message.
        |_, mut reponses| {
            let _ = reponses.write_all(b"\x03\0\0\0abc");
        },
    ];
    for role in roles {
        let lue = par_l_enfant(role, "version.rar", "", MEMOIRE, &mut Recu::default());
        assert_eq!(lue, Err(EchecDExtraction::Abime));
    }
}

/// Les flux cachés d'un RAR n'arrivent pas en octets, mais comptent : sans eux, ils échapperaient au taux du parent.
#[test]
fn ce_qui_se_jette_et_la_fin_incertaine_se_relaient() {
    let role: Role = |_, reponses| {
        let _ = envoyer(reponses, |puits| {
            puits.jeter(70)?;
            puits.jeter(u64::MAX - 100)?;
            puits.fin_incertaine();
            Err(EchecDExtraction::Hostile)
        });
    };
    let mut recu = Recu::default();
    let lue = par_l_enfant(role, "version.rar", "", MEMOIRE, &mut recu);
    assert_eq!(lue, Err(EchecDExtraction::Hostile));
    assert_eq!((recu.jetes, recu.fin_incertaine), (u64::MAX - 30, true));

    let mut borne = Recu {
        jetes_max: Some(1000),
        ..Recu::default()
    };
    let lue = par_l_enfant(role, "version.rar", "", MEMOIRE, &mut borne);
    assert_eq!(lue, Err(Borne::Taux.into()));
    assert!(!borne.fin_incertaine, "la lecture s'arrête là");
}

/// Chaque raison qu'UnRAR peut donner garde sa phrase de l'autre côté du tube.
#[test]
fn chaque_raison_passe_le_tube() {
    for raison in [
        EchecDExtraction::Hostile,
        Borne::Memoire.into(),
        Borne::FluxCaches.into(),
        EchecDExtraction::Abime,
        EchecDExtraction::VolumeManquant,
        EchecDExtraction::Methode("RAR d'une version à venir".to_owned()),
        EchecDExtraction::MotDePasse(Mot::Faux),
        EchecDExtraction::MotDePasse(Mot::Douteux),
        EchecDExtraction::Disque(io::ErrorKind::NotFound),
        EchecDExtraction::Disque(io::ErrorKind::PermissionDenied),
        EchecDExtraction::Disque(io::ErrorKind::Other),
    ] {
        let mut dite = Vec::new();
        envoyer(&mut dite, |_| Err(raison.clone())).unwrap();
        let lue = lire_ce_qui_est_dit(dite);
        assert_eq!(lue, Err(raison));
    }
}

/// Une copie passe le tube avec le nom de son modèle.
#[test]
fn une_copie_passe_le_tube() {
    use super::fabriques::{Rar, rar_5};
    let dossier = tempfile::tempdir().unwrap();
    let rar = dossier.path().join("a.rar");
    let modele = r"d\été.txt";
    let octets = rar_5(&[(modele, Rar::Fichier(b"x")), ("b", Rar::Renvoi(5, modele))]);
    fs::write(&rar, octets).unwrap();
    let (lancer, _) = enfant(le_vrai);
    let mut recu = Recu::default();
    let secret = Secret::default();
    lire_par_un_enfant(&lancer, &rar, &secret, MEMOIRE, &jeton(), &mut recu).unwrap();
    let genres: Vec<_> = recu.entrees.iter().map(|(e, _)| e.genre.clone()).collect();
    let copie = Genre::Copie {
        de: modele.to_owned(),
    };
    assert_eq!(genres, [Genre::Fichier, copie]);
}

/// Un puits qui refuse arrête l'enfant, et sa raison est rendue.
#[test]
fn le_refus_du_parent_est_rendu() {
    let mut recu = Recu {
        refuser: true,
        ..Recu::default()
    };
    let lue = par_l_enfant(le_vrai, "version.rar", "", MEMOIRE, &mut recu);
    assert_eq!(lue, Err(EchecDExtraction::Plein));
}

/// Un enfant coincé ne retient pas l'arrêt.
#[test]
fn l_arret_tue_un_enfant_coince() {
    let (lancer, controle) = enfant(|mut demandes, reponses| {
        // Il lit tout, ne dit rien, et tient sa sortie ouverte tant que le parent vit.
        let _ = demandes.read_to_end(&mut Vec::new());
        drop(reponses);
    });
    let arret = Arc::new(AtomicU64::new(1));
    let lue = lire_par_un_enfant(
        &lancer,
        &donnees("version.rar"),
        &Secret::default(),
        MEMOIRE,
        &Jeton::new(arret, 0),
        &mut Recu::default(),
    );
    assert_eq!(lue, Err(EchecDExtraction::Arrete));
    assert!(controle.fini());
}

/// Une date d'avant 1970 passe le tube.
#[test]
fn une_date_ancienne_passe() {
    for date in [
        UNIX_EPOCH - Duration::from_millis(1500),
        UNIX_EPOCH,
        UNIX_EPOCH + Duration::from_secs(1_500_000_000),
    ] {
        assert_eq!(super::super::enfant::aller_retour(date), Some(date));
    }
}
