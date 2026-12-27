//! Ce qu'un renommage en lot a mis sous un nom provisoire, noté avant de le faire : si Récif ou le PC s'arrête entre les
//! deux étages, le Récif suivant rend un nom à ce qui y est resté.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime};

use recif_core::annulation::Faite;
use recif_core::chemin::lettre_du_chemin;
use recif_core::lot::{Paire, Place, est_provisoire, places};
use recif_core::session::CheminRetenu;
use recif_core::stockage::{ecrire_atomique_avec, lire_octets, mettre_de_cote};
use serde::{Deserialize, Deserializer, Serialize};
use windows::Win32::Storage::FileSystem::{
    MOVE_FILE_FLAGS, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};
use windows::core::HSTRING;

use super::Bilan;
use super::trace::trace;
use crate::disques::{GenreDisque, SansReveil, genre_du_lecteur};
use crate::erreurs::erreur_io;
use crate::incidents::signaler;

/// Au-delà, ce qui garde un nom provisoire s'oublie : son disque ou son partage n'est pas revenu.
const JOURS_GARDES: u32 = 365;

/// En millisecondes, avant chaque nouvel essai d'écrire le fichier : un antivirus ou une sauvegarde le tient un moment.
const ATTENTES: [u64; 5] = [25, 50, 100, 200, 400];

/// Un élément entre ses deux noms.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct EnRoute {
    origine: CheminRetenu,
    provisoire: CheminRetenu,
    voulu: CheminRetenu,
    /// Pourquoi il est resté là, la dernière fois que l'utilisateur l'a su.
    #[serde(
        default,
        deserialize_with = "raison_connue",
        skip_serializing_if = "Option::is_none"
    )]
    dit: Option<Raison>,
    /// Pourquoi il reste là, ce que l'utilisateur ne sait pas encore ([`Carnet::remis`]).
    #[serde(skip)]
    a_dire: Option<Raison>,
    /// Le nom que la réparation lui a donné, ce que ni les pages ni l'utilisateur ne savent encore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retrouve: Option<CheminRetenu>,
    /// Le jour de son lot, compté depuis 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    jour: Option<u32>,
}

/// Pourquoi un élément garde son nom provisoire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Raison {
    /// Ses deux noms sont pris.
    Pris,
    /// Windows refuse de le renommer.
    Refuse,
    /// Il est sur un partage réseau, que Récif n'interroge pas à son lancement.
    Partage,
}

/// Celle d'un Récif plus récent se lit comme aucune : elle ne fait pas rejeter tout le fichier.
fn raison_connue<'de, D: Deserializer<'de>>(lu: D) -> Result<Option<Raison>, D::Error> {
    let lu = serde_json::Value::deserialize(lu)?;
    Ok(serde_json::from_value(lu).ok())
}

/// Ce qu'on sait d'un disque sans le déranger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Acces {
    Repond,
    Partage,
    /// Endormi, ou absent.
    Muet,
}

impl EnRoute {
    /// Un fichier retouché à la main ne fait renommer rien d'autre qu'un nom provisoire, dans son dossier.
    fn chemins(&self) -> Option<[PathBuf; 3]> {
        let chemins = [&self.origine, &self.provisoire, &self.voulu].map(PathBuf::from);
        let [origine, provisoire, voulu] = &chemins;
        let dossier = provisoire.parent();
        let sur = provisoire.is_absolute()
            && est_une_etape(provisoire)
            && [origine, voulu].map(|chemin| chemin.parent()) == [dossier; 2];
        sur.then_some(chemins)
    }

    /// Le nom déjà rendu, s'il est bien un des siens.
    fn deja_retrouve(&self, [origine, _, voulu]: &[PathBuf; 3]) -> Option<PathBuf> {
        let nom = self.retrouve.as_ref().map(PathBuf::from)?;
        [origine, voulu].contains(&&nom).then_some(nom)
    }
}

/// Aujourd'hui, compté depuis 1970.
fn aujourd_hui() -> u32 {
    let depuis = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    depuis.map_or(0, |d| (d.as_secs() / 86_400) as u32)
}

/// Le nom à dire d'un élément : l'ancien, ou celui qu'un Ctrl+Z lui rendait quand il était déjà en route.
fn nom_a_dire([origine, _, voulu]: &[PathBuf; 3]) -> &Path {
    match est_une_etape(origine) {
        true => voulu,
        false => origine,
    }
}

fn est_une_etape(chemin: &Path) -> bool {
    chemin.file_name().is_some_and(est_provisoire)
}

/// Le fichier de ce qui est en route, tous lots confondus ; il n'existe que s'il y en a. Un seul par processus, et un
/// seul processus à la fois : ce qu'il y lit au départ vient d'un Récif qui n'est plus là.
#[derive(Debug)]
pub struct Carnet {
    fichier: PathBuf,
    contenu: Mutex<Contenu>,
}

#[derive(Debug, Default)]
struct Contenu {
    /// `anciens` dit ce qu'il y avait dans le fichier.
    lu: bool,
    /// Lus au départ : ce qu'un autre Récif n'a pas fini.
    anciens: Vec<EnRoute>,
    /// Ceux des lots de ce processus ; d'un lot fini, ce qui a gardé un nom provisoire.
    en_cours: BTreeMap<usize, Vec<EnRoute>>,
    dernier: usize,
}

impl Contenu {
    /// Lit `fichier`, si ce n'est pas fait. En erreur, il ne doit pas être réécrit.
    fn completer(&mut self, fichier: &Path) -> io::Result<()> {
        if !self.lu {
            self.anciens = lire_les_anciens(fichier)?;
            self.lu = true;
        }
        Ok(())
    }
}

/// Ce que [`Carnet::reparer`] a fait. Un nom cité est celui que l'utilisateur connaît.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reparation {
    /// Chaque renommage fait : `(nom provisoire, nom retrouvé)`.
    pub deplaces: Vec<Paire>,
    /// Combien ont retrouvé leur ancien nom.
    pub rendus: usize,
    /// L'ancien était pris : `(ancien nom, celui que le lot leur donnait)`.
    pub avances: Vec<Paire>,
    /// Ils gardent leur nom provisoire, ce que l'utilisateur ne sait pas encore : `(ancien nom, nom provisoire)`.
    pub restes: Vec<Paire>,
    /// De même sur un partage réseau, où ils n'ont pas été regardés.
    pub partages: Vec<Paire>,
    /// Ceux dont il n'y a rien de neuf à dire.
    pub tus: usize,
}

impl Carnet {
    /// Lit `fichier`. Illisible, il se relit avant toute écriture : elle effacerait ce qu'il retient.
    pub fn lire(fichier: PathBuf) -> Self {
        let mut contenu = Contenu::default();
        if let Err(e) = contenu.completer(&fichier) {
            signaler(format_args!(
                "Le fichier des renommages en lot ne se lit pas : {e} ; ce qu'il retient attendra le prochain lancement"
            ));
        }
        Self {
            fichier,
            contenu: Mutex::new(contenu),
        }
    }

    pub fn a_reparer(&self) -> bool {
        !self.contenu().anciens.is_empty()
    }

    fn contenu(&self) -> MutexGuard<'_, Contenu> {
        (self.contenu.lock()).unwrap_or_else(PoisonError::into_inner)
    }

    /// Retient un lot avant son premier étage : chaque paire, et le nom provisoire qu'elle prend. Rend son
    /// numéro, pour [`finir`](Self::finir). En erreur, rien n'est retenu : le lot ne doit pas partir.
    pub(super) fn noter<'a>(
        &self,
        lot: impl Iterator<Item = (&'a Paire, &'a Path)>,
    ) -> io::Result<usize> {
        self.noter_avec(lot, thread::sleep)
    }

    /// [`Self::noter`], où `attendre` laisse passer le temps entre deux essais d'écriture.
    pub(super) fn noter_avec<'a>(
        &self,
        lot: impl Iterator<Item = (&'a Paire, &'a Path)>,
        attendre: impl FnMut(Duration),
    ) -> io::Result<usize> {
        let jour = aujourd_hui();
        let en_route = lot.map(|((origine, voulu), provisoire)| EnRoute {
            origine: origine.as_path().into(),
            provisoire: provisoire.into(),
            voulu: voulu.as_path().into(),
            dit: None,
            a_dire: None,
            retrouve: None,
            jour: Some(jour),
        });
        let mut contenu = self.contenu();
        contenu.completer(&self.fichier)?;
        contenu.dernier += 1;
        let numero = contenu.dernier;
        contenu.en_cours.insert(numero, en_route.collect());
        if let Err(e) = self.essayer_d_ecrire(&contenu, attendre) {
            contenu.en_cours.remove(&numero);
            return Err(e);
        }
        Ok(numero)
    }

    /// Un lot est fini, sous ce `numero` s'il était noté : il n'en reste que ce qui a gardé un nom provisoire. Ce que
    /// d'autres lots avaient laissé ainsi, et que celui-ci a repris, s'oublie.
    pub(super) fn finir(&self, numero: Option<usize>, bilan: &Bilan) {
        let faites = match &bilan.faite {
            Some(Faite::RenommageEnLot { paires }) => &paires[..],
            _ => &[],
        };
        let partis = faites.iter().chain(&bilan.provisoires);
        let partis = partis.map(|(avant, _)| avant.as_path());
        let partis: HashSet<&Path> = partis.filter(|avant| est_une_etape(avant)).collect();
        let en_route = bilan.provisoires.iter();
        let en_route: HashMap<&Path, &Path> = en_route.map(|(o, ici)| (&**o, &**ici)).collect();

        let mut contenu = self.contenu();
        let fini = numero.and_then(|numero| Some((numero, contenu.en_cours.remove(&numero)?)));
        if fini.is_none() && partis.is_empty() {
            return;
        }
        if let Err(e) = contenu.completer(&self.fichier) {
            signaler(format_args!(
                "Le fichier des renommages en lot ne se lit toujours pas : {e}"
            ));
            return;
        }
        let reste = |e: &EnRoute| !partis.contains(PathBuf::from(&e.provisoire).as_path());
        contenu.anciens.retain(reste);
        contenu
            .en_cours
            .values_mut()
            .for_each(|lot| lot.retain(reste));
        if let Some((numero, mut lot)) = fini {
            lot.retain_mut(|element| {
                let ici = en_route.get(PathBuf::from(&element.origine).as_path());
                ici.map(|&ici| element.provisoire = ici.into()).is_some()
            });
            contenu.en_cours.insert(numero, lot);
        }
        contenu.en_cours.retain(|_, lot| !lot.is_empty());
        self.ecrire(&contenu);
    }

    fn ecrire(&self, contenu: &Contenu) {
        if let Err(e) = self.essayer_d_ecrire(contenu, thread::sleep) {
            signaler(format_args!(
                "Le fichier des renommages en lot ne s'est pas écrit : {e}"
            ));
        }
    }

    /// Une fois rendu, le fichier est sur son disque, sous son nom : le lot peut être sur un autre, qui écrirait avant. Tenu
    /// par un autre programme, il se réessaie après chaque attente.
    fn essayer_d_ecrire(
        &self,
        contenu: &Contenu,
        mut attendre: impl FnMut(Duration),
    ) -> io::Result<()> {
        let mut attentes = ATTENTES.into_iter();
        loop {
            match (self.ecrire_une_fois(contenu), attentes.next()) {
                (Err(e), Some(attente)) if est_tenu(&e) => attendre(Duration::from_millis(attente)),
                (ecrit, _) => return ecrit,
            }
        }
    }

    fn ecrire_une_fois(&self, contenu: &Contenu) -> io::Result<()> {
        let lots = contenu.en_cours.values().flatten();
        let tous: Vec<&EnRoute> = contenu.anciens.iter().chain(lots).collect();
        if tous.is_empty() {
            return match std::fs::remove_file(&self.fichier) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                autre => autre,
            };
        }
        let texte = serde_json::to_vec_pretty(&tous)?;
        let ranger = |de: &Path, vers: &Path| {
            renommer(de, vers, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)
        };
        ecrire_atomique_avec(&self.fichier, &texte, ranger)
    }

    /// Rend un nom à ce qu'un autre Récif a laissé en route. Aucun nom pris ne s'écrase, aucun disque ne se réveille et
    /// aucun partage n'est interrogé. Ce qui a changé se redit au lancement suivant, tant que [`remis`](Self::remis) n'a
    /// pas été appelé. À appeler depuis un ouvrier.
    pub fn reparer(&self) -> Reparation {
        let mut disques = SansReveil::default();
        self.reparer_selon(|chemin| match disques.repond(chemin) {
            true => Acces::Repond,
            false if est_sur_un_partage(chemin) => Acces::Partage,
            false => Acces::Muet,
        })
    }

    pub(super) fn reparer_selon(&self, acces: impl FnMut(&Path) -> Acces) -> Reparation {
        self.reparer_le(aujourd_hui(), acces)
    }

    pub(super) fn reparer_le(
        &self,
        aujourd_hui: u32,
        mut acces: impl FnMut(&Path) -> Acces,
    ) -> Reparation {
        let anciens = self.contenu().anciens.clone();
        let mut fait = Reparation::default();
        let mut gardes = Vec::new();
        let mut en_route = Vec::new();
        for mut element in anciens {
            let Some(chemins) = element.chemins() else {
                continue;
            };
            // L'horloge du PC a pu avancer, puis revenir.
            let jour = element.jour.map_or(aujourd_hui, |j| j.min(aujourd_hui));
            element.jour = Some(jour);
            if let Some(nom) = element.deja_retrouve(&chemins) {
                fait.retrouver(&chemins, nom);
                gardes.push(element);
                continue;
            }
            let [_, ici, _] = &chemins;
            match acces(ici) {
                Acces::Partage => gardes.push(fait.garder(element, &chemins, Raison::Partage)),
                Acces::Repond if trace(ici).is_some() => en_route.push((element, chemins)),
                // Renommé ou supprimé depuis. Sans son dossier, c'est peut-être un autre disque sous la même lettre.
                Acces::Repond if ici.parent().is_some_and(|d| fs::read_dir(d).is_ok()) => {}
                Acces::Repond | Acces::Muet => {
                    fait.tus += 1;
                    gardes.push(element);
                }
            }
        }
        // Un nom rendu peut en libérer un autre, quand deux lots se suivaient.
        loop {
            let avant = en_route.len();
            let restent = fait.ranger(en_route, &mut gardes);
            if restent.is_empty() || restent.len() == avant {
                for (element, chemins, raison) in restent {
                    gardes.push(fait.garder(element, &chemins, raison));
                }
                break;
            }
            en_route = restent.into_iter().map(|(e, c, _)| (e, c)).collect();
        }
        gardes.retain(|e| {
            let age = aujourd_hui - e.jour.unwrap_or(aujourd_hui);
            e.retrouve.is_some() || age <= JOURS_GARDES
        });
        let mut contenu = self.contenu();
        // Un lot en a peut-être repris pendant ce temps : `finir` les a oubliés.
        let encore: HashSet<PathBuf> = (contenu.anciens.iter())
            .map(|e| PathBuf::from(&e.provisoire))
            .collect();
        gardes.retain(|e| encore.contains(&PathBuf::from(&e.provisoire)));
        if contenu.anciens != gardes {
            contenu.anciens = gardes;
            self.ecrire(&contenu);
        }
        fait
    }

    /// Ce que [`reparer`](Self::reparer) a rendu est arrivé : les pages ont suivi, et l'utilisateur a l'avis sous les yeux.
    pub fn remis(&self) {
        let mut contenu = self.contenu();
        let avant = contenu.anciens.clone();
        contenu.anciens.retain(|e| e.retrouve.is_none());
        for element in &mut contenu.anciens {
            element.dit = element.a_dire.take().or(element.dit);
        }
        if contenu.anciens != avant {
            self.ecrire(&contenu);
        }
    }
}

impl Reparation {
    /// Renomme ce qui peut l'être, et le met dans `retrouves` ; rend le reste.
    fn ranger(
        &mut self,
        en_route: Vec<(EnRoute, [PathBuf; 3])>,
        retrouves: &mut Vec<EnRoute>,
    ) -> Vec<(EnRoute, [PathBuf; 3], Raison)> {
        let paires = en_route.iter().map(|(_, [o, _, v])| (o.clone(), v.clone()));
        let paires: Vec<Paire> = paires.collect();
        // Un nom provisoire n'est pas un nom à rendre.
        let pris = |chemin: &Path| est_une_etape(chemin) || trace(chemin).is_some();
        let places = places(&paires, false, pris);
        let mut restent = Vec::new();
        for ((mut element, chemins), place) in en_route.into_iter().zip(places) {
            let [origine, ici, voulu] = &chemins;
            let nom = match place {
                Place::Ancien => origine,
                Place::Voulu => voulu,
                Place::Ici => {
                    restent.push((element, chemins, Raison::Pris));
                    continue;
                }
            };
            if let Err(e) = renommer_sans_ecraser(ici, nom) {
                let raison = match e.kind() {
                    io::ErrorKind::AlreadyExists => Raison::Pris,
                    _ => Raison::Refuse,
                };
                restent.push((element, chemins, raison));
                continue;
            }
            element.retrouve = Some(nom.as_path().into());
            retrouves.push(element);
            self.retrouver(&chemins, nom.clone());
        }
        restent
    }

    fn retrouver(&mut self, chemins: &[PathBuf; 3], nom: PathBuf) {
        self.deplaces.push((chemins[1].clone(), nom.clone()));
        let connu = nom_a_dire(chemins);
        if nom == connu {
            self.rendus += 1;
        } else {
            self.avances.push((connu.to_owned(), nom));
        }
    }

    /// `element` garde son nom provisoire : cela ne se redit que si la raison change.
    fn garder(&mut self, mut element: EnRoute, chemins: &[PathBuf; 3], raison: Raison) -> EnRoute {
        if element.dit == Some(raison) {
            self.tus += 1;
            return element;
        }
        let a_dire = match raison {
            Raison::Partage => &mut self.partages,
            Raison::Pris | Raison::Refuse => &mut self.restes,
        };
        a_dire.push((nom_a_dire(chemins).to_owned(), chemins[1].clone()));
        element.a_dire = Some(raison);
        element
    }
}

/// Un autre programme tient le fichier, ou l'efface.
fn est_tenu(e: &io::Error) -> bool {
    /// `ERROR_SHARING_VIOLATION` et `ERROR_LOCK_VIOLATION`, que Rust ne classe pas.
    const TENU: [i32; 2] = [32, 33];
    e.kind() == io::ErrorKind::PermissionDenied
        || e.raw_os_error().is_some_and(|code| TENU.contains(&code))
}

/// Ce que `fichier` retient ; abîmé, il est mis de côté.
fn lire_les_anciens(fichier: &Path) -> io::Result<Vec<EnRoute>> {
    let Some(lu) = lire_octets(fichier)? else {
        return Ok(Vec::new());
    };
    if let Ok(anciens) = serde_json::from_slice(&lu) {
        return Ok(anciens);
    }
    mettre_de_cote(fichier)?;
    fs::remove_file(fichier)?;
    signaler("Le fichier des renommages en lot est abîmé : il est mis de côté");
    Ok(Vec::new())
}

/// D'après son seul chemin : le partage n'est pas interrogé.
fn est_sur_un_partage(chemin: &Path) -> bool {
    match chemin.components().next() {
        Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..)) =>
        {
            true
        }
        _ => lettre_du_chemin(chemin).and_then(genre_du_lecteur) == Some(GenreDisque::Reseau),
    }
}

/// `std::fs::rename` remplacerait un fichier déjà là.
fn renommer_sans_ecraser(de: &Path, vers: &Path) -> io::Result<()> {
    renommer(de, vers, MOVE_FILE_FLAGS(0))
}

fn renommer(de: &Path, vers: &Path, drapeaux: MOVE_FILE_FLAGS) -> io::Result<()> {
    let (de, vers) = (HSTRING::from(de), HSTRING::from(vers));
    // SAFETY: deux chaînes terminées par 0, valides pendant l'appel.
    unsafe { MoveFileExW(&de, &vers, drapeaux) }.map_err(erreur_io)
}
