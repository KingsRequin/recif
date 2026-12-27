//! Ce qui se lit sur un ouvrier pour retrouver les étiquettes d'une liste.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use recif_core::etiquettes::{
    AChercher, CheminsConnus, Cible, Connu, Couleur, Etiquettes, Identite, Sort, Sorts, Vu,
    douteux_parmi,
};
use recif_sys::disques::SansReveil;
use recif_sys::etiquettes::{
    cible_de, nom_reel, numeros_du_dossier, sort_du_numero, volume_du_dossier,
};

/// Des fichiers ou des étiquettes ont changé depuis que la recherche est partie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Perimee;

/// À lire sur un ouvrier ([`Recherche::lire`]).
#[derive(Debug)]
pub struct Recherche {
    revision: u64,
    quoi: Quoi,
}

#[derive(Debug)]
enum Quoi {
    /// Vrai s'il ne doit pas se réveiller.
    Dossier(PathBuf, AChercher, bool),
    /// Ceux de ces éléments qui ont une étiquette, un à un, et ce que la liste ne répète pas de leurs chemins.
    Elements(Vec<PathBuf>, CheminsConnus, Option<PathBuf>),
}

/// Ce que le disque a dit, à rendre à [`super::rapprocher`].
#[derive(Debug)]
pub struct Releve {
    revision: u64,
    lus: Lus,
}

#[derive(Debug)]
enum Lus {
    /// Ce qui, dans le dossier, peut avoir une étiquette.
    Dossier {
        dossier: PathBuf,
        volume: Option<u64>,
        vus: Vec<Vu>,
        sorts: Sorts,
    },
    Elements {
        /// Chaque élément, et comment la liste le nomme.
        lus: Vec<(Connu, Cible)>,
        sorts: Sorts,
        endormis: Endormis,
    },
}

/// Ceux que rien n'a lus, sur un disque qui dort ou un partage : leur chemin, et au même rang leur nom dans la liste.
#[derive(Debug, Default)]
struct Endormis {
    chemins: Vec<PathBuf>,
    noms: Vec<OsString>,
}

/// Les lectures du disque ; un essai a les siennes.
pub(super) struct Disque {
    pub volume: fn(&Path) -> io::Result<Option<u64>>,
    pub numeros: fn(&Path) -> io::Result<Vec<Vu>>,
    pub cible: fn(&Path) -> io::Result<Cible>,
    /// Comment le disque écrit le nom de cet élément.
    pub nom: fn(&Path) -> io::Result<OsString>,
    /// Vrai si lire cet élément ne réveille aucun disque.
    pub repond: fn(&mut SansReveil, &Path) -> bool,
    /// Dans un dossier de ce disque.
    pub sort: fn(&Path, Identite) -> Option<Sort>,
}

const WINDOWS: Disque = Disque {
    #[cfg(not(test))]
    volume: volume_du_dossier,
    #[cfg(test)]
    volume: essais::volume,
    numeros: numeros_du_dossier,
    cible: cible_de,
    nom: nom_reel,
    #[cfg(not(test))]
    repond: SansReveil::repond,
    #[cfg(test)]
    repond: essais::repond,
    sort: sort_du_numero,
};

impl Recherche {
    pub(super) fn du_dossier(revision: u64, dossier: PathBuf, a_chercher: AChercher) -> Self {
        Self {
            revision,
            quoi: Quoi::Dossier(dossier, a_chercher, false),
        }
    }

    pub(super) fn des_elements(
        revision: u64,
        chemins: Vec<PathBuf>,
        connus: CheminsConnus,
    ) -> Self {
        Self {
            revision,
            quoi: Quoi::Elements(chemins, connus, None),
        }
    }

    /// Le dossier s'est déjà lu, et sa liste n'a pas changé : si son disque dort, ou si c'est un partage, ses dernières
    /// couleurs connues suffisent.
    pub fn sans_reveil(mut self) -> Self {
        if let Quoi::Dossier(_, _, sans_reveil) = &mut self.quoi {
            *sans_reveil = true;
        }
        self
    }

    /// La liste nomme les éléments de `base` par ce qui suit : à plat, et dans les résultats d'un dossier.
    pub fn nommer_depuis(mut self, dossier: Option<PathBuf>) -> Self {
        if let Quoi::Elements(_, _, base) = &mut self.quoi {
            *base = dossier;
        }
        self
    }

    /// Lit le disque : sur un ouvrier. `None` si la liste n'a aucune étiquette.
    pub fn lire(self) -> Option<Releve> {
        self.lire_sur(&WINDOWS)
    }

    pub(super) fn lire_sur(self, disque: &Disque) -> Option<Releve> {
        let lus = match self.quoi {
            // `repond` ne suit pas le dernier nom : ce qui compte est ce que montre le dossier, fût-il une jonction.
            Quoi::Dossier(dossier, a_chercher, true)
                if !(disque.repond)(&mut SansReveil::default(), &dossier.join("x")) =>
            {
                dossier_endormi(&dossier, a_chercher)?
            }
            Quoi::Dossier(dossier, a_chercher, _) => lire_un_dossier(dossier, a_chercher, disque)?,
            Quoi::Elements(chemins, connus, base) => {
                lire_des_elements(connus.parmi(chemins), base.as_deref(), disque)?
            }
        };
        Some(Releve {
            revision: self.revision,
            lus,
        })
    }
}

/// Le nom, dans la liste, de l'élément de ce chemin : son chemin entier, ou ce qui suit `base`.
fn nom_dans_la_liste(base: Option<&Path>, chemin: OsString) -> OsString {
    let suite = base.and_then(|base| Path::new(&chemin).strip_prefix(base).ok());
    match suite.map(|suite| suite.as_os_str().to_owned()) {
        Some(nom) => nom,
        None => chemin,
    }
}

/// Rien ne s'y lit : ce que les étiquettes en savent.
fn dossier_endormi(dossier: &Path, a_chercher: AChercher) -> Option<Lus> {
    let noms: Vec<_> = a_chercher.connus.into_iter().map(|c| c.nom).collect();
    let chemins = noms.iter().map(|nom| dossier.join(nom)).collect();
    (!noms.is_empty()).then(|| Lus::Elements {
        lus: Vec::new(),
        sorts: Sorts::new(),
        endormis: Endormis { chemins, noms },
    })
}

fn lire_un_dossier(dossier: PathBuf, a_chercher: AChercher, disque: &Disque) -> Option<Lus> {
    let volume = (disque.volume)(&dossier).ok()?;
    if !a_chercher.concerne(volume) {
        return None;
    }
    if let Ok(vus) = (disque.numeros)(&dossier) {
        let vus = a_chercher.candidats(volume, vus);
        let douteux = a_chercher.douteux(volume, &vus).into_iter();
        let sorts = douteux.filter_map(|n| Some((n, (disque.sort)(&dossier, n)?)));
        return Some(Lus::Dossier {
            sorts: sorts.collect(),
            dossier,
            volume,
            vus,
        });
    }
    // Ce disque ne sait pas tout dire d'une passe : seuls les noms étiquetés se lisent.
    let lus = a_chercher.connus.into_iter().filter_map(|mut connu| {
        // L'étiquette l'écrit peut-être dans une autre casse que la liste.
        connu.nom = (disque.nom)(&dossier.join(&connu.nom)).ok()?;
        let cible = (disque.cible)(&dossier.join(&connu.nom)).ok()?;
        Some((connu, cible))
    });
    Some(elements_lus(lus.collect(), Endormis::default(), disque))
}

/// Une page peut montrer ce que rien ne vient de lire : aucun disque arrêté ne se réveille pour une couleur, et aucun
/// partage ne se demande.
fn lire_des_elements(connus: Vec<Connu>, base: Option<&Path>, disque: &Disque) -> Option<Lus> {
    if connus.is_empty() {
        return None;
    }
    let mut sans_reveil = SansReveil::default();
    let (mut lus, mut endormis) = (Vec::new(), Endormis::default());
    for mut connu in connus {
        let chemin = PathBuf::from(&connu.nom);
        connu.nom = nom_dans_la_liste(base, connu.nom);
        if !(disque.repond)(&mut sans_reveil, &chemin) {
            endormis.chemins.push(chemin);
            endormis.noms.push(connu.nom);
        } else if let Ok(cible) = (disque.cible)(&chemin) {
            lus.push((connu, cible));
        }
    }
    Some(elements_lus(lus, endormis, disque))
}

/// Ce que valent ces éléments, une fois demandé le sort de ceux qu'ils ont peut-être remplacés.
fn elements_lus(lus: Vec<(Connu, Cible)>, endormis: Endormis, disque: &Disque) -> Lus {
    let mut sorts = Sorts::new();
    for identite in douteux_parmi(&lus) {
        // N'importe quel dossier de ce disque convient.
        let du_disque = |c: &&Cible| c.identite.is_some_and(|(volume, _)| volume == identite.0);
        let voisin = lus.iter().map(|(_, cible)| cible).find(du_disque);
        let dossier = voisin.and_then(|cible| cible.chemin.parent());
        if let Some(sort) = dossier.and_then(|dossier| (disque.sort)(dossier, identite)) {
            sorts.insert(identite, sort);
        }
    }
    Lus::Elements {
        lus,
        sorts,
        endormis,
    }
}

impl Releve {
    pub(super) fn revision(&self) -> u64 {
        self.revision
    }

    /// Les couleurs, et vrai si les étiquettes sont à écrire.
    pub(super) fn rapprocher(
        &self,
        etiquettes: &mut Etiquettes,
        maintenant: i64,
    ) -> (HashMap<OsString, Couleur>, bool) {
        match &self.lus {
            Lus::Dossier {
                dossier,
                volume,
                vus,
                sorts,
            } => {
                let lu = etiquettes.rapprocher(*volume, dossier, vus, sorts, maintenant);
                (lu.couleurs, lu.change)
            }
            Lus::Elements {
                lus,
                sorts,
                endormis,
            } => {
                let cibles: Vec<Cible> = lus.iter().map(|(_, c)| c.clone()).collect();
                let (couleurs, change) =
                    etiquettes.rapprocher_des_elements(&cibles, sorts, maintenant);
                let noms = lus.iter().map(|(connu, _)| connu.nom.clone());
                let endormis = (endormis.noms.iter().cloned())
                    .zip(etiquettes.couleurs_connues(&endormis.chemins));
                let couleurs = noms.zip(couleurs).chain(endormis);
                let couleurs = couleurs.filter_map(|(nom, c)| Some((nom, c?)));
                (couleurs.collect(), change)
            }
        }
    }
}

/// Un essai endort des dossiers, et sait lesquels se sont lus.
#[cfg(test)]
pub mod essais {
    use std::sync::Mutex;

    use super::*;

    static ENDORMIS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    static LUS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

    pub fn endormir(dossier: &Path) {
        ENDORMIS.lock().unwrap().push(dossier.to_path_buf());
    }

    /// Combien de fois ce dossier s'est lu.
    pub fn lectures(dossier: &Path) -> usize {
        let lus = LUS.lock().unwrap();
        lus.iter().filter(|lu| *lu == dossier).count()
    }

    pub(super) fn volume(dossier: &Path) -> io::Result<Option<u64>> {
        LUS.lock().unwrap().push(dossier.to_path_buf());
        volume_du_dossier(dossier)
    }

    pub(super) fn repond(sans_reveil: &mut SansReveil, chemin: &Path) -> bool {
        let endormis = ENDORMIS.lock().unwrap();
        !endormis.iter().any(|dort| chemin.starts_with(dort)) && sans_reveil.repond(chemin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_chemin_reprend_le_nom_qu_il_a_dans_la_liste() {
        let nom = |base: Option<&str>, chemin: &str| {
            nom_dans_la_liste(base.map(Path::new), chemin.into())
        };
        // À plat, et les résultats du dossier.
        assert_eq!(nom(Some(r"C:\a"), r"C:\a\b\c.txt"), r"b\c.txt");
        // Une page, les Récents, « Partout ».
        assert_eq!(nom(None, r"C:\a\b\c.txt"), r"C:\a\b\c.txt");
    }
}
