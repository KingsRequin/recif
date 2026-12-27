//! Ce que partagent les essais : une installation dans un dossier temporaire, et un monde qui se souvient.

use std::cell::{Cell, RefCell};
use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use tempfile::TempDir;

use crate::cles::{CLES, Cle};
use crate::disque::{self, empreinte};
use crate::lieux::{Etats, Lieux};
use crate::manifeste::Version;
use crate::processus::Processus;
use crate::source::{APoser, Prete};
use crate::veilleur::Monde;

macro_rules! donnee {
    ($nom:literal) => {
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/donnees/", $nom)
    };
}
pub const MANIFESTE: &[u8] = include_bytes!(donnee!("neuve/recif.json"));
pub const USUELLE: &str = include_str!(donnee!("neuve/recif.json.minisig"));
pub const SECOURS: &str = include_str!(donnee!("neuve/secours.minisig"));
pub const ETRANGERE: &str = include_str!(donnee!("neuve/etrangere.minisig"));
pub const SUIVANTE: &str = include_str!(donnee!("neuve/suivante.minisig"));
pub const VIEUX: &[u8] = include_bytes!(donnee!("vieille/recif.json"));
pub const VIEUX_SIGNE: &str = include_str!(donnee!("vieille/recif.json.minisig"));
pub const VIEUX_SIGNE_ETRANGERE: &str = include_str!(donnee!("vieille/etrangere.minisig"));

/// Les clés de [`ETRANGERE`] et de [`SUIVANTE`], que Récif prendrait en changeant de clé.
pub const CLE_ETRANGERE: Cle = Cle("RWRdbglDGxRp4w4HSraXdygWmqvIbg8iy9ENnAL28qK4ODSuKJGvBQ/R");
pub const CLE_SUIVANTE: Cle = Cle("RWTDNqaoZRZWeqfF9wQvYyMh7FLB0mCisxpPwvxQVd759GI7iEqiUC5M");

pub const ANCIEN: &str = "recif 0.1.0, libmpv-aaaaaaaaaaaa.dll";
/// Posée par-dessus l'ancienne, et sans fenêtre encore.
pub const ENTRE_DEUX: &str = "recif 0.1.5, libmpv-aaaaaaaaaaaa.dll";
pub const NEUF: &str = "recif 0.2.0, libmpv-0123456789ab.dll";
pub const ETAT_D_AVANT: &str = "l'état d'avant";
pub const ETAT_NEUF: &str = "l'état écrit par la neuve";

pub fn version(texte: &str) -> Version {
    texte.parse().unwrap()
}

/// Une installation de la version 0.1.0, qui a un état.
pub struct Poste {
    pub racine: TempDir,
    pub lieux: Lieux,
}

impl Poste {
    pub fn vide() -> Self {
        let racine = tempfile::tempdir().unwrap();
        let sous = |nom: &str| racine.path().join(nom);
        let lieux = Lieux {
            programme: sous("programme"),
            maj: sous("maj"),
            etats: Some(Etats {
                dossier: sous("donnees"),
                noms: vec!["etat.json".into(), "pages.json".into()],
            }),
            porte: Some(sous("porte")),
            cles: CLES.to_vec(),
            actuelle: version("0.1.0"),
        };
        for dossier in ["donnees", "porte", "telecharge"] {
            fs::create_dir(sous(dossier)).unwrap();
        }
        Self { racine, lieux }
    }

    pub fn installe() -> Self {
        let poste = Self::vide();
        fs::create_dir(&poste.lieux.programme).unwrap();
        fs::write(poste.lieux.exe(), ANCIEN).unwrap();
        fs::write(
            poste.lieux.programme.join("libmpv-aaaaaaaaaaaa.dll"),
            "vieux lecteur",
        )
        .unwrap();
        fs::write(poste.etat(), ETAT_D_AVANT).unwrap();
        poste
    }

    pub fn etat(&self) -> std::path::PathBuf {
        self.racine.path().join("donnees/etat.json")
    }

    pub fn exe(&self) -> String {
        fs::read_to_string(self.lieux.exe()).expect("recif.exe manque")
    }

    pub fn lu(&self, chemin: &Path) -> Option<String> {
        fs::read_to_string(chemin).ok()
    }

    /// La version 0.2.0, avec son lecteur et la porte.
    pub fn neuve(&self) -> Prete {
        let telecharge = self.racine.path().join("telecharge");
        let un = |(nom, contenu): (&str, &str)| {
            let source = telecharge.join(nom);
            fs::write(&source, contenu).unwrap();
            let empreinte = Some(empreinte(&source).unwrap());
            APoser {
                nom: nom.into(),
                source,
                empreinte,
            }
        };
        let fichiers = [
            ("recif.exe", NEUF),
            ("libmpv-0123456789ab.dll", "neuf lecteur"),
            ("recif-porte.exe", "porte"),
        ];
        Prete {
            version: version("0.2.0"),
            fichiers: fichiers.into_iter().map(un).collect(),
            locale: false,
        }
    }
}

/// Ce que fait la neuve une fois lancée.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Neuve {
    /// Elle dit qu'elle vit, écrit son état, et reste.
    Tient,
    MeurtAussitot,
    MeurtApresAvoirParle,
    NeDitRien,
    NeDemarrePas,
    /// On l'arrête pendant son épreuve.
    SArreteProprement,
}

/// Rien n'y est vrai, sauf le disque. Le temps n'y passe que quand on l'attend.
pub struct MondeFictif<'a> {
    pub poste: &'a Poste,
    pub neuve: Neuve,
    pub refuse_l_arret: bool,
    /// L'utilisateur a ouvert un autre Récif.
    pub autre_ouvert: Cell<bool>,
    /// De même, juste après que le veilleur a lancé la neuve.
    pub autre_apres_la_neuve: Cell<bool>,
    /// `recif.exe.neuf` change pendant que Récif s'arrête.
    pub abime_a_l_arret: Cell<bool>,
    pub session_finit: Cell<bool>,
    pub tourne: Cell<bool>,
    pub passe: Cell<Duration>,
    pub dits: RefCell<Vec<String>>,
    /// Chaque processus lancé : le contenu de son programme, et l'heure de sa mort.
    pub nes: RefCell<Vec<(String, Option<Duration>)>>,
    /// Pendant l'attente : le fil des essais y change le monde.
    pub entre_temps: Option<&'a dyn Fn()>,
}

impl<'a> MondeFictif<'a> {
    pub fn nouveau(poste: &'a Poste, neuve: Neuve) -> Self {
        Self {
            poste,
            neuve,
            refuse_l_arret: false,
            autre_ouvert: Cell::new(false),
            autre_apres_la_neuve: Cell::new(false),
            abime_a_l_arret: Cell::new(false),
            session_finit: Cell::new(false),
            tourne: Cell::new(true),
            passe: Cell::new(Duration::ZERO),
            dits: RefCell::default(),
            nes: RefCell::default(),
            entre_temps: None,
        }
    }

    /// Le programme du dernier Récif lancé, s'il vit.
    pub fn qui_tourne(&self) -> Option<String> {
        let nes = self.nes.borrow();
        let (contenu, mort) = nes.last()?;
        let vit = mort.is_none_or(|mort| mort > self.passe.get());
        (vit && self.tourne.get()).then(|| contenu.clone())
    }
}

impl Monde for MondeFictif<'_> {
    fn arreter(&self) -> Result<(), String> {
        if self.refuse_l_arret {
            return Err("une opération".into());
        }
        if self.abime_a_l_arret.get() {
            fs::write(self.poste.lieux.neuf(), "autre chose").unwrap();
        }
        self.tourne.set(false);
        Ok(())
    }

    fn est_libre(&self) -> bool {
        !self.autre_ouvert.get() && self.qui_tourne().is_none()
    }

    fn sait_demarrer(&self, exe: &Path) -> io::Result<bool> {
        assert!(
            self.tourne.get(),
            "Récif tourne encore pendant qu'on regarde"
        );
        let contenu = fs::read_to_string(exe)?;
        assert_eq!(contenu, NEUF);
        Ok(self.neuve != Neuve::NeDemarrePas)
    }

    fn lancer(&self, exe: &Path) -> io::Result<Processus> {
        let contenu = fs::read_to_string(exe)?;
        assert!(!self.autre_ouvert.get(), "un Récif est ouvert");
        let maintenant = self.passe.get();
        let numero = self.nes.borrow().len() as u32;
        let qui = Processus { numero, ne: 0 };
        let mut mort = None;
        if contenu == NEUF {
            let parle = !matches!(self.neuve, Neuve::MeurtAussitot | Neuve::NeDitRien);
            if parle {
                let dit = serde_json::to_vec(&qui).unwrap();
                fs::write(self.poste.lieux.vivante(), dit).unwrap();
                fs::write(self.poste.etat(), ETAT_NEUF).unwrap();
            }
            mort = match self.neuve {
                Neuve::MeurtAussitot => Some(maintenant),
                Neuve::MeurtApresAvoirParle | Neuve::SArreteProprement => {
                    Some(maintenant + Duration::from_secs(3))
                }
                _ => None,
            };
        } else {
            assert!([ANCIEN, ENTRE_DEUX].contains(&&*contenu), "{contenu}");
        }
        self.autre_ouvert.set(self.autre_apres_la_neuve.take());
        self.tourne.set(true);
        self.nes.borrow_mut().push((contenu, mort));
        Ok(qui)
    }

    fn fini(&self, qui: Processus) -> Option<u32> {
        let nes = self.nes.borrow();
        let (contenu, mort) = &nes[qui.numero as usize];
        let propre = contenu == NEUF && self.neuve == Neuve::SArreteProprement;
        mort.filter(|mort| *mort <= self.passe.get())
            .map(|_| if propre { 0 } else { 0xC000_0005 })
    }

    fn tuer(&self, qui: Processus) {
        self.nes.borrow_mut()[qui.numero as usize].1 = Some(self.passe.get());
    }

    fn attendre(&self, temps: Duration) {
        self.passe.set(self.passe.get() + temps);
        if let Some(entre_temps) = self.entre_temps {
            entre_temps();
        }
    }

    fn session_finit(&self) -> bool {
        self.session_finit.get()
    }

    fn dire(&self, texte: &str) {
        self.dits.borrow_mut().push(texte.to_owned());
    }
}

/// Aucun morceau, aucun journal : rien ne reste à finir.
pub fn rien_ne_traine(poste: &Poste) {
    let lieux = &poste.lieux;
    assert!(!disque::present(&lieux.neuf()), "recif.exe.neuf traîne");
    assert!(!disque::present(&lieux.journal()), "pose.json traîne");
}
