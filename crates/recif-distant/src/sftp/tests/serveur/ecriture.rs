//! Le faux serveur, quand on lui demande de changer quelque chose : comme `sftp-server` d'OpenSSH 9.2, statut par statut.

use std::collections::BTreeMap;

use recif_core::distant::sftp::{
    Attributs, Demande, Reponse, acces, extension, les_textes, statut,
};

use super::{Contenu, Etat};

/// Pour [`Ecriture::avant`] et [`Ecriture::perdre`] : `posix-rename`, qui n'a pas de genre à lui.
pub const REMPLACER: u8 = 201;

type Avant = Box<dyn FnOnce(&mut Etat) + Send>;

/// Ce qu'un élément a de propre ; le reste se déduit de son contenu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fiche {
    pub droits: Option<u32>,
    pub proprietaires: Option<(u32, u32)>,
    pub modifie: Option<u32>,
}

/// Comment il se conduit quand on écrit chez lui.
#[derive(Default)]
pub struct Ecriture {
    pub fiches: BTreeMap<Vec<u8>, Fiche>,
    /// Ce qu'un autre fait juste avant qu'il serve la prochaine demande de ce genre.
    pub avant: Option<(u8, Avant)>,
    /// Ce qu'un autre fait juste après, avant toute autre demande.
    pub apres: Option<(u8, Avant)>,
    /// Sert la prochaine demande de ce genre, puis tout se coupe sans qu'il l'ait dit.
    pub perdre: Option<u8>,
    /// Ne laisse ce compte donner aucun fichier à un autre.
    pub garde_les_proprietaires: bool,
    /// Combien d'octets son disque prend encore.
    pub place: Option<u64>,
    /// Des volumes montés à part, sans lien du milieu.
    pub volumes: Vec<&'static str>,
    /// `link` n'existe pas ici (vfat, `protected_hardlinks`…) : `RENAME` se contente d'un `stat`, puis renomme.
    pub sans_liens_durs: bool,
    /// Refuse de régler un fichier ouvert.
    pub sans_reglage: bool,
    /// Ce qu'il répond quand on lui demande de vider son cache, s'il ne sait pas ou n'y arrive pas.
    pub vidage: Option<u32>,
    /// Les droits de chaque fichier au moment où il naît.
    pub naissances: Vec<u32>,
    pub vidages: usize,
    /// Combien de `posix-rename` il a reçus.
    pub remplacements: usize,
    /// Le prochain `posix-rename` échoue : l'ancien est monté seul, ou tenu.
    pub occupe: bool,
    /// Le prochain `RENAME` donne le nouveau nom, n'ôte pas l'ancien, et dit qu'il a échoué.
    pub a_moitie: bool,
    /// Dit « fait » du prochain renommage, sans rien faire.
    pub ment: bool,
    /// Combien d'octets il reçoit, puis envoie, avant que tout se coupe.
    pub recoit: Option<usize>,
    pub envoie: Option<usize>,
}

impl Etat {
    pub fn fichier(&self, chemin: &str) -> Option<&[u8]> {
        match self.arbre.get(chemin.as_bytes())? {
            Contenu::Fichier(octets) => Some(octets),
            _ => None,
        }
    }

    pub fn fiche(&self, chemin: &str) -> Fiche {
        let attributs = self.attributs(chemin.as_bytes()).unwrap_or_default();
        Fiche {
            droits: attributs.mode.map(|mode| mode & 0o7777),
            proprietaires: attributs.proprietaires,
            modifie: attributs.dates.map(|(_, modifie)| modifie),
        }
    }

    pub fn poser(&mut self, chemin: &str, contenu: Contenu) {
        self.arbre.insert(chemin.as_bytes().to_vec(), contenu);
    }

    /// Ceux de tout l'arbre qui n'ont pas leur nom.
    pub fn provisoires(&self) -> Vec<String> {
        let noms = self.arbre.keys().map(|c| String::from_utf8_lossy(c));
        noms.filter(|c| c.contains("/.recif-"))
            .map(Into::into)
            .collect()
    }

    /// Un compte de l'hôte retire ce fichier, et met à sa place un lien ; ce qui le tenait ouvert le tient toujours.
    pub fn glisser_un_lien(&mut self, chemin: &str, cible: &'static str) {
        let retire = b"/retire".to_vec();
        for (ouvert, _) in self.ouvertes.values_mut() {
            if ouvert == chemin.as_bytes() {
                ouvert.clone_from(&retire);
            }
        }
        self.deplacer(chemin.as_bytes(), &retire);
        self.poser(chemin, Contenu::Lien(cible));
    }

    pub fn volume(&self, chemin: &[u8]) -> u64 {
        let sur = |v: &&str| {
            let reste = chemin.strip_prefix(v.as_bytes());
            reste.is_some_and(|reste| reste.is_empty() || reste[0] == b'/')
        };
        let rang = self.ecriture.volumes.iter().position(sur);
        rang.map_or(0, |rang| rang as u64 + 1)
    }

    fn regler(&mut self, chemin: &[u8], voulus: Attributs) -> u32 {
        if !self.arbre.contains_key(chemin) {
            return statut::ABSENT;
        }
        let change = voulus.proprietaires != self.attributs(chemin).unwrap().proprietaires;
        let refuse = change && voulus.proprietaires.is_some();
        let refuse = refuse && self.ecriture.garde_les_proprietaires;
        let fiche = self.ecriture.fiches.entry(chemin.to_vec()).or_default();
        fiche.droits = voulus.mode.map(|mode| mode & 0o7777).or(fiche.droits);
        fiche.modifie = voulus.dates.map(|(_, m)| m).or(fiche.modifie);
        if refuse {
            return statut::DROIT;
        }
        if voulus.proprietaires.is_some() {
            fiche.proprietaires = voulus.proprietaires;
            // `chown` ôte ces deux bits.
            fiche.droits = fiche.droits.map(|droits| droits & !0o6000);
        }
        statut::FAIT
    }

    /// `rename` de Linux : remplace ce qui est là, et emporte ce que contient un dossier.
    fn deplacer(&mut self, de: &[u8], vers: &[u8]) -> u32 {
        if !self.arbre.contains_key(de) {
            return statut::ABSENT;
        }
        if self.volume(de) != self.volume(vers) {
            return statut::ECHEC;
        }
        let dedans = [de, b"/"].concat();
        if vers.starts_with(&dedans) {
            return statut::MAUVAIS;
        }
        let partent = self.arbre.keys();
        let partent = partent.filter(|c| *c == de || c.starts_with(&dedans));
        for ancien in partent.cloned().collect::<Vec<_>>() {
            let nouveau = [vers, &ancien[de.len()..]].concat();
            let contenu = self.arbre.remove(&ancien).unwrap();
            self.ecriture.fiches.remove(&nouveau);
            if let Some(fiche) = self.ecriture.fiches.remove(&ancien) {
                self.ecriture.fiches.insert(nouveau.clone(), fiche);
            }
            self.arbre.insert(nouveau, contenu);
        }
        statut::FAIT
    }

    fn est_vide(&self, dossier: &[u8]) -> bool {
        let dedans = [dossier, b"/"].concat();
        !self.arbre.keys().any(|c| c.starts_with(&dedans))
    }

    /// Ce qu'il répond à une demande qui change quelque chose ; `None` : elle n'en est pas une.
    pub fn changer(&mut self, numero: u32, demande: &Demande) -> Option<Vec<u8>> {
        let genre = match *demande {
            Demande::Etendue { nom, .. } if nom == extension::REMPLACER => REMPLACER,
            _ => demande.ecrire(0)[4],
        };
        if self
            .ecriture
            .avant
            .as_ref()
            .is_some_and(|(g, _)| *g == genre)
            && let Some((_, faire)) = self.ecriture.avant.take()
        {
            faire(self);
        }
        let perdue = self.ecriture.perdre == Some(genre);
        let reponse = self.juger(numero, demande);
        if (self.ecriture.apres.as_ref()).is_some_and(|(g, _)| *g == genre)
            && let Some((_, faire)) = self.ecriture.apres.take()
        {
            faire(self);
        }
        if perdue {
            self.ecriture.perdre = None;
            self.ecriture.envoie = Some(0);
        }
        reponse
    }

    fn juger(&mut self, numero: u32, demande: &Demande) -> Option<Vec<u8>> {
        // Le dossier de ce qui change doit être là ; ses liens se suivent.
        let vrai = |etat: &Self, chemin: &[u8]| etat.vrai(chemin).ok_or(statut::ABSENT);
        let rendu = match *demande {
            Demande::Ouvrir {
                chemin,
                acces,
                attributs,
            } if acces & acces::ECRIRE != 0 => {
                let seul = acces::ECRIRE | acces::CREER | acces::NEUF;
                assert_eq!(acces, seul, "il écrirait sur ce qui est là");
                match vrai(self, chemin) {
                    Err(statut) => statut,
                    Ok(la) if self.arbre.contains_key(&la) => statut::ECHEC,
                    Ok(la) => {
                        let droits = attributs.mode.map(|mode| mode & 0o7777);
                        self.ecriture.naissances.push(droits.unwrap_or(0o666));
                        let fiche = Fiche {
                            droits,
                            ..Fiche::default()
                        };
                        self.ecriture.fiches.insert(la.clone(), fiche);
                        self.arbre.insert(la.clone(), Contenu::Fichier(Vec::new()));
                        return Some(Reponse::Poignee(&self.poignee(la)).ecrire(numero));
                    }
                }
            }
            Demande::Ecrire {
                poignee,
                position,
                octets,
            } => {
                assert!(octets.len() <= 8192 || !self.extensions.contains(&extension::LIMITES));
                let (chemin, _) = self.ouvertes.get(poignee).expect("une poignée ouverte");
                let taille = octets.len() as u64;
                if self.ecriture.place.is_some_and(|place| place < taille) {
                    statut::ECHEC
                } else {
                    self.ecriture.place = self.ecriture.place.map(|place| place - taille);
                    if let Some(Contenu::Fichier(la)) = self.arbre.get_mut(chemin) {
                        let debut = position as usize;
                        la.resize(la.len().max(debut + octets.len()), 0);
                        la[debut..debut + octets.len()].copy_from_slice(octets);
                    }
                    statut::FAIT
                }
            }
            Demande::ReglerOuvert { poignee, attributs } => match self.ecriture.sans_reglage {
                true => statut::DROIT,
                false => {
                    let chemin = self.ouvertes[poignee].0.clone();
                    self.regler(&chemin, attributs)
                }
            },
            Demande::Renommer { .. } if std::mem::take(&mut self.ecriture.ment) => statut::FAIT,
            Demande::Renommer { de, vers } if std::mem::take(&mut self.ecriture.a_moitie) => {
                let (de, vers) = (vrai(self, de).unwrap(), vrai(self, vers).unwrap());
                let Contenu::Fichier(octets) = &self.arbre[&de] else {
                    panic!("un fichier seulement");
                };
                let contenu = Contenu::Fichier(octets.clone());
                let fiche = self.ecriture.fiches.get(&de).copied();
                self.arbre.insert(vers.clone(), contenu);
                self.ecriture.fiches.insert(vers, fiche.unwrap_or_default());
                statut::ECHEC
            }
            Demande::Renommer { de, vers } => match (vrai(self, de), vrai(self, vers)) {
                (Ok(de), Ok(vers)) => {
                    // Un fichier par `link`, qui voit tout ; le reste par `stat`, qui ne voit pas un lien cassé.
                    let pris = match self.arbre.get(&de) {
                        Some(Contenu::Fichier(_)) if !self.ecriture.sans_liens_durs => {
                            self.arbre.contains_key(&vers)
                        }
                        _ => self.situer(&vers, true).is_some(),
                    };
                    match pris {
                        true => statut::ECHEC,
                        false => self.deplacer(&de, &vers),
                    }
                }
                _ => statut::ABSENT,
            },
            Demande::Etendue { nom, reste } if nom == extension::REMPLACER => {
                assert!(self.extensions.contains(&nom), "il ne connaît pas");
                self.ecriture.remplacements += 1;
                if std::mem::take(&mut self.ecriture.occupe) {
                    return Some(Reponse::Statut(statut::ECHEC).ecrire(numero));
                }
                let textes = les_textes(reste).unwrap();
                match (vrai(self, textes[0]), vrai(self, textes[1])) {
                    (Ok(de), Ok(vers)) => self.deplacer(&de, &vers),
                    _ => statut::ABSENT,
                }
            }
            Demande::Etendue { nom, reste } if nom == extension::VIDER => {
                assert!(self.extensions.contains(&nom), "il ne connaît pas");
                let textes = les_textes(reste).unwrap();
                assert!(self.ouvertes.contains_key(textes[0]));
                self.ecriture.vidages += 1;
                self.ecriture.vidage.unwrap_or(statut::FAIT)
            }
            Demande::Effacer(chemin) => match vrai(self, chemin) {
                Err(statut) => statut,
                Ok(la) => match self.arbre.get(&la) {
                    None => statut::ABSENT,
                    Some(la) if la.est_un_dossier() => statut::ECHEC,
                    Some(_) => {
                        self.arbre.remove(&la);
                        self.ecriture.fiches.remove(&la);
                        statut::FAIT
                    }
                },
            },
            Demande::CreerDossier { chemin, attributs } => match vrai(self, chemin) {
                Err(statut) => statut,
                Ok(la) if self.arbre.contains_key(&la) => statut::ECHEC,
                Ok(la) => {
                    let fiche = Fiche {
                        droits: attributs.mode,
                        ..Fiche::default()
                    };
                    self.ecriture.fiches.insert(la.clone(), fiche);
                    self.arbre.insert(la, Contenu::Dossier);
                    statut::FAIT
                }
            },
            Demande::EffacerDossier(chemin) => match vrai(self, chemin) {
                Err(statut) => statut,
                Ok(la) => match self.arbre.get(&la) {
                    Some(contenu) if contenu.est_un_dossier() => match self.est_vide(&la) {
                        true => {
                            self.arbre.remove(&la);
                            statut::FAIT
                        }
                        false => statut::ECHEC,
                    },
                    _ => statut::ABSENT,
                },
            },
            _ => return None,
        };
        Some(Reponse::Statut(rendu).ecrire(numero))
    }
}
