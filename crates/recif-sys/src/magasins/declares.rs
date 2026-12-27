//! Ce que le registre dit des magasins et de leurs jeux, tel quel : `recif_core::magasins` y croit ou non.

use std::cell::RefCell;
use std::io;

use recif_core::magasins::{Magasin, ea, gog, ubisoft};

use super::registre::{Partie, Registre};

const DESINSTALLER: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const PARTIES: [Partie; 3] = [Partie::Machine32, Partie::Machine64, Partie::Utilisateur];

/// Tout ce que le registre déclare.
#[derive(Default)]
pub(super) struct Declares {
    /// Où est Steam, du plus sûr au moins sûr.
    pub(super) steam: Vec<String>,
    pub(super) gog: Vec<Gog>,
    /// Le chemin de `GalaxyClient.exe`.
    pub(super) galaxy: Option<String>,
    pub(super) ea: Vec<Ea>,
    pub(super) ubisoft: Vec<Ubisoft>,
    pub(super) refus: Vec<Refus>,
}

/// Le code avec lequel Windows a refusé de lire une clé de ce magasin.
pub(super) type Refus = (Magasin, i32);

/// Les valeurs de [`gog::Entree`].
pub(super) struct Gog([String; 6]);

/// Les valeurs de [`ea::Entree`].
pub(super) struct Ea([String; 5]);

/// Les valeurs de [`ubisoft::Entree`].
pub(super) struct Ubisoft([String; 4]);

impl Gog {
    pub(super) fn entree(&self) -> gog::Entree<'_> {
        let [id, nom, dossier, programme, parametres, depend_de] = &self.0;
        gog::Entree {
            id,
            nom,
            dossier,
            programme,
            parametres,
            depend_de,
        }
    }
}

impl Ea {
    pub(super) fn entree(&self) -> ea::Entree<'_> {
        let [cle, nom, editeur, dossier, icone] = &self.0;
        ea::Entree {
            cle,
            nom,
            editeur,
            dossier,
            icone,
        }
    }
}

impl Ubisoft {
    pub(super) fn entree(&self) -> ubisoft::Entree<'_> {
        let [id, dossier, nom, icone] = &self.0;
        ubisoft::Entree {
            id,
            dossier,
            nom,
            icone,
        }
    }
}

/// Lit pour un magasin, et note ce que Windows lui refuse.
struct Lecteur<'a> {
    registre: &'a dyn Registre,
    magasin: Magasin,
    refus: &'a RefCell<Vec<Refus>>,
}

impl Lecteur<'_> {
    /// Vide si la valeur manque.
    fn texte(&self, partie: Partie, cle: &str, nom: &str) -> String {
        self.noter(self.registre.texte(partie, cle, nom))
            .unwrap_or_default()
    }

    fn sous_cles(&self, partie: Partie, cle: &str) -> Vec<String> {
        self.noter(self.registre.sous_cles(partie, cle))
    }

    fn noter<T: Default>(&self, lu: io::Result<T>) -> T {
        lu.unwrap_or_else(|erreur| {
            let refus = (self.magasin, erreur.raw_os_error().unwrap_or_default());
            let mut tous = self.refus.borrow_mut();
            if !tous.contains(&refus) {
                tous.push(refus);
            }
            T::default()
        })
    }
}

pub(super) fn lire(registre: &dyn Registre) -> Declares {
    let refus = RefCell::default();
    let pour = |magasin| Lecteur {
        registre,
        magasin,
        refus: &refus,
    };
    // L'installeur de Steam n'écrit que la seconde ; Steam tient la première à jour.
    let steam = [
        (Partie::Utilisateur, r"SOFTWARE\Valve\Steam", "SteamPath"),
        (Partie::Machine32, r"SOFTWARE\Valve\Steam", "InstallPath"),
    ];
    let steam = steam.map(|(partie, cle, nom)| pour(Magasin::Steam).texte(partie, cle, nom));
    let steam = steam.into_iter().filter(|dossier| !dossier.is_empty());

    let lecteur = pour(Magasin::Gog);
    let mut gog = Vec::new();
    let mut galaxy = String::new();
    for partie in [Partie::Machine32, Partie::Machine64] {
        for id in lecteur.sous_cles(partie, r"SOFTWARE\GOG.com\Games") {
            let cle = format!(r"SOFTWARE\GOG.com\Games\{id}");
            let lire = |nom| lecteur.texte(partie, &cle, nom);
            let valeurs = ["gameName", "path", "exe", "launchParam", "dependsOn"];
            let [nom, dossier, programme, parametres, depend_de] = valeurs.map(lire);
            gog.push(Gog([id, nom, dossier, programme, parametres, depend_de]));
        }
        if galaxy.is_empty() {
            galaxy = lecteur.texte(partie, r"SOFTWARE\GOG.com\GalaxyClient\paths", "client");
        }
    }
    let galaxy = (!galaxy.is_empty())
        .then(|| format!(r"{}\GalaxyClient.exe", galaxy.trim_end_matches('\\')));

    let lecteur = pour(Magasin::Ea);
    let mut jeux_d_ea = Vec::new();
    for partie in PARTIES {
        for id in lecteur.sous_cles(partie, DESINSTALLER) {
            let cle = format!(r"{DESINSTALLER}\{id}");
            let lire = |nom| lecteur.texte(partie, &cle, nom);
            let editeur = lire("Publisher");
            // Des centaines de programmes : seuls ceux d'EA se lisent en entier.
            let entree = ea::Entree {
                cle: &id,
                editeur: &editeur,
                ..ea::Entree::default()
            };
            if ea::description(entree).is_some() {
                let (nom, dossier) = (lire("DisplayName"), lire("InstallLocation"));
                let icone = lire("DisplayIcon");
                jeux_d_ea.push(Ea([id, nom, editeur, dossier, icone]));
            }
        }
    }

    let installes = r"SOFTWARE\Ubisoft\Launcher\Installs";
    let lecteur = pour(Magasin::Ubisoft);
    let ids = lecteur.sous_cles(Partie::Machine32, installes).into_iter();
    let ubisoft = ids.map(|id| {
        let lire = |cle: String, nom| lecteur.texte(Partie::Machine32, &cle, nom);
        let dossier = lire(format!(r"{installes}\{id}"), "InstallDir");
        let programme = format!(r"{DESINSTALLER}\Uplay Install {id}");
        let nom = lire(programme.clone(), "DisplayName");
        let icone = lire(programme, "DisplayIcon");
        Ubisoft([id, dossier, nom, icone])
    });
    let ubisoft = ubisoft.collect();
    Declares {
        steam: steam.collect(),
        gog,
        galaxy,
        ea: jeux_d_ea,
        ubisoft,
        refus: refus.into_inner(),
    }
}
