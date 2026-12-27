//! Le faux téléphone, quand on change quelque chose chez lui : `SEND` comme `adbd`, et les commandes comme `toybox`.

use std::collections::{BTreeMap, BTreeSet};

use super::{Contenu, Etat, etat_de, nombre, refus};

type Avant = Box<dyn FnOnce(&mut Etat) + Send>;

/// Ce qu'un élément a de propre.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fiche {
    pub droits: Option<u32>,
    pub proprietaires: Option<(u32, u32)>,
    pub modifie: Option<i64>,
}

/// Un geste, pour [`Ecriture::avant`] et [`Ecriture::perdre`] : le nom d'une commande, `SEND` ou `DONE`.
type Geste = &'static str;

#[derive(Default)]
pub struct Ecriture {
    pub fiches: BTreeMap<Vec<u8>, Fiche>,
    /// Ce qu'un autre fait juste avant que ce geste se fasse.
    pub avant: Option<(Geste, Avant)>,
    /// Et juste après cette commande, avant toute relecture.
    pub apres: Option<(Geste, Avant)>,
    /// Ce geste se fait, puis sa connexion se coupe sans qu'il l'ait dit.
    pub perdre: Option<Geste>,
    /// Le téléphone fait ce geste, et ne répond plus.
    pub taire: Option<Geste>,
    /// Les commandes ne font rien.
    pub rien: bool,
    /// Combien d'octets son disque prend encore.
    pub place: Option<usize>,
    pub volumes: Vec<&'static str>,
    /// Des dossiers du même numéro de disque que le reste, mais d'où `rename` ne sort pas, et où il n'entre pas : ceux
    /// d'`Android/data` sous fuse-bpf, ou de projets différents sur f2fs.
    pub projets: Vec<&'static str>,
    /// Là où MediaProvider donne à chaque fichier neuf le projet de son type, au lieu de celui de son dossier : `rename` ne l'y laisse
    /// plus bouger, même sans changer de dossier.
    pub types: Vec<&'static str>,
    /// Les fichiers qui l'ont reçu.
    pub types_recus: BTreeSet<Vec<u8>>,
    /// Le prochain lancement de cette commande échoue avec cette phrase : sans avoir rien fait, ou une fois tout fait.
    pub rate: Option<(Geste, bool, &'static str)>,
    /// À qui sont les fichiers qu'on lui envoie.
    pub receveur: Option<(u32, u32)>,
    /// `adbd` meurt avec la connexion, sans rien effacer.
    pub meurt: bool,
    /// `chmod` ne sert à rien, comme sur `/sdcard`.
    pub droits_figes: bool,
    /// Combien d'octets il reçoit encore, toutes connexions comprises, avant que tout se coupe.
    pub recoit: Option<usize>,
    /// Ce que chaque `SEND` visait, et s'il y avait là quelque chose, qu'il a donc effacé.
    pub vises: Vec<(String, bool)>,
    /// Les commandes lancées, mot par mot.
    pub lancees: Vec<Vec<String>>,
    /// Combien de lignes il a reçues ; une seule peut porter plusieurs commandes.
    pub lignes: usize,
    /// Combien de fois `mv` a recopié, au lieu de renommer.
    pub recopies: usize,
}

/// Le préfixe d'une commande à qui toute écriture d'un fichier est interdite.
const SANS_ECRIRE: &[u8] = b"ulimit -f 0 && ";

/// Ce qui suit chaque commande d'une suite.
const DIRE_LA_FIN: &[u8] = b"; echo $?";

/// Les commandes d'une suite ; `None` si cette ligne n'en est pas une.
fn suite(ligne: &[u8]) -> Option<Vec<&[u8]>> {
    let (mut commandes, mut debut, mut cite) = (Vec::new(), 0, false);
    let mut ici = 0;
    while ici < ligne.len() {
        match ligne[ici] {
            b'\\' if !cite => ici += 1,
            b'\'' => cite = !cite,
            b';' if !cite => {
                commandes.push(&ligne[debut..ici]);
                let reste = ligne[ici..].strip_prefix(DIRE_LA_FIN).expect("sa fin");
                let reste = match reste {
                    [] => reste,
                    _ => reste.strip_prefix(b"; ").expect("la suivante"),
                };
                debut = ligne.len() - reste.len();
                ici = debut;
                continue;
            }
            _ => {}
        }
        ici += 1;
    }
    (!commandes.is_empty()).then_some(commandes)
}

/// Un fichier en train d'arriver.
pub struct Envoi {
    chemin: Vec<u8>,
    octets: Vec<u8>,
    /// Refusé : il vide ce qui vient encore, jusqu'à la fin.
    refuse: bool,
}

/// Les mots d'une ligne ; panique si un signe pouvait y vouloir dire autre chose que lui-même.
fn mots(ligne: &[u8]) -> Vec<Vec<u8>> {
    let (mut mots, mut mot, mut cite) = (Vec::new(), None::<Vec<u8>>, false);
    let mut octets = ligne.iter().copied();
    while let Some(octet) = octets.next() {
        match octet {
            b'\'' => {
                cite = !cite;
                mot.get_or_insert_default();
            }
            _ if cite => mot.get_or_insert_default().push(octet),
            b' ' => mots.extend(mot.take()),
            b'\\' => {
                assert_eq!(octets.next(), Some(b'\''));
                mot.get_or_insert_default().push(b'\'');
            }
            _ => panic!("un signe hors des apostrophes"),
        }
    }
    assert!(!cite, "une apostrophe ouverte");
    mots.extend(mot);
    mots
}

/// Ce qu'une commande a écrit, ses erreurs, et son code de fin.
type Fini = (Vec<u8>, String, u8);

fn rate(commande: &str, quoi: &[u8], cause: &str) -> Fini {
    let quoi = String::from_utf8_lossy(quoi);
    (Vec::new(), format!("{commande}: '{quoi}': {cause}\n"), 1)
}

/// Lequel de ces dossiers porte ce chemin ; 0 : aucun.
fn rang(dossiers: &[&str], chemin: &[u8]) -> u64 {
    let sur = |v: &&str| {
        let reste = chemin.strip_prefix(v.as_bytes());
        reste.is_some_and(|reste| reste.is_empty() || reste[0] == b'/')
    };
    dossiers
        .iter()
        .position(sur)
        .map_or(0, |rang| rang as u64 + 1)
}

const ABSENT: &str = "No such file or directory";

impl Etat {
    pub fn fichier(&self, chemin: &str) -> Option<&[u8]> {
        match self.arbre.get(chemin.as_bytes())? {
            Contenu::Fichier(octets) => Some(octets),
            _ => None,
        }
    }

    pub fn poser(&mut self, chemin: &str, contenu: Contenu) {
        self.arbre.insert(chemin.as_bytes().to_vec(), contenu);
    }

    /// Une autre appli sort ce dossier de chez la sienne : f2fs ne regarde que l'arrivée, qui n'a pas de marque. Lui garde la sienne.
    pub fn sortir_de_chez_une_appli(&mut self, de: &'static str, vers: &'static str) {
        self.deplacer(de.as_bytes(), vers.as_bytes());
        for projet in &mut self.ecriture.projets {
            if *projet == de {
                *projet = vers;
            }
        }
    }

    pub fn provisoires(&self) -> usize {
        let noms = self.arbre.keys().map(|c| String::from_utf8_lossy(c));
        noms.filter(|c| c.contains("/.recif-")).count()
    }

    pub fn volume(&self, chemin: &[u8]) -> u64 {
        rang(&self.ecriture.volumes, chemin)
    }

    /// Vrai si `rename` rend `EXDEV` entre ces deux vrais chemins.
    fn ne_se_renomme_pas(&self, de: &[u8], vers: &[u8]) -> bool {
        let projet = |chemin: &[u8]| {
            let coupe = chemin.iter().rposition(|&octet| octet == b'/').unwrap();
            rang(&self.ecriture.projets, &chemin[..coupe])
        };
        let etranger = projet(vers) != 0 && self.ecriture.types_recus.contains(de);
        self.volume(de) != self.volume(vers) || projet(de) != projet(vers) || etranger
    }

    /// Ce que `mv` fait alors : il vide ce qui est à l'arrivée, y recopie sans vérifier ce qui s'écrit, et efface chaque original
    /// aussitôt copié. `None` s'il meurt en route, à sa première écriture (`SIGXFSZ`) : cet original est intact, l'arrivée non.
    fn recopier(&mut self, de: &[u8], vers: &[u8], sans_ecrire: bool) -> Option<()> {
        self.ecriture.recopies += 1;
        let dedans = [de, b"/"].concat();
        let partent = self.arbre.iter();
        let partent = partent.filter(|(c, _)| *c == de || c.starts_with(&dedans));
        let partent: Vec<_> = partent.map(|(c, n)| (c.clone(), n.clone())).collect();
        for (ancien, contenu) in &partent {
            let nouveau = [vers, &ancien[de.len()..]].concat();
            let copie = match contenu {
                Contenu::Fichier(octets) if sans_ecrire && !octets.is_empty() => {
                    self.arbre.insert(nouveau, Contenu::Fichier(Vec::new()));
                    return None;
                }
                Contenu::Fichier(octets) => {
                    let pris = octets.len().min(self.ecriture.place.unwrap_or(usize::MAX));
                    self.ecriture.place = self.ecriture.place.map(|place| place - pris);
                    Contenu::Fichier(octets[..pris].to_vec())
                }
                autre => autre.clone(),
            };
            self.arbre.insert(nouveau, copie);
            if !self.est_un_dossier(ancien) {
                self.oter(ancien);
            }
        }
        // Un dossier, une fois vide.
        for (ancien, _) in partent.iter().rev() {
            self.oter(ancien);
        }
        Some(())
    }

    /// Ce que dit `LST2`, avec la fiche de cet élément.
    pub fn etat_complet(&self, chemin: &[u8], mode: u32, taille: u64) -> Vec<u8> {
        let fiche = self.ecriture.fiches.get(chemin).copied();
        let fiche = fiche.unwrap_or_default();
        let mode = fiche.droits.map_or(mode, |d| mode & 0o170_000 | d);
        etat_de(
            mode,
            taille,
            self.volume(chemin),
            fiche.proprietaires.unwrap_or((1000, 100)),
            fiche.modifie.unwrap_or(5_000_000_000),
        )
    }

    /// Vrai si la réponse à ce geste se perd, et la connexion avec elle.
    pub fn commencer(&mut self, geste: &str) -> bool {
        if self
            .ecriture
            .avant
            .as_ref()
            .is_some_and(|(g, _)| *g == geste)
            && let Some((_, faire)) = self.ecriture.avant.take()
        {
            faire(self);
        }
        let perdue = self.ecriture.perdre == Some(geste);
        if perdue {
            self.ecriture.perdre = None;
        }
        perdue
    }

    /// Le vrai chemin d'un élément à créer, si son dossier est là.
    fn vrai(&self, chemin: &[u8]) -> Option<Vec<u8>> {
        let coupe = chemin.iter().rposition(|&octet| octet == b'/')?;
        let dossier = self.suivre(&chemin[..coupe]).ok()?;
        matches!(self.arbre[&dossier], Contenu::Dossier | Contenu::Ferme)
            .then(|| [&dossier[..], &chemin[coupe..]].concat())
    }

    fn est_un_dossier(&self, chemin: &[u8]) -> bool {
        let la = self.arbre.get(chemin);
        matches!(
            la,
            Some(Contenu::Dossier | Contenu::Ferme | Contenu::SansPoints)
        )
    }

    fn est_vide(&self, dossier: &[u8]) -> bool {
        let dedans = [dossier, b"/"].concat();
        !self.arbre.keys().any(|c| c.starts_with(&dedans))
    }

    fn oter(&mut self, chemin: &[u8]) {
        self.arbre.remove(chemin);
        self.ecriture.fiches.remove(chemin);
        self.ecriture.types_recus.remove(chemin);
    }

    /// `SEND` : efface ce qui est là, crée les dossiers qui manquent, puis attend le contenu.
    pub fn recevoir(&mut self, demande: &[u8]) -> (Envoi, Vec<u8>) {
        let virgule = demande.iter().rposition(|&octet| octet == b',').unwrap();
        let (chemin, mode) = (&demande[..virgule], &demande[virgule + 1..]);
        let mode: u32 = str::from_utf8(mode).unwrap().parse().unwrap();
        assert_eq!(mode & 0o170_000, 0o100_000, "un fichier ordinaire");
        let coupe = chemin.iter().rposition(|&octet| octet == b'/').unwrap();
        if self.suivre(&chemin[..coupe]).is_err() {
            self.arbre
                .insert(chemin[..coupe].to_vec(), Contenu::Dossier);
        }
        let la = self.vrai(chemin).expect("un dossier");
        let texte = String::from_utf8_lossy(&la).into_owned();
        let existait = self.arbre.contains_key(&la);
        self.ecriture.vises.push((texte, existait));
        self.oter(&la);
        let dossier = self.suivre(&chemin[..coupe]).unwrap();
        let refuse = matches!(self.arbre[&dossier], Contenu::Ferme);
        if !refuse {
            self.arbre.insert(la.clone(), Contenu::Fichier(Vec::new()));
            // `adbd` recopie les droits du propriétaire au groupe, puis aux autres ; le stockage partagé impose les siens.
            let mode = mode | mode >> 3 & 0o070;
            let mode = mode | mode >> 3 & 0o007;
            let partage = [&b"/stockage/"[..], b"/storage/"];
            let partage = partage.iter().any(|ici| la.starts_with(ici));
            let fiche = Fiche {
                droits: Some(if partage { 0o660 } else { mode & 0o777 }),
                proprietaires: self.ecriture.receveur,
                modifie: None,
            };
            self.ecriture.fiches.insert(la.clone(), fiche);
            if rang(&self.ecriture.types, &la) != 0 {
                self.ecriture.types_recus.insert(la.clone());
            }
        }
        let envoi = Envoi {
            chemin: la,
            octets: Vec::new(),
            refuse,
        };
        let dit = match refuse {
            true => super::refus("couldn't create file: Permission denied"),
            false => Vec::new(),
        };
        (envoi, dit)
    }

    /// Un bloc du contenu : rien, ou pourquoi il ne s'écrit pas.
    pub fn verser(&mut self, envoi: &mut Envoi, bloc: &[u8]) -> Vec<u8> {
        if envoi.refuse {
            return Vec::new();
        }
        if self.ecriture.place.is_some_and(|place| place < bloc.len()) {
            envoi.refuse = true;
            self.oter(&envoi.chemin);
            return refus("write failed: No space left on device");
        }
        self.ecriture.place = self.ecriture.place.map(|place| place - bloc.len());
        envoi.octets.extend(bloc);
        let octets = envoi.octets.clone();
        // Effacé entre-temps, il s'écrit encore, mais n'a plus de nom.
        if let Some(la) = self.arbre.get_mut(&envoi.chemin) {
            *la = Contenu::Fichier(octets);
        }
        Vec::new()
    }

    /// Le contenu est fini : la réponse, et si la connexion se ferme.
    pub fn finir(&mut self, envoi: &Envoi, modifie: u32) -> (Vec<u8>, bool) {
        if envoi.refuse {
            return (Vec::new(), true);
        }
        let fiche = self
            .ecriture
            .fiches
            .entry(envoi.chemin.clone())
            .or_default();
        fiche.modifie = Some(modifie.into());
        (b"OKAY\0\0\0\0".to_vec(), false)
    }

    /// La connexion est tombée pendant l'envoi.
    pub fn renoncer(&mut self, envoi: &Envoi) {
        if !self.ecriture.meurt && !envoi.refuse {
            self.oter(&envoi.chemin);
        }
    }

    /// Lance cette ligne : la réponse de `shell,v2`, et si elle se perd.
    pub fn lancer(&mut self, ligne: &[u8]) -> (Vec<u8>, bool, bool) {
        self.ecriture.lignes += 1;
        let ((sortie, erreurs, code), perdue, muette) = match suite(ligne) {
            None => self.executer(ligne),
            Some(commandes) => {
                let (mut codes, mut erreurs, mut perdue, mut muette) =
                    (String::new(), String::new(), false, false);
                for commande in commandes {
                    let ((sortie, siennes, code), p, m) = self.executer(commande);
                    assert!(sortie.is_empty(), "elle brouillerait les codes");
                    codes.push_str(&format!("{code}\n"));
                    erreurs.push_str(&siennes);
                    (perdue, muette) = (perdue | p, muette | m);
                }
                ((codes.into_bytes(), erreurs, 0), perdue, muette)
            }
        };
        let paquet = |genre: u8, octets: &[u8]| {
            [&[genre][..], &nombre(octets.len() as u32), octets].concat()
        };
        let mut dit = b"OKAY".to_vec();
        for (genre, octets) in [(1, &sortie[..]), (2, erreurs.as_bytes())] {
            if !octets.is_empty() {
                dit.extend(paquet(genre, octets));
            }
        }
        dit.extend(paquet(3, &[code]));
        (dit, perdue, muette)
    }

    /// Une seule commande : ce qu'elle a fait, si la réponse se perd, et si le téléphone se tait.
    fn executer(&mut self, ligne: &[u8]) -> (Fini, bool, bool) {
        let bridee = ligne.strip_prefix(SANS_ECRIRE);
        let mots = mots(bridee.unwrap_or(ligne));
        let montrer = |mot: &Vec<u8>| String::from_utf8_lossy(mot).into_owned();
        let textes: Vec<_> = mots.iter().map(montrer).collect();
        self.ecriture.lancees.push(textes.clone());
        let programme = textes[0]
            .strip_prefix("/system/bin/")
            .expect("un chemin entier");
        let fin = textes
            .iter()
            .position(|mot| mot == "--")
            .expect("un « -- »");
        let options: Vec<_> = textes[1..fin].iter().map(String::as_str).collect();
        let chemins: Vec<_> = mots[fin + 1..].iter().map(Vec::as_slice).collect();
        let perdue = self.commencer(programme);
        let muette = self.ecriture.taire.is_some_and(|geste| geste == programme);
        let ratee = self
            .ecriture
            .rate
            .take_if(|(geste, ..)| *geste == programme);
        let rien = self.ecriture.rien && self.avant_la_coupure == 0;
        let fini = match rien || matches!(ratee, Some((_, false, _))) {
            true => (Vec::new(), String::new(), 1),
            false => self.toybox(programme, &options, &chemins, bridee.is_some()),
        };
        let fini = match ratee {
            Some((.., phrase)) => (Vec::new(), format!("{programme}: '/x': {phrase}\n"), 1),
            None => fini,
        };
        let apres = self
            .ecriture
            .apres
            .take_if(|(geste, _)| *geste == programme);
        if let Some((_, faire)) = apres {
            faire(self);
        }
        (fini, perdue, muette)
    }

    fn toybox(
        &mut self,
        programme: &str,
        options: &[&str],
        chemins: &[&[u8]],
        sans_ecrire: bool,
    ) -> Fini {
        let bien = (Vec::new(), String::new(), 0);
        let la = |etat: &Self, chemin: &[u8]| {
            let vrai = etat.vrai(chemin);
            vrai.filter(|vrai| etat.arbre.contains_key(vrai))
        };
        match (programme, options, chemins) {
            ("mv", ["-nT" | "-fT"], [de, vers]) => {
                let Some(de) = la(self, de) else {
                    return rate("mv: bad", de, ABSENT);
                };
                // Avant même de regarder `-n` ; un lien se suit.
                if self.suivre(vers).is_ok_and(|la| self.est_un_dossier(&la)) {
                    let vers = String::from_utf8_lossy(vers);
                    return (Vec::new(), format!("mv: '{vers}' is a directory\n"), 1);
                }
                // Un lien cassé passe pour rien du tout.
                if options == ["-nT"] && self.suivre(vers).is_ok() {
                    return bien;
                }
                let Some(vers) = self.vrai(vers) else {
                    return rate("mv", vers, ABSENT);
                };
                if self.ne_se_renomme_pas(&de, &vers) {
                    return match self.recopier(&de, &vers, sans_ecrire) {
                        Some(()) => bien,
                        None => (Vec::new(), String::new(), 128 + 25),
                    };
                }
                self.deplacer(&de, &vers);
                bien
            }
            ("rm", ["-f"], chemins) => {
                let mut fini = bien;
                for chemin in chemins {
                    match la(self, chemin) {
                        None => {}
                        Some(vrai) if self.est_un_dossier(&vrai) => {
                            fini = rate("rm", chemin, "Is a directory");
                        }
                        Some(vrai) => self.oter(&vrai),
                    }
                }
                fini
            }
            ("rmdir", [], [chemin]) => match la(self, chemin) {
                None => rate("rmdir", chemin, ABSENT),
                Some(vrai) if !self.est_un_dossier(&vrai) => {
                    rate("rmdir", chemin, "Not a directory")
                }
                Some(vrai) if !self.est_vide(&vrai) => rate("rmdir", chemin, "Directory not empty"),
                Some(vrai) => {
                    self.oter(&vrai);
                    bien
                }
            },
            ("mkdir", ["-m", "755"], [chemin]) => match self.vrai(chemin) {
                None => rate("mkdir", chemin, ABSENT),
                Some(vrai) if self.arbre.contains_key(&vrai) => {
                    rate("mkdir", chemin, "File exists")
                }
                Some(vrai) => {
                    self.arbre.insert(vrai, Contenu::Dossier);
                    match self.ecriture.droits_figes {
                        true => rate("mkdir", chemin, "Operation not permitted"),
                        false => bien,
                    }
                }
            },
            ("chmod", [], [droits, chemin]) => {
                let droits = u32::from_str_radix(str::from_utf8(droits).unwrap(), 8).unwrap();
                let Ok(vrai) = self.suivre(chemin) else {
                    return rate("chmod", chemin, ABSENT);
                };
                if !self.ecriture.droits_figes {
                    self.ecriture.fiches.entry(vrai).or_default().droits = Some(droits);
                }
                bien
            }
            ("readlink", ["-n", "-f"], [chemin]) => match self.suivre(chemin) {
                Ok(vrai) => (vrai, String::new(), 0),
                Err(_) => (Vec::new(), String::new(), 1),
            },
            ("readlink", ["-n"], [chemin]) => {
                match la(self, chemin).map(|vrai| &self.arbre[&vrai]) {
                    Some(Contenu::Lien(cible)) => (cible.as_bytes().to_vec(), String::new(), 0),
                    _ => (Vec::new(), String::new(), 1),
                }
            }
            _ => panic!("personne ne lance {programme} {options:?}"),
        }
    }

    /// Emporte ce que contient un dossier, et remplace ce qui est là.
    fn deplacer(&mut self, de: &[u8], vers: &[u8]) {
        let dedans = [de, b"/"].concat();
        let partent = self.arbre.keys();
        let partent = partent.filter(|c| *c == de || c.starts_with(&dedans));
        for ancien in partent.cloned().collect::<Vec<_>>() {
            let nouveau = [vers, &ancien[de.len()..]].concat();
            let contenu = self.arbre.remove(&ancien).unwrap();
            self.ecriture.fiches.remove(&nouveau);
            if let Some(fiche) = self.ecriture.fiches.remove(&ancien) {
                self.ecriture.fiches.insert(nouveau.clone(), fiche);
            }
            self.ecriture.types_recus.remove(&nouveau);
            if self.ecriture.types_recus.remove(&ancien) {
                self.ecriture.types_recus.insert(nouveau.clone());
            }
            self.arbre.insert(nouveau, contenu);
        }
    }
}
