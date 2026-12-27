//! Le seul endroit qui écrit ce qu'une archive contient (R1703).

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime};

use recif_core::apercu::Jeton;
use recif_core::chemin::CleDeChemin;
use recif_core::extraction::{Bornes, Compte, est_un_nom, juger, morceaux, volumes};
use recif_core::noms::Distincts;

use super::EchecDExtraction;
use super::extraire::{Entete, Genre, Puits, copier};

/// Où Windows note qu'un fichier vient d'Internet.
const FLUX_D_INTERNET: &str = ":Zone.Identifier";
/// Cette note, au plus.
const MARQUE_MAX: u64 = 64 << 10;
/// Un antivirus tient un moment ce qui vient de s'écrire : deux secondes.
const ESSAIS: usize = 40;
const ENTRE_DEUX_ESSAIS: Duration = Duration::from_millis(50);
/// Les octets de noms gardés pour retrouver le modèle d'une copie, au plus.
const MODELES_MAX: u64 = 32 << 20;

/// Où en est une extraction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Avance {
    pub fichiers: u64,
    pub octets: u64,
    /// Le total que l'archive annonce, quand son format le dit : il peut mentir.
    pub annonces: Option<u64>,
}

/// Ce qu'une extraction a laissé dans son dossier provisoire.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extrait {
    /// Les noms des éléments de premier niveau, dans l'ordre de l'archive.
    pub racines: Vec<String>,
    pub fichiers: u64,
    pub octets: u64,
    /// Les liens symboliques, jonctions et fichiers spéciaux laissés de côté (R1708).
    pub liens_sautes: u64,
    /// Les fichiers que l'archive ne donne que comme copies d'un autre, introuvable dans ce qu'elle a déjà donné, ou qui ne
    /// s'ouvre plus.
    pub copies_manquantes: u64,
    /// Les éléments créés sous un autre nom que celui de l'archive (R1709).
    pub noms_corriges: u64,
    /// Les fichiers qui n'ont pas pu recevoir la marque « vient d'Internet » de l'archive.
    pub marques_perdues: u64,
    /// L'archive s'arrête sans sa marque de fin : la fin manque peut-être.
    pub fin_incertaine: bool,
}

/// Range les entrées sous le provisoire : chaque chemin jugé, chaque octet compté avant d'être écrit. Rien ne s'écrase ni ne
/// se traverse : tout élément est neuf, et le dossier qui le reçoit est un vrai dossier.
pub struct Ecrivain<'a> {
    compte: Compte,
    jeton: Jeton,
    avancee: &'a mut dyn FnMut(Avance),
    avance: Avance,
    /// Le provisoire, puis les dossiers créés dedans.
    dossiers: Vec<Dossier>,
    fichier: Option<EnCours>,
    modeles: Modeles,
    /// Un modèle est resté tenu : les suivants n'attendent plus.
    modele_tenu: bool,
    /// La marque « vient d'Internet » de l'archive, à recopier (R1711).
    marque: Option<Vec<u8>>,
    extrait: Extrait,
}

/// Son chemin se refait à la demande : gardé entier pour chacun, il remplirait la mémoire.
struct Dossier {
    parent: Option<usize>,
    /// Son nom dans `parent` ; pour le provisoire, son chemin entier.
    nom: OsString,
    noms: Distincts,
    /// Ses sous-dossiers par leur nom dans l'archive, une fois corrigé : leur rang dans [`Ecrivain::dossiers`].
    enfants: HashMap<CleDeChemin, usize>,
}

impl Dossier {
    fn new(parent: Option<usize>, nom: OsString) -> Self {
        Self {
            parent,
            nom,
            noms: Distincts::default(),
            enfants: HashMap::new(),
        }
    }
}

/// Les fichiers déjà extraits, par leur chemin dans l'archive. Une copie n'a de contenu que par ici : aucun chemin écrit dans
/// l'archive ne s'ouvre jamais.
struct Modeles {
    /// Le rang de leur dossier, et leur nom sur le disque.
    ou: HashMap<String, (usize, OsString)>,
    /// Les octets de noms qui se gardent encore. Au-delà, une copie manque ; l'extraction continue.
    place: u64,
}

impl Default for Modeles {
    fn default() -> Self {
        Self {
            ou: HashMap::new(),
            place: MODELES_MAX,
        }
    }
}

impl Modeles {
    /// Casse comprise : une archive peut avoir « a » et « A ».
    fn cle(nom: &str) -> String {
        morceaux(nom).collect::<Vec<_>>().join("/")
    }

    fn retenir(&mut self, nom: &str, dossier: usize, pose: &OsStr) {
        let cle = Self::cle(nom);
        let reste = self.place.checked_sub((cle.len() + pose.len()) as u64);
        if let Some(reste) = reste {
            self.place = reste;
            self.ou.insert(cle, (dossier, pose.to_owned()));
        } else {
            // Un autre du même nom, plus ancien, n'est pas le bon.
            self.ou.remove(&cle);
        }
    }
}

struct EnCours {
    fichier: File,
    modifie: Option<SystemTime>,
}

impl<'a> Ecrivain<'a> {
    /// `provisoire` existe et il est vide.
    pub fn new(
        source: &Path,
        provisoire: &Path,
        bornes: &Bornes,
        jeton: &Jeton,
        avancee: &'a mut dyn FnMut(Avance),
    ) -> Result<Self, EchecDExtraction> {
        let en_lisant = |e| EchecDExtraction::en_lisant(&e);
        let (taille, marque) = self::source(source).map_err(en_lisant)?;
        let en_ecrivant = |e| EchecDExtraction::en_ecrivant(&e);
        let provisoire = std::path::absolute(provisoire).map_err(en_ecrivant)?;
        vrai_dossier(&provisoire)?;
        if fs::read_dir(&provisoire)
            .map_err(en_ecrivant)?
            .next()
            .is_some()
        {
            return Err(EchecDExtraction::Disque(io::ErrorKind::DirectoryNotEmpty));
        }
        Ok(Self {
            compte: Compte::new(bornes, taille),
            jeton: jeton.clone(),
            avancee,
            avance: Avance::default(),
            dossiers: vec![Dossier::new(None, provisoire.into_os_string())],
            fichier: None,
            modeles: Modeles::default(),
            modele_tenu: false,
            marque,
            extrait: Extrait::default(),
        })
    }

    /// À appeler quand la lecture de l'archive a réussi.
    pub fn finir(mut self) -> Result<Extrait, EchecDExtraction> {
        self.fermer();
        self.verifier_le_jeton()?;
        Ok(Extrait {
            fichiers: self.avance.fichiers,
            octets: self.avance.octets,
            ..self.extrait
        })
    }

    fn verifier_le_jeton(&self) -> Result<(), EchecDExtraction> {
        if self.jeton.perime() {
            return Err(EchecDExtraction::Arrete);
        }
        Ok(())
    }

    /// Finit le fichier en cours.
    fn fermer(&mut self) {
        let Some(EnCours { fichier, modifie }) = self.fichier.take() else {
            return;
        };
        if let Some(date) = modifie {
            // Une date que ce disque refuse ne fait pas perdre le fichier.
            let _ = fichier.set_modified(date);
        }
        self.avance.fichiers += 1;
        (self.avancee)(self.avance);
    }

    /// Le rang du dossier `nom` de `parent`, créé s'il est nouveau. Deux dossiers de l'archive dont les noms n'en font qu'un pour
    /// Windows se réunissent.
    fn dossier(
        &mut self,
        parent: usize,
        nom: &OsStr,
        d_origine: &str,
    ) -> Result<usize, EchecDExtraction> {
        let cle = CleDeChemin::de(nom);
        if let Some(&rang) = self.dossiers[parent].enfants.get(&cle) {
            return Ok(rang);
        }
        let (chemin, ()) = self.creer(parent, nom, d_origine, true, |c| fs::create_dir(c))?;
        let cree = chemin.file_name().unwrap_or_default();
        self.compte.garder(poids(cree) + poids(nom))?;
        (self.dossiers).push(Dossier::new(Some(parent), cree.to_owned()));
        let rang = self.dossiers.len() - 1;
        self.dossiers[parent].enfants.insert(cle, rang);
        Ok(rang)
    }

    /// Le fichier que l'archive appelle `de`, écrit par cette extraction : un vrai fichier, dans un vrai dossier. `None` s'il
    /// n'est pas là, ou ne s'ouvre pas : un antivirus a pu le prendre depuis.
    fn rouvrir(&mut self, de: &str) -> Result<Option<File>, EchecDExtraction> {
        let Some((dossier, nom)) = self.modeles.ou.get(&Modeles::cle(de)) else {
            return Ok(None);
        };
        let dossier = self.chemin(*dossier);
        vrai_dossier(&dossier)?;
        let chemin = dossier.join(nom);
        let ouvrir = || {
            let vu = fs::symlink_metadata(&chemin)?;
            Ok((vu.is_file(), File::open(&chemin)?))
        };
        let ouvert = insister(ouvrir, &mut patience(&self.jeton, self.modele_tenu));
        self.verifier_le_jeton()?;
        match ouvert {
            Ok((true, modele)) => Ok(Some(modele)),
            Ok((false, _)) => Err(EchecDExtraction::Disque(io::ErrorKind::InvalidInput)),
            Err(e) => {
                self.modele_tenu |= est_tenu(&e);
                Ok(None)
            }
        }
    }

    /// Recopie sur `chemin` la marque « vient d'Internet » de l'archive (R1711). Refusée, elle se compte et l'extraction continue.
    fn marquer(&mut self, chemin: &Path) -> Result<(), EchecDExtraction> {
        let Some(marque) = &self.marque else {
            return Ok(());
        };
        self.compte.ecrire(marque.len() as u64)?;
        // Un disque qui les refuse toutes ne fait attendre qu'une fois.
        let mut attendre = patience(&self.jeton, self.extrait.marques_perdues > 0);
        let ecrite = ecrire_la_marque(chemin, marque, &mut attendre);
        if let Err(e) = ecrite {
            if let plein @ EchecDExtraction::Plein = EchecDExtraction::en_ecrivant(&e) {
                return Err(plein);
            }
            self.extrait.marques_perdues += 1;
        }
        self.verifier_le_jeton()
    }

    fn chemin(&self, rang: usize) -> PathBuf {
        let dossier = |&rang: &usize| self.dossiers[rang].parent;
        let mut noms: Vec<usize> = std::iter::successors(Some(rang), dossier).collect();
        noms.reverse();
        noms.iter().map(|&rang| &self.dossiers[rang].nom).collect()
    }

    /// Crée un élément de `parent` par `creer`, qui échoue si son nom existe : il prend alors le numéro suivant.
    fn creer<T>(
        &mut self,
        parent: usize,
        nom: &OsStr,
        d_origine: &str,
        est_dossier: bool,
        creer: impl Fn(&Path) -> io::Result<T>,
    ) -> Result<(PathBuf, T), EchecDExtraction> {
        let dossier = self.chemin(parent);
        vrai_dossier(&dossier)?;
        loop {
            let essaye = self.dossiers[parent].noms.nommer(nom, est_dossier);
            // Le nom pris ; numéroté, il a aussi son compteur.
            let gardes = if essaye == nom { 1 } else { 2 };
            self.compte.garder(gardes * poids(&essaye))?;
            let chemin = dossier.join(&essaye);
            if !est_un_nom(&essaye) || chemin.parent() != Some(&dossier) {
                return Err(EchecDExtraction::Hostile);
            }
            match creer(&chemin) {
                Ok(cree) => {
                    self.extrait.noms_corriges += u64::from(essaye != d_origine);
                    if parent == 0 {
                        self.compte.garder(poids(&essaye))?;
                        let racine = essaye.to_string_lossy().into_owned();
                        self.extrait.racines.push(racine);
                    }
                    return Ok((chemin, cree));
                }
                // Le nom court d'un autre (« PROGRA~1 »), ou une casse que Windows confond et pas nous.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(EchecDExtraction::en_ecrivant(&e)),
            }
        }
    }
}

impl Puits for Ecrivain<'_> {
    fn annoncer(&mut self, octets: u64) {
        self.avance.annonces = Some(octets);
    }

    fn entree(&mut self, entete: &Entete) -> Result<(), EchecDExtraction> {
        self.fermer();
        self.verifier_le_jeton()?;
        self.compte.entree()?;
        let est_dossier = entete.genre == Genre::Dossier;
        // Un lien se juge aussi : un chemin qui sort refuse l'archive, quoi qu'il nomme.
        let chemin = juger(&entete.nom, est_dossier)?;
        if entete.genre == Genre::Lien {
            self.extrait.liens_sautes += 1;
            return Ok(());
        }
        let modele = match &entete.genre {
            Genre::Copie { de } => {
                let modele = self.rouvrir(de)?;
                if modele.is_none() {
                    self.extrait.copies_manquantes += 1;
                    return Ok(());
                }
                modele
            }
            _ => None,
        };

        // Autant de noms que de composants, sauf un fichier sans nom, qui en reçoit un.
        let d_origine = morceaux(&entete.nom).chain([""]);
        let mut noms: Vec<(&OsStr, &str)> = chemin.iter().zip(d_origine).collect();
        let fichier = if est_dossier { None } else { noms.pop() };
        let mut parent = 0;
        let derniers = noms.len();
        for (i, (nom, d_origine)) in noms.into_iter().enumerate() {
            let avant = self.dossiers.len();
            parent = self.dossier(parent, nom, d_origine)?;
            // Un dossier que l'archive ne déclare pas compte aussi : un seul nom peut en créer des dizaines.
            let declare = est_dossier && i + 1 == derniers;
            if self.dossiers.len() > avant && !declare {
                self.compte.entree()?;
            }
        }
        let Some((nom, d_origine)) = fichier else {
            return Ok(());
        };
        let (chemin, fichier) =
            self.creer(parent, nom, d_origine, false, |c| File::create_new(c))?;
        // Avant la date, que cette écriture change.
        self.marquer(&chemin)?;
        let pose = chemin.file_name().unwrap_or_default();
        self.modeles.retenir(&entete.nom, parent, pose);
        self.fichier = Some(EnCours {
            fichier,
            modifie: entete.modifie,
        });
        if let Some(mut modele) = modele {
            copier(&mut modele, self)?;
            // Ce que l'archive donnerait en plus n'est pas à elle.
            self.fermer();
        }
        Ok(())
    }

    /// Ceux d'un dossier ou d'un lien se jettent.
    fn octets(&mut self, octets: &[u8]) -> Result<(), EchecDExtraction> {
        let nombre = octets.len() as u64;
        let Some(en_cours) = &mut self.fichier else {
            return self.jeter(nombre);
        };
        if self.jeton.perime() {
            return Err(EchecDExtraction::Arrete);
        }
        self.compte.ecrire(nombre)?;
        (en_cours.fichier.write_all(octets)).map_err(|e| EchecDExtraction::en_ecrivant(&e))?;
        self.avance.octets += nombre;
        (self.avancee)(self.avance);
        Ok(())
    }

    fn jeter(&mut self, octets: u64) -> Result<(), EchecDExtraction> {
        self.verifier_le_jeton()?;
        Ok(self.compte.jeter(octets)?)
    }

    fn fin_incertaine(&mut self) {
        self.extrait.fin_incertaine = true;
    }
}

/// Ce qu'un nom gardé prend, au plus : une clé le garde en UTF-16.
fn poids(nom: &OsStr) -> u64 {
    2 * nom.len() as u64
}

/// Un dossier qui n'est ni un lien ni une jonction (un dossier OneDrive en est un vrai).
fn vrai_dossier(chemin: &Path) -> Result<(), EchecDExtraction> {
    let lu = fs::symlink_metadata(chemin).map_err(|e| EchecDExtraction::en_ecrivant(&e))?;
    if lu.is_dir() {
        return Ok(());
    }
    Err(EchecDExtraction::Disque(io::ErrorKind::NotADirectory))
}

fn avec_flux(chemin: &Path) -> OsString {
    let mut chemin = chemin.as_os_str().to_owned();
    chemin.push(FLUX_D_INTERNET);
    chemin
}

/// La taille de l'archive `source`, et sa marque. Découpée, tous ses volumes comptent, et une seule marque vaut pour tous.
fn source(source: &Path) -> io::Result<(u64, Option<Vec<u8>>)> {
    let mut taille = fs::metadata(source)?.len();
    let mut marque = lire_la_marque(source)?;
    let mut debut = Vec::new();
    (File::open(source)?.take(volumes::DEBUT as u64)).read_to_end(&mut debut)?;
    if volumes::est_entiere(&debut) {
        return Ok((taille, marque));
    }
    let mut volume = volumes::suivant(source);
    // Le premier qui manque finit la série, comme pour UnRAR.
    while let Some(chemin) = volume {
        let Ok(vu) = fs::metadata(&chemin) else {
            break;
        };
        taille = taille.saturating_add(vu.len());
        if marque.is_none() {
            marque = lire_la_marque(&chemin)?;
        }
        volume = volumes::suivant(&chemin);
    }
    Ok((taille, marque))
}

/// Écrit `marque` sur `chemin`, qu'un antivirus peut tenir : tant qu'il le tient, `attendre` fait patienter, ou renonce en
/// rendant faux. Un disque sans flux n'en garde pas, et ce n'est pas un échec.
fn ecrire_la_marque(
    chemin: &Path,
    marque: &[u8],
    attendre: &mut dyn FnMut() -> bool,
) -> io::Result<()> {
    match insister(|| fs::write(avec_flux(chemin), marque), attendre) {
        Err(e) if sans_marque(&e) => Ok(()),
        ecrite => ecrite,
    }
}

/// Refait `acte` tant qu'un autre programme tient le fichier et qu'`attendre` le veut.
fn insister<T>(
    mut acte: impl FnMut() -> io::Result<T>,
    attendre: &mut dyn FnMut() -> bool,
) -> io::Result<T> {
    loop {
        match acte() {
            Err(e) if est_tenu(&e) && attendre() => {}
            fait => return fait,
        }
    }
}

/// De quoi attendre [`ESSAIS`] fois au plus, ou aucune si c'est `deja` peine perdue, tant que `jeton` vaut.
fn patience(jeton: &Jeton, deja: bool) -> impl FnMut() -> bool {
    let mut restent = if deja { 1 } else { ESSAIS };
    move || {
        restent -= 1;
        let encore = restent > 0 && !jeton.perime();
        if encore {
            thread::sleep(ENTRE_DEUX_ESSAIS);
        }
        encore
    }
}

/// Un autre programme tient ce fichier.
fn est_tenu(e: &io::Error) -> bool {
    /// `ERROR_SHARING_VIOLATION`, que Rust ne classe pas.
    const TENU: i32 = 32;
    e.kind() == io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(TENU)
}

/// `None` si l'archive n'en a pas, ou si son disque ne peut pas en garder. Illisible, elle ne passe pas pour absente : l'extraction
/// ôterait en silence l'avertissement de Windows.
fn lire_la_marque(source: &Path) -> io::Result<Option<Vec<u8>>> {
    let flux = match File::open(avec_flux(source)) {
        Ok(flux) => flux,
        Err(e) if sans_marque(&e) => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut marque = Vec::new();
    flux.take(MARQUE_MAX).read_to_end(&mut marque)?;
    Ok(Some(marque))
}

/// Cette erreur dit que le flux n'existe pas, ou qu'il ne peut pas exister : FAT ne comprend pas le « : », un disque virtuel ou un
/// partage sans flux refuse le chemin ou l'opération.
fn sans_marque(e: &io::Error) -> bool {
    /// `ERROR_INVALID_FUNCTION` et `ERROR_NOT_SUPPORTED`, que Rust ne classe pas toujours.
    const SANS_FONCTION: [i32; 2] = [1, 50];
    matches!(
        e.kind(),
        io::ErrorKind::NotFound
            | io::ErrorKind::InvalidFilename
            | io::ErrorKind::InvalidInput
            | io::ErrorKind::Unsupported
    ) || (e.raw_os_error()).is_some_and(|code| SANS_FONCTION.contains(&code))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La marque d'un volume vaut pour tous, et leurs tailles s'ajoutent.
    #[test]
    fn les_volumes_comptent_tous() {
        let dossier = tempfile::tempdir().unwrap();
        // Le début d'un RAR 5 qui se dit un volume, ou entier.
        let debut = |volume: u8| {
            [
                b"Rar!\x1a\x07\x01\0".as_slice(),
                &[0; 4],
                &[3, 1, 0, volume],
            ]
            .concat()
        };
        let ecrire = |nom: &str, octets: &[u8]| {
            let chemin = dossier.path().join(nom);
            fs::write(&chemin, octets).unwrap();
            chemin
        };
        let premier = ecrire("x.part1.rar", &debut(1));
        let taille = debut(1).len() as u64;
        assert_eq!(source(&premier).unwrap(), (taille, None));
        fs::write(avec_flux(&ecrire("x.part2.rar", &[0; 100])), "internet").unwrap();
        fs::write(avec_flux(&ecrire("x.part3.rar", &[0; 10])), "autre").unwrap();
        ecrire("x.part5.rar", &[0; 1000]);
        let marque = Some(b"internet".to_vec());
        assert_eq!(source(&premier).unwrap(), (taille + 110, marque));

        // Entière, elle n'a pas de suite, quel que soit son nom.
        let entiere = ecrire("x.part1.rar", &debut(0));
        assert_eq!(source(&entiere).unwrap(), (taille, None));
    }

    /// Un antivirus tient le fichier qui vient de naître.
    #[test]
    fn une_marque_attend_que_le_fichier_se_libere() {
        use std::os::windows::fs::OpenOptionsExt;
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("a.txt");
        fs::write(&chemin, "a").unwrap();
        let tenir = || {
            let mut acces = fs::OpenOptions::new();
            acces.write(true).create(true).share_mode(0);
            acces.open(avec_flux(&chemin)).unwrap()
        };
        let mut tenu = Some(tenir());
        let mut tours = 0;
        let ecrite = ecrire_la_marque(&chemin, b"internet", &mut || {
            tours += 1;
            if tours == 3 {
                tenu = None;
            }
            true
        });
        assert!(ecrite.is_ok());
        assert_eq!(
            (tours, fs::read(avec_flux(&chemin)).unwrap()),
            (3, b"internet".to_vec())
        );

        // Jamais libéré, il se dit.
        let _tenu = tenir();
        assert!(ecrire_la_marque(&chemin, b"internet", &mut || false).is_err());
    }

    #[test]
    fn un_disque_sans_flux_n_a_pas_de_marque() {
        let code = |code| sans_marque(&io::Error::from_raw_os_error(code));
        // Introuvables, nom invalide, paramètre, fonctions absentes.
        for absente in [2, 3, 123, 87, 1, 50, 120] {
            assert!(code(absente), "{absente}");
        }
        // Accès refusé, fichier tenu, lecture ratée, réseau perdu.
        for illisible in [5, 32, 30, 1117, 64] {
            assert!(!code(illisible), "{illisible}");
        }
    }
}
