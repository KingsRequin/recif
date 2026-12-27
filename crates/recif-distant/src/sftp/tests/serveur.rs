//! Un faux serveur SFTP : un arbre en mémoire, qui répond comme OpenSSH, dans le tour même où on lui écrit.

pub mod ecriture;

use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};

use recif_core::apercu::Jeton;
use recif_core::distant::Panne;
use recif_core::distant::sftp::{
    Accueil, Attributs, Demande, Nomme, Reponse, bonjour, extension, les_textes, statut,
};

use crate::sftp::{Bouts, Flux};
use ecriture::Ecriture;

type Noms = VecDeque<(Vec<u8>, Attributs)>;

pub enum Contenu {
    Dossier,
    Fichier(Vec<u8>),
    /// Vers un chemin entier.
    Lien(&'static str),
    Tube,
    /// Un dossier que ce compte ne lit pas.
    Ferme,
    /// Un dossier qui se lit, sans se traverser : il s'ouvre, et ne montre rien (`process_readdir` saute sans un mot chaque nom
    /// dont `lstat` échoue).
    SansPassage,
}

impl Contenu {
    fn est_un_dossier(&self) -> bool {
        matches!(self, Self::Dossier | Self::Ferme | Self::SansPassage)
    }
}

#[derive(Default)]
pub struct Etat {
    pub arbre: BTreeMap<Vec<u8>, Contenu>,
    /// Les noms qu'il glisse dans chaque dossier, sans les avoir.
    pub mensonges: Vec<&'static [u8]>,
    pub extensions: Vec<&'static [u8]>,
    /// Le plus d'octets qu'il rende d'une lecture.
    pub lecture_max: usize,
    /// Retient les réponses aux lectures jusqu'à en avoir ce nombre, puis les rend de la dernière à la première.
    pub a_l_envers: usize,
    /// Périme ce jeton à la prochaine ouverture, et ne la rend qu'à la demande suivante.
    pub arreter_a_l_ouverture: Option<Arc<AtomicU64>>,
    /// Chaque lot d'un dossier n'est fait que de `.` et `..`, sans fin.
    pub que_des_points: bool,
    /// Dit le fichier fini pour toute lecture qui commence là.
    pub fin_menteuse: Option<u64>,
    /// Ne dit le mode de rien.
    pub sans_mode: bool,
    pub refuse_la_place: bool,
    /// Lit tout, et ne répond plus.
    pub muet: bool,
    /// Répond à un autre numéro que celui demandé.
    pub se_trompe: bool,
    /// Chaque poignée ouverte, son chemin, et les noms qu'il lui reste à dire.
    pub ouvertes: BTreeMap<Vec<u8>, (Vec<u8>, Noms)>,
    pub ecriture: Ecriture,
    poignees: u32,
    retenues: Vec<Vec<u8>>,
    /// Le premier octet de chaque demande.
    pub demandes: Vec<u8>,
    /// Tout ce qu'il a envoyé.
    pub envoye: Vec<u8>,
}

impl Etat {
    /// Combien de demandes de ce genre il a reçues.
    pub fn compte(&self, genre: u8) -> usize {
        self.demandes.iter().filter(|g| **g == genre).count()
    }

    /// Le vrai chemin d'un élément, qu'il soit là ou non, les liens du milieu suivis ; le dernier aussi, si `dernier`.
    fn resoudre(&self, chemin: &[u8], dernier: bool) -> Option<Vec<u8>> {
        let mut ici = chemin.to_vec();
        for _ in 0..40 {
            let fins = (1..ici.len()).filter(|&i| ici[i] == b'/');
            let fins = fins.chain(dernier.then_some(ici.len()));
            let mut liens = fins.filter_map(|fin| match self.arbre.get(&ici[..fin]) {
                Some(Contenu::Lien(cible)) => Some((fin, cible)),
                _ => None,
            });
            let Some((fin, cible)) = liens.next() else {
                return Some(ici);
            };
            let suite = &ici[fin..];
            // Sous la racine, un seul `/`.
            let cible = match (*cible, suite) {
                ("/", [_, ..]) => "",
                (cible, _) => cible,
            };
            ici = [cible.as_bytes(), suite].concat();
        }
        None
    }

    /// De même, pour un élément qui est là.
    fn situer(&self, chemin: &[u8], dernier: bool) -> Option<Vec<u8>> {
        self.resoudre(chemin, dernier)
            .filter(|la| self.arbre.contains_key(la))
    }

    /// De même, pour un élément à créer : son dossier est là.
    fn vrai(&self, chemin: &[u8]) -> Option<Vec<u8>> {
        let la = self.resoudre(chemin, false)?;
        let coupe = la.iter().rposition(|&octet| octet == b'/')?;
        let dossier = self.arbre.get(&la[..coupe.max(1)]);
        dossier.is_some_and(Contenu::est_un_dossier).then_some(la)
    }

    fn suivre(&self, chemin: &[u8]) -> Option<Vec<u8>> {
        self.situer(chemin, true)
    }

    fn attributs(&self, chemin: &[u8]) -> Option<Attributs> {
        let (mode, taille) = match self.arbre.get(chemin)? {
            Contenu::Dossier | Contenu::Ferme | Contenu::SansPassage => (0o040_755, 4096),
            Contenu::Fichier(octets) => (0o100_644, octets.len() as u64),
            Contenu::Lien(cible) => (0o120_777, cible.len() as u64),
            Contenu::Tube => (0o010_600, 0),
        };
        let fiche = self.ecriture.fiches.get(chemin).copied();
        let fiche = fiche.unwrap_or_default();
        let mode = fiche.droits.map_or(mode, |d| mode & 0o170_000 | d);
        Some(Attributs {
            taille: Some(taille),
            proprietaires: fiche.proprietaires.or(Some((1000, 100))),
            mode: (!self.sans_mode).then_some(mode),
            dates: Some((0, fiche.modifie.unwrap_or(2_400_000_000))),
        })
    }

    /// Vrai si un dossier de ce chemin ne se traverse pas.
    fn ne_passe_pas(&self, chemin: &[u8]) -> bool {
        let vrai = self.resoudre(chemin, false).unwrap_or_default();
        let fins = (1..vrai.len()).filter(|&i| vrai[i] == b'/');
        let mut dessus = fins.filter_map(|fin| self.arbre.get(&vrai[..fin]));
        dessus.any(|la| matches!(la, Contenu::SansPassage))
    }

    fn poignee(&mut self, chemin: Vec<u8>) -> Vec<u8> {
        self.poignees += 1;
        let poignee = self.poignees.to_be_bytes().to_vec();
        let noms = self.noms(&chemin);
        self.ouvertes.insert(poignee.clone(), (chemin, noms));
        poignee
    }

    /// Ce que contient un dossier, `.` et `..` d'abord, comme OpenSSH.
    fn noms(&self, dossier: &[u8]) -> Noms {
        let prefixe = [dossier, b"/"].concat();
        let ici = self.attributs(dossier).unwrap_or_default();
        let faux = [&b"."[..], b".."].into_iter().chain(self.mensonges.clone());
        let faux = faux.map(|nom| (nom.to_vec(), ici));
        let passe = !matches!(self.arbre.get(dossier), Some(Contenu::SansPassage));
        let vrais = self.arbre.keys().filter(|_| passe).filter_map(|chemin| {
            let nom = chemin.strip_prefix(&prefixe[..])?;
            (!nom.contains(&b'/')).then(|| (nom.to_vec(), self.attributs(chemin).unwrap()))
        });
        faux.chain(vrais).collect()
    }

    fn repondre(&mut self, numero: u32, demande: Demande) -> Vec<u8> {
        let numero = if self.se_trompe {
            numero + 1000
        } else {
            numero
        };
        let refus = |statut| Reponse::Statut(statut).ecrire(numero);
        let absent = || refus(statut::ABSENT);
        if let Some(reponse) = self.changer(numero, &demande) {
            return reponse;
        }
        match demande {
            Demande::EtatSuivi(chemin) | Demande::Etat(chemin) if self.ne_passe_pas(chemin) => {
                refus(statut::DROIT)
            }
            Demande::EtatSuivi(chemin) => {
                let attributs = self.suivre(chemin).and_then(|c| self.attributs(&c));
                attributs.map_or_else(absent, |a| Reponse::Etat(a).ecrire(numero))
            }
            Demande::Etat(chemin) => {
                let la = self.situer(chemin, false);
                let attributs = la.and_then(|la| self.attributs(&la));
                attributs.map_or_else(absent, |a| Reponse::Etat(a).ecrire(numero))
            }
            Demande::OuvrirDossier(chemin) => match self.suivre(chemin) {
                Some(la) => match self.arbre[&la] {
                    Contenu::Dossier | Contenu::SansPassage => {
                        Reponse::Poignee(&self.poignee(la)).ecrire(numero)
                    }
                    Contenu::Ferme => refus(statut::DROIT),
                    _ => absent(),
                },
                None => absent(),
            },
            Demande::LireDossier(_) if self.que_des_points => {
                let attributs = Attributs::default();
                let points = [&b"."[..], b".."].map(|nom| Nomme { nom, attributs });
                Reponse::Noms(points.to_vec()).ecrire(numero)
            }
            Demande::Lire { position, .. } if self.fin_menteuse == Some(position) => {
                refus(statut::FIN)
            }
            Demande::LireDossier(poignee) => match self.ouvertes.get_mut(poignee) {
                None => refus(statut::ECHEC),
                Some((_, noms)) if noms.is_empty() => refus(statut::FIN),
                Some((_, noms)) => {
                    let noms: Vec<_> = noms.drain(..noms.len().min(100)).collect();
                    let noms = noms.iter().map(|(nom, a)| Nomme { nom, attributs: *a });
                    Reponse::Noms(noms.collect()).ecrire(numero)
                }
            },
            Demande::Ouvrir { chemin, .. } => match self.suivre(chemin) {
                Some(la) => Reponse::Poignee(&self.poignee(la)).ecrire(numero),
                None => absent(),
            },
            Demande::Lire {
                poignee,
                position,
                taille,
            } => {
                let Some(Contenu::Fichier(octets)) =
                    (self.ouvertes.get(poignee)).and_then(|(chemin, _)| self.arbre.get(chemin))
                else {
                    return refus(statut::ECHEC);
                };
                let reste = octets.get(position as usize..).unwrap_or_default();
                match &reste[..reste.len().min(taille as usize).min(self.lecture_max)] {
                    [] => refus(statut::FIN),
                    lus => Reponse::Donnees(lus).ecrire(numero),
                }
            }
            Demande::Fermer(poignee) => match self.ouvertes.remove(poignee) {
                Some(_) => refus(statut::FAIT),
                None => refus(statut::ECHEC),
            },
            Demande::CheminReel(chemin) => {
                let la = match chemin {
                    b"." => Some(b"/home/essai".to_vec()),
                    _ => self.suivre(chemin),
                };
                la.map_or_else(absent, |nom| {
                    let attributs = Attributs::default();
                    let nom = Nomme {
                        nom: &nom,
                        attributs,
                    };
                    Reponse::Noms(vec![nom]).ecrire(numero)
                })
            }
            Demande::Cible(chemin) => match self.arbre.get(chemin) {
                Some(Contenu::Lien(cible)) => {
                    let nom = Nomme {
                        nom: cible.as_bytes(),
                        attributs: Attributs::default(),
                    };
                    Reponse::Noms(vec![nom]).ecrire(numero)
                }
                _ => refus(statut::ECHEC),
            },
            Demande::Etendue { nom, .. } if self.refuse_la_place && nom == extension::PLACE => {
                refus(statut::INCONNU)
            }
            Demande::Etendue { nom, reste } => {
                let porte = les_textes(reste).unwrap_or_default();
                let volume = porte.first().map_or(0, |chemin| self.volume(chemin));
                let libres = self.ecriture.place.map_or(200, |place| place / 4096);
                let nombres: &[u64] = match nom {
                    extension::LIMITES => &[262_144, 8192, 8192, 0],
                    extension::PLACE => &[512, 4096, 1000, 300, libres, 0, 0, 0, volume, 0, 255],
                    _ => return refus(statut::INCONNU),
                };
                let octets: Vec<u8> = nombres.iter().flat_map(|n| n.to_be_bytes()).collect();
                Reponse::Etendue(&octets).ecrire(numero)
            }
            autre => panic!("personne ne demande {autre:?}"),
        }
    }

    /// Les paquets à envoyer pour ce corps, dans l'ordre.
    fn recevoir(&mut self, corps: &[u8]) -> Vec<Vec<u8>> {
        self.demandes.push(corps[0]);
        assert!(self.demandes.len() < 100_000, "il demande sans fin");
        if corps[0] == 1 {
            assert_eq!(corps, &bonjour()[4..]);
            let extensions = self.extensions.iter().map(|e| e.to_vec()).collect();
            let accueil = Accueil {
                version: 3,
                extensions,
            };
            return vec![accueil.ecrire()];
        }
        let (numero, demande) = Demande::lire(corps).expect("une demande lisible");
        let (lecture, ouverture) = (matches!(demande, Demande::Lire { .. }), demande.ouvre());
        let reponse = self.repondre(numero, demande);
        if ouverture && let Some(courante) = self.arreter_a_l_ouverture.take() {
            courante.fetch_add(1, Ordering::Release);
            self.retenues.push(reponse);
            return Vec::new();
        }
        if lecture && self.a_l_envers > 0 {
            self.retenues.push(reponse);
            if self.retenues.len() < self.a_l_envers {
                return Vec::new();
            }
            self.a_l_envers = 0;
            self.retenues.reverse();
            return std::mem::take(&mut self.retenues);
        }
        let mut tout = std::mem::take(&mut self.retenues);
        tout.push(reponse);
        tout
    }
}

/// Le serveur, à régler avant et à relire après.
#[derive(Clone, Default)]
pub struct Serveur(Arc<Mutex<Etat>>);

impl Serveur {
    pub fn nouveau(arbre: impl IntoIterator<Item = (&'static str, Contenu)>) -> Self {
        let serveur = Self::default();
        let mut etat = serveur.etat();
        let arbre = arbre.into_iter().map(|(c, n)| (c.as_bytes().to_vec(), n));
        etat.arbre.extend(arbre);
        etat.extensions = vec![
            extension::LIMITES,
            extension::PLACE,
            extension::VIDER,
            extension::REMPLACER,
        ];
        etat.lecture_max = usize::MAX;
        drop(etat);
        serveur
    }

    pub fn etat(&self) -> MutexGuard<'_, Etat> {
        self.0.lock().unwrap()
    }

    /// Les deux bouts d'une connexion.
    pub fn joindre(&self) -> Bouts {
        let (vers, de) = channel();
        let entree = Cable {
            serveur: self.clone(),
            recu: Vec::new(),
            vers: Some(vers),
        };
        let sortie = Sortie {
            de,
            reste: Vec::new(),
        };
        Bouts {
            flux: Box::new(Refusee),
            entree: Box::new(entree),
            sortie: Box::new(sortie),
        }
    }
}

struct Cable {
    serveur: Serveur,
    recu: Vec<u8>,
    /// Lâché, la connexion se ferme.
    vers: Option<Sender<Vec<u8>>>,
}

impl Write for Cable {
    fn write(&mut self, octets: &[u8]) -> io::Result<usize> {
        if self.vers.is_none() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let mut permis = octets.len();
        if let Some(reste) = &mut self.serveur.etat().ecriture.recoit {
            permis = permis.min(*reste);
            *reste -= permis;
        }
        self.recu.extend(&octets[..permis]);
        while let Some((entete, suite)) = self.recu.split_first_chunk::<4>() {
            let longueur = u32::from_be_bytes(*entete) as usize;
            let Some(corps) = suite.get(..longueur) else {
                break;
            };
            let mut etat = self.serveur.etat();
            let reponses = etat.recevoir(corps);
            let muet = etat.muet;
            for mut paquet in reponses.into_iter().filter(|_| !muet) {
                let mut coupe = false;
                if let Some(reste) = &mut etat.ecriture.envoie {
                    coupe = paquet.len() > *reste;
                    paquet.truncate(*reste);
                    *reste -= paquet.len();
                }
                etat.envoye.extend(&paquet);
                if let Some(vers) = &self.vers {
                    let _ = vers.send(paquet);
                }
                if coupe {
                    self.vers = None;
                }
            }
            drop(etat);
            self.recu.drain(..4 + longueur);
            // Personne n'écoute plus : `sftp-server` s'arrête, et ne sert pas la suite.
            if self.vers.is_none() {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
        }
        if permis < octets.len() {
            self.vers = None;
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        Ok(octets.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Une connexion qui, coupée avant tout, se dit refusée.
pub struct Refusee;

impl Flux for Refusee {
    fn cause(&mut self) -> Panne {
        Panne::Refuse
    }
}

struct Sortie {
    de: Receiver<Vec<u8>>,
    reste: Vec<u8>,
}

impl Read for Sortie {
    fn read(&mut self, place: &mut [u8]) -> io::Result<usize> {
        if self.reste.is_empty() {
            self.reste = self.de.recv().unwrap_or_default();
        }
        let lus = (&self.reste[..]).read(place)?;
        self.reste.drain(..lus);
        Ok(lus)
    }
}

/// Un flux qui avale tout, et dont on a déjà la réponse.
pub struct Puits;

impl Write for Puits {
    fn write(&mut self, octets: &[u8]) -> io::Result<usize> {
        Ok(octets.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub fn jeton() -> Jeton {
    Jeton::new(Arc::default(), 0)
}
