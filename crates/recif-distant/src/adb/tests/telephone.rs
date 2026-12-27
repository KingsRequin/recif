//! Un faux serveur adb et son téléphone : un arbre en mémoire, qui répond comme `adbd` dans le tour même où on lui écrit,
//! et note chaque service demandé.

pub mod ecriture;

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use recif_core::apercu::Jeton;
use recif_core::distant::Panne;
use recif_core::distant::adb::SE_PRESENTER;

use super::super::poste::Poste;
use super::super::prise::Cable;
use super::GARDE_FOU;
use ecriture::{Ecriture, Envoi};

pub const SERIE: &str = "ESSAI (2)._adb-tls-connect._tcp";

#[derive(Clone)]
pub enum Contenu {
    Dossier,
    /// Un dossier que ce compte ne lit pas.
    Ferme,
    /// Un dossier vide, dont le volume ne donne ni `.` ni `..`.
    SansPoints,
    Fichier(Vec<u8>),
    /// Un fichier qui dit cette taille, et n'en a que ce contenu.
    Dit(u64, Vec<u8>),
    /// Un fichier que ce compte ne lit pas.
    Secret,
    /// Vers un chemin entier.
    Lien(&'static str),
    Tube,
    /// La liste le nomme, sans rien savoir en dire.
    SansEtat,
}

pub struct Etat {
    pub arbre: BTreeMap<Vec<u8>, Contenu>,
    pub ecriture: Ecriture,
    /// Faux : personne n'écoute.
    pub ecoute: bool,
    pub version: &'static str,
    /// Ce que répond `host:devices-l`.
    pub appareils: String,
    /// Ce qu'il répondra une fois démarré.
    pub apres_le_demarrage: Vec<String>,
    pub fonctions: &'static str,
    /// Ce que répond chaque téléphone quand il se présente ; les autres disent [`Self::nom`].
    pub presentations: BTreeMap<&'static str, String>,
    pub nom: &'static str,
    /// Ce que répond `host:track-devices-proto-text` ; vide, le serveur ne connaît pas ce service.
    pub liaisons: &'static str,
    /// Répond à la place d'une demande dans `sync:`.
    pub mensonge: Option<Vec<u8>>,
    /// Combien d'octets partent encore avant que tout se coupe.
    pub avant_la_coupure: usize,
    pub envoyes: usize,
    pub demarrages: usize,
    /// Récif l'a démarré, et n'a pas fini d'attendre ses téléphones.
    pub tout_neuf: bool,
    /// Celle que Récif donne à ses prises.
    pub patience: Duration,
    /// Périme ce jeton pendant le démarrage.
    pub arreter_au_demarrage: Option<Arc<AtomicU64>>,
    /// Chaque service demandé, puis chaque geste de `sync:`.
    pub services: Vec<String>,
    pub gestes: Vec<[u8; 4]>,
}

fn nombre(n: u32) -> [u8; 4] {
    n.to_le_bytes()
}

/// Un état, après sa marque : le mode, la taille, le volume, le compte et le groupe, la date.
fn etat_de(mode: u32, taille: u64, volume: u64, siens: (u32, u32), modifie: i64) -> Vec<u8> {
    let milieu = [mode, 1, siens.0, siens.1].map(nombre).concat();
    let dates = [1, modifie, 3].map(i64::to_le_bytes).concat();
    [
        &nombre(0)[..],
        &volume.to_le_bytes(),
        &2_u64.to_le_bytes(),
        &milieu,
        &taille.to_le_bytes(),
        &dates,
    ]
    .concat()
}

pub fn etat(erreur: u32, mode: u32, taille: u64) -> Vec<u8> {
    let dit = etat_de(mode, taille, 0, (1000, 100), 5_000_000_000);
    [&nombre(erreur)[..], &dit[4..]].concat()
}

/// Un élément d'une liste.
pub fn element(nom: &[u8], etat: &[u8]) -> Vec<u8> {
    [&b"DNT2"[..], etat, &nombre(nom.len() as u32), nom].concat()
}

pub fn fin_de_liste() -> Vec<u8> {
    [&b"DONE"[..], &[0; 72]].concat()
}

fn refus(phrase: &str) -> Vec<u8> {
    [
        &b"FAIL"[..],
        &nombre(phrase.len() as u32),
        phrase.as_bytes(),
    ]
    .concat()
}

fn texte(texte: &str) -> Vec<u8> {
    format!("OKAY{:04x}{texte}", texte.len()).into_bytes()
}

impl Etat {
    /// Le vrai chemin, les liens du milieu suivis ; le dernier aussi, si `dernier`.
    fn situer(&self, chemin: &[u8], dernier: bool) -> Result<Vec<u8>, u32> {
        let mut ici = chemin.to_vec();
        for _ in 0..40 {
            let fins = (1..ici.len()).filter(|&i| ici[i] == b'/');
            let fins = fins.chain(dernier.then_some(ici.len()));
            let mut liens = fins.filter_map(|fin| match self.arbre.get(&ici[..fin]) {
                Some(Contenu::Lien(cible)) => Some((fin, cible)),
                _ => None,
            });
            let Some((fin, cible)) = liens.next() else {
                return self.arbre.contains_key(&ici).then_some(ici).ok_or(2);
            };
            ici = [cible.as_bytes(), &ici[fin..]].concat();
        }
        Err(40)
    }

    fn suivre(&self, chemin: &[u8]) -> Result<Vec<u8>, u32> {
        self.situer(chemin, true)
    }

    fn dire(&self, chemin: &[u8]) -> Vec<u8> {
        let (mode, taille) = match self.arbre.get(chemin) {
            None => return etat(2, 0, 0),
            Some(Contenu::SansEtat) => return etat(13, 0, 0),
            Some(Contenu::Dossier | Contenu::Ferme | Contenu::SansPoints) => (0o040_771, 3452),
            Some(Contenu::Fichier(octets)) => (0o100_660, octets.len() as u64),
            Some(Contenu::Dit(taille, _)) => (0o100_660, *taille),
            Some(Contenu::Secret) => (0o100_600, 5),
            Some(Contenu::Lien(cible)) => (0o120_777, cible.len() as u64),
            Some(Contenu::Tube) => (0o010_600, 0),
        };
        self.etat_complet(chemin, mode, taille)
    }

    /// Une liste ne dit jamais qu'elle a échoué : elle est vide.
    fn lister(&self, chemin: &[u8]) -> Vec<u8> {
        let mut liste = Vec::new();
        if let Ok(la) = self.suivre(chemin)
            && matches!(self.arbre[&la], Contenu::Dossier)
        {
            for point in [&b"."[..], b".."] {
                liste.extend(element(point, &etat(0, 0o040_771, 3452)));
            }
            let prefixe = [&la[..], b"/"].concat();
            for chemin in self.arbre.keys() {
                if let Some(nom) = chemin.strip_prefix(&prefixe[..])
                    && !nom.contains(&b'/')
                {
                    liste.extend(element(nom, &self.dire(chemin)));
                }
            }
        }
        liste.extend(fin_de_liste());
        liste
    }

    /// La réponse, et si le téléphone ferme ensuite, comme après tout refus.
    fn lire(&self, chemin: &[u8]) -> (Vec<u8>, bool) {
        let octets = match self.suivre(chemin).map(|la| &self.arbre[&la]) {
            Err(_) => return (refus("open failed: No such file or directory"), true),
            Ok(Contenu::Ferme | Contenu::Secret) => {
                return (refus("open failed: Permission denied"), true);
            }
            Ok(Contenu::Fichier(octets) | Contenu::Dit(_, octets)) => octets,
            Ok(Contenu::Tube) => panic!("un tube ne s'ouvre jamais"),
            Ok(_) => return (refus("read failed: Is a directory"), true),
        };
        let mut reponse = Vec::new();
        for bloc in octets.chunks(64 << 10) {
            reponse.extend([&b"DATA"[..], &nombre(bloc.len() as u32), bloc].concat());
        }
        reponse.extend(b"DONE\0\0\0\0");
        (reponse, false)
    }
}

/// Le téléphone, à régler avant et à relire après.
#[derive(Clone)]
pub struct Telephone(Arc<Mutex<Etat>>);

impl Telephone {
    pub fn nouveau(arbre: impl IntoIterator<Item = (&'static str, Contenu)>) -> Self {
        let arbre = arbre.into_iter().map(|(c, n)| (c.as_bytes().to_vec(), n));
        Self(Arc::new(Mutex::new(Etat {
            arbre: arbre.collect(),
            ecriture: Ecriture::default(),
            ecoute: true,
            version: "0029",
            appareils: format!("{SERIE} device product:e model:Essai_9 device:e transport_id:1\n"),
            apres_le_demarrage: Vec::new(),
            fonctions: "shell_v2,cmd,stat_v2,ls_v2",
            presentations: BTreeMap::new(),
            nom: "Téléphone d'essai\n",
            liaisons: "",
            mensonge: None,
            avant_la_coupure: usize::MAX,
            envoyes: 0,
            demarrages: 0,
            tout_neuf: false,
            patience: GARDE_FOU,
            arreter_au_demarrage: None,
            services: Vec::new(),
            gestes: Vec::new(),
        })))
    }

    pub fn etat(&self) -> MutexGuard<'_, Etat> {
        self.0.lock().unwrap()
    }

    /// Combien de fois ce service a été demandé.
    pub fn compte(&self, service: &str) -> usize {
        let etat = self.etat();
        etat.services.iter().filter(|s| *s == service).count()
    }
}

impl Poste for Telephone {
    fn joindre(&self) -> Result<Option<Cable>, Panne> {
        if !self.etat().ecoute {
            return Ok(None);
        }
        let (vers, de) = channel();
        let bout = Bout {
            telephone: self.clone(),
            recu: Vec::new(),
            parle: Parle::Serveur,
            chez: String::new(),
            envoi: None,
            vers: Some(vers),
        };
        let sortie = Sortie {
            de,
            reste: Vec::new(),
        };
        Ok(Some(Cable {
            vers: Box::new(bout),
            de: Box::new(sortie),
            fermeture: Box::new(()),
        }))
    }

    fn demarrer(&self, _: &Jeton) -> Result<(), Panne> {
        let mut etat = self.etat();
        assert!(!etat.ecoute, "démarré alors qu'un serveur tourne");
        etat.demarrages += 1;
        etat.ecoute = true;
        etat.tout_neuf = true;
        if let Some(courante) = &etat.arreter_au_demarrage {
            courante.fetch_add(1, Ordering::Release);
        }
        Ok(())
    }

    fn est_tout_neuf(&self) -> bool {
        self.etat().tout_neuf
    }

    fn a_ses_telephones(&self) {
        self.etat().tout_neuf = false;
    }

    fn patience(&self) -> Duration {
        self.etat().patience
    }
}

/// Qui est au bout de cette connexion.
#[derive(Clone, Copy, PartialEq)]
enum Parle {
    Serveur,
    Telephone,
    Fichiers,
}

struct Bout {
    telephone: Telephone,
    recu: Vec<u8>,
    parle: Parle,
    /// Le téléphone au bout, s'il y en a un.
    chez: String,
    /// Le fichier qu'on lui envoie.
    envoi: Option<Envoi>,
    /// Lâché, la connexion se ferme.
    vers: Option<Sender<Vec<u8>>>,
}

impl Bout {
    fn envoyer(&mut self, mut octets: Vec<u8>, ferme: bool) {
        let mut etat = self.telephone.etat();
        let passent = octets.len().min(etat.avant_la_coupure);
        let coupe = passent < octets.len();
        etat.avant_la_coupure -= passent;
        etat.envoyes += passent;
        drop(etat);
        octets.truncate(passent);
        if let Some(vers) = &self.vers {
            let _ = vers.send(octets);
        }
        if ferme || coupe {
            self.vers = None;
        }
    }

    /// Répond à un service ; ce qui s'y demande encore est à `parle`.
    fn servir(&mut self, service: &str) {
        let mut etat = self.telephone.etat();
        etat.services.push(service.to_owned());
        let non = |phrase: &str| format!("FAIL{:04x}{phrase}", phrase.len()).into_bytes();
        // À qui il s'adresse, et pourquoi celui-là ne répond pas.
        let chez = service.strip_prefix("host:transport:");
        let fonctions = service.strip_prefix("host-serial:");
        let fonctions = fonctions.and_then(|reste| reste.strip_suffix(":features"));
        let absent = |serie: &str| {
            let mut lignes = etat.appareils.lines();
            let ligne = lignes.find_map(|l| l.strip_prefix(serie)?.strip_prefix(' '));
            match ligne.map(|ligne| ligne.trim_start().split(' ').next().unwrap()) {
                None => Some(format!("device '{serie}' not found")),
                Some("device") => None,
                Some("unauthorized") => Some(
                    "device unauthorized.\nThis adb server's $ADB_VENDOR_KEYS is not set".into(),
                ),
                Some(_) => Some("device offline".into()),
            }
        };
        let absent = chez.or(fonctions).and_then(absent);
        let (reponse, ferme) = match (self.parle, service) {
            (Parle::Serveur, "host:version") => (texte(etat.version), true),
            (Parle::Serveur, "host:devices-l") => {
                let dits = texte(&etat.appareils);
                if !etat.apres_le_demarrage.is_empty() {
                    etat.appareils = etat.apres_le_demarrage.remove(0);
                }
                (dits, true)
            }
            (Parle::Serveur, "host:track-devices-proto-text") => match etat.liaisons {
                "" => (non("unknown host service"), true),
                liaisons => (texte(liaisons), false),
            },
            (Parle::Serveur, _) if absent.is_some() => (non(&absent.unwrap()), true),
            (Parle::Serveur, _) if fonctions.is_some() => (texte(etat.fonctions), true),
            (Parle::Serveur, _) if chez.is_some() => {
                self.parle = Parle::Telephone;
                self.chez = chez.unwrap().to_owned();
                (b"OKAY".to_vec(), false)
            }
            (Parle::Telephone, "sync:") => {
                self.parle = Parle::Fichiers;
                (b"OKAY".to_vec(), false)
            }
            (Parle::Telephone, SE_PRESENTER) => {
                let sienne = etat.presentations.get(&self.chez[..]);
                let sienne = sienne.map_or(etat.nom, |p| p);
                ([b"OKAY", sienne.as_bytes()].concat(), true)
            }
            _ => panic!("un service que personne ne demande : {service}"),
        };
        drop(etat);
        self.envoyer(reponse, ferme);
    }

    fn lancer(&mut self, ligne: &[u8]) {
        let (reponse, perdue, muette) = self.telephone.etat().lancer(ligne);
        if perdue {
            self.vers = None;
        } else if !muette {
            self.envoyer(reponse, true);
        }
    }

    /// Une étape d'un envoi ; `None` s'il en manque.
    fn recevoir(&mut self, geste: [u8; 4], nombre: u32) -> Option<()> {
        let (demande, longueur) = match &geste {
            b"SEND" => (true, nombre),
            b"DATA" => (false, nombre),
            // Le nombre est la date.
            b"DONE" => (false, 0),
            _ => panic!("au milieu d'un envoi : {geste:?}"),
        };
        assert!(longueur <= if demande { 1024 } else { 64 << 10 });
        let octets = self.prendre(8, longueur as usize)?;
        let telephone = self.telephone.clone();
        let mut etat = telephone.etat();
        if geste != *b"DATA" {
            etat.gestes.push(geste);
        }
        let perdue = geste != *b"DATA" && etat.commencer(str::from_utf8(&geste).unwrap());
        let (reponse, ferme) = match self.envoi.take() {
            None => {
                let (envoi, reponse) = etat.recevoir(&octets);
                self.envoi = Some(envoi);
                (reponse, false)
            }
            Some(envoi) if geste == *b"DONE" => etat.finir(&envoi, nombre),
            Some(mut envoi) => {
                let reponse = etat.verser(&mut envoi, &octets);
                self.envoi = Some(envoi);
                (reponse, false)
            }
        };
        drop(etat);
        if perdue {
            self.vers = None;
        } else if !reponse.is_empty() || ferme {
            self.envoyer(reponse, ferme);
        }
        Some(())
    }

    /// Prend `longueur` octets après les `entete` premiers, s'ils sont tous là.
    fn prendre(&mut self, entete: usize, longueur: usize) -> Option<Vec<u8>> {
        let pris = self.recu.get(entete..entete + longueur)?.to_vec();
        self.recu.drain(..entete + longueur);
        Some(pris)
    }

    /// Répond à une demande entière ; `None` s'il en manque.
    fn avancer(&mut self) -> Option<()> {
        self.vers.as_ref()?;
        if self.parle != Parle::Fichiers {
            let longueur = str::from_utf8(self.recu.get(..4)?).unwrap();
            let longueur = usize::from_str_radix(longueur, 16).unwrap();
            let service = self.prendre(4, longueur)?;
            match service.strip_prefix(b"shell,v2,raw:") {
                Some(ligne) if self.parle == Parle::Telephone => self.lancer(ligne),
                _ => self.servir(&String::from_utf8(service).unwrap()),
            }
            return Some(());
        }
        let geste: [u8; 4] = self.recu.get(..4)?.try_into().unwrap();
        let longueur = u32::from_le_bytes(self.recu.get(4..8)?.try_into().unwrap());
        if self.envoi.is_some() || geste == *b"SEND" {
            return self.recevoir(geste, longueur);
        }
        assert!(longueur <= 1024, "le téléphone refuserait ce chemin");
        let chemin = self.prendre(8, longueur as usize)?;
        let mut etat = self.telephone.etat();
        etat.gestes.push(geste);
        let (reponse, ferme) = match (etat.mensonge.take(), &geste) {
            (Some(mensonge), _) => (mensonge, false),
            (_, b"LIS2") => (etat.lister(&chemin), false),
            (_, b"LST2") => {
                let dit = etat.situer(&chemin, false).map(|la| etat.dire(&la));
                let dit = dit.unwrap_or_else(|erreur| self::etat(erreur, 0, 0));
                ([&geste[..], &dit].concat(), false)
            }
            (_, b"STA2") => {
                let dit = etat.suivre(&chemin).map(|la| etat.dire(&la));
                let dit = dit.unwrap_or_else(|erreur| self::etat(erreur, 0, 0));
                ([&geste[..], &dit].concat(), false)
            }
            (_, b"RECV") => etat.lire(&chemin),
            _ => panic!("personne ne demande {geste:?}"),
        };
        drop(etat);
        self.envoyer(reponse, ferme);
        Some(())
    }
}

impl Bout {
    fn renoncer(&mut self) {
        if let Some(envoi) = self.envoi.take() {
            self.telephone.etat().renoncer(&envoi);
        }
    }
}

impl Drop for Bout {
    fn drop(&mut self) {
        self.renoncer();
    }
}

impl Write for Bout {
    fn write(&mut self, octets: &[u8]) -> io::Result<usize> {
        if self.vers.is_none() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let mut permis = octets.len();
        if let Some(reste) = &mut self.telephone.etat().ecriture.recoit {
            permis = permis.min(*reste);
            *reste -= permis;
        }
        self.recu.extend(&octets[..permis]);
        while self.avancer().is_some() {}
        if permis < octets.len() {
            self.vers = None;
            self.renoncer();
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        Ok(octets.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Sortie {
    de: Receiver<Vec<u8>>,
    reste: Vec<u8>,
}

impl Read for Sortie {
    fn read(&mut self, place: &mut [u8]) -> io::Result<usize> {
        while self.reste.is_empty() {
            match self.de.recv() {
                Ok(octets) => self.reste = octets,
                Err(_) => return Ok(0),
            }
        }
        let lus = (&self.reste[..]).read(place)?;
        self.reste.drain(..lus);
        Ok(lus)
    }
}
