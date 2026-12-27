//! Une partie : un dossier d'essai, les gestes tirés dessus, et ce qui a le droit de disparaître.

use std::collections::BTreeMap;

use recif_sys::operations::Retenue;
use recif_sys::surveillance::{Identite, identite_de};

use super::super::enchainees::verrou;
use super::*;

pub(super) const FICHIERS: usize = 9;

/// Ce que Windows dit d'un fichier qu'un autre programme tient.
const OCCUPE: &str = "ouvert dans un autre programme.";

/// Des fichiers vus par un geste, avec leur contenu. L'identité suit un renommage, et distingue deux copies :
/// supprimer l'une n'a rien à voir avec l'envoi raté de l'autre.
type Vus = BTreeSet<(Identite, String)>;

fn contenus_de(vus: &Vus) -> BTreeSet<String> {
    vus.iter().map(|(_, contenu)| contenu.clone()).collect()
}

pub(super) struct Partie<'a> {
    t: SurDisque,
    hasard: Hasard,
    compte: &'a mut Compte,
    /// Le numéro de la dernière opération demandée.
    dernier: u64,
    /// Les suppressions demandées, par numéro : ce qu'elles visaient sur le disque à ce moment-là.
    suppressions: BTreeMap<u64, Vus>,
    /// Les copies, déplacements et retours pas encore finis, de même.
    envois: BTreeMap<u64, Vus>,
    /// Pour une suppression, les fichiers dont l'envoi demandé avant elle n'a pas abouti.
    gardes: BTreeMap<u64, Vus>,
    /// Les chemins de chaque geste, tels que demandés.
    demandes: BTreeMap<u64, Vec<PathBuf>>,
    /// Les éléments que ces chemins désignaient alors, dans le même ordre, et le dossier de chacun.
    choisis: BTreeMap<u64, Vec<[Option<Identite>; 2]>>,
    lecture_retenue: bool,
    /// Les contenus qui ont disparu comme il faut.
    pub(super) partis: BTreeSet<String>,
    /// Ce qui s'est passé, pour rejouer un échec.
    recit: Vec<String>,
}

impl<'a> Partie<'a> {
    pub(super) fn neuve(graine: u64, compte: &'a mut Compte) -> Self {
        let t = sur_disque();
        t.banc.fictif.retenir.set(true);
        t.banc.fictif.retenir_les_lectures.set(true);
        // Une partie sur deux, un nom pris se remplace ; sinon, le nouveau venu change de nom.
        t.banc.fictif.remplacer.set(graine.is_multiple_of(2));
        for i in 0..FICHIERS {
            // Ceux de `c` portent un nom d'`a` : un envoi de l'un à l'autre remplace.
            let (dossier, nom) = [("a", i), ("a", i), (r"b\c", i.saturating_sub(2))][i % 3];
            t.fichier(&format!(r"{dossier}\{nom}.txt"), &format!("contenu {i}"));
        }
        Self {
            t,
            hasard: Hasard(graine),
            compte,
            dernier: 0,
            suppressions: BTreeMap::new(),
            envois: BTreeMap::new(),
            gardes: BTreeMap::new(),
            demandes: BTreeMap::new(),
            choisis: BTreeMap::new(),
            lecture_retenue: false,
            partis: BTreeSet::new(),
            recit: vec![format!("graine {graine}")],
        }
    }

    pub(super) fn tirer(&mut self) {
        match self.hasard.sous(20) {
            0..=10 => self.geste(),
            11..=12 if self.dernier > 0 => {
                let id = 1 + self.hasard.sous(self.dernier as usize) as u64;
                self.recit.push(format!("arrête {id}"));
                self.t.chantier().arreter(id);
                self.suivre();
            }
            13 => self.ctrl_z(),
            14..=15 => self.finir_la_lecture(),
            _ => {
                self.agir();
            }
        }
    }

    pub(super) fn tout_finir(&mut self) {
        self.finir_la_lecture();
        while self.agir() {}
        assert!(!self.t.chantier().occupe(), "au repos\n{}", self.recit());
    }

    /// Les fichiers et les dossiers sous `racine`, triés.
    fn sous(racine: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let (mut fichiers, mut dossiers) = (Vec::new(), Vec::new());
        let mut a_lire = vec![racine.to_owned()];
        while let Some(dossier) = a_lire.pop() {
            for nom in noms(&dossier) {
                let chemin = dossier.join(nom);
                if chemin.is_dir() {
                    a_lire.push(chemin.clone());
                    dossiers.push(chemin);
                } else {
                    fichiers.push(chemin);
                }
            }
        }
        fichiers.sort();
        dossiers.sort();
        (fichiers, dossiers)
    }

    /// Ce que contient chaque fichier de `chemins`, ou sous eux.
    fn lus(chemins: &[PathBuf]) -> BTreeMap<PathBuf, String> {
        let fichiers = chemins.iter().flat_map(|chemin| match chemin {
            dossier if dossier.is_dir() => Self::sous(dossier).0,
            fichier if fichier.exists() => vec![fichier.clone()],
            _ => Vec::new(),
        });
        fichiers
            .map(|f| (f.clone(), fs::read_to_string(f).unwrap()))
            .collect()
    }

    fn vus(chemins: &[PathBuf]) -> Vus {
        (Self::lus(chemins).into_iter())
            .map(|(chemin, contenu)| (identite_de(&chemin).unwrap(), contenu))
            .collect()
    }

    /// Un geste sur ce que l'utilisateur voit : l'état du disque à cet instant.
    fn geste(&mut self) {
        let (fichiers, dossiers) = Self::sous(&self.t.racine);
        // Le plus souvent parmi les premiers : les gestes se croisent sur les mêmes éléments.
        let proches = &fichiers[..fichiers.len().min(4)];
        if proches.is_empty() {
            return;
        }
        let nombre = 1 + self.hasard.sous(2);
        let choisis: BTreeSet<PathBuf> = (0..nombre)
            .map(|_| self.hasard.un(proches).clone())
            .collect();
        let mut choisis: Vec<PathBuf> = choisis.into_iter().collect();
        let dossier = self.hasard.un(&dossiers).clone();
        let tirage = self.hasard.sous(14);
        if tirage == 13 {
            choisis = vec![dossier.clone()];
        }
        self.geste_sur(choisis, dossier, tirage, &fichiers);
    }

    /// Le geste de rang `tirage` sur `choisis`, ou vers `dossier`.
    fn geste_sur(
        &mut self,
        choisis: Vec<PathBuf>,
        dossier: PathBuf,
        tirage: usize,
        fichiers: &[PathBuf],
    ) {
        if (11..13).contains(&tirage) && self.lecture_retenue {
            return;
        }
        let vus = Self::vus(&choisis);
        self.recit.push(format!(
            "geste {tirage} : {choisis:?}, {dossier:?} (vus {:?})",
            contenus_de(&vus)
        ));
        let mut vises = choisis.clone();
        vises.push(dossier.clone());
        // Un renommage et une suppression n'ont pas de dossier où aller.
        let sur_place = (5..=10).contains(&tirage) || tirage == 13;
        let au_geste = match tirage {
            7 => std::slice::from_ref(&dossier),
            5 | 6 => &choisis[..1],
            _ if sur_place => &choisis[..],
            _ => &vises[..],
        };
        let au_geste = Self::identites(au_geste);
        let chantier = &mut self.t.banc.chantier;
        let suites = match tirage {
            0..=4 => {
                let effet = match tirage {
                    0..=2 => EffetsDepot::COPIE,
                    _ => EffetsDepot::DEPLACEMENT,
                };
                chantier.deposer(Depot {
                    d_ailleurs: matches!(tirage, 1 | 2 | 4),
                    ..depot(choisis, dossier, effet)
                })
            }
            // Un nom déjà porté : refusé dans ce dossier ; ailleurs, un envoi y croisera l'autre.
            5..=6 => {
                let nom = self.hasard.un(fichiers).file_name().unwrap().to_owned();
                chantier.renommer(FENETRE, choisis[0].clone(), nom)
            }
            7 => {
                let nom = format!("d{}", self.recit.len());
                chantier.renommer(FENETRE, dossier, nom.into())
            }
            11 | 12 => {
                let _ = if tirage == 11 {
                    chantier.copier(FENETRE, choisis)
                } else {
                    chantier.couper(FENETRE, choisis)
                };
                self.lecture_retenue = true;
                self.compte.collages += 1;
                chantier.coller(FENETRE, dossier)
            }
            // Des fichiers, ou tout un dossier.
            _ => chantier.supprimer(FENETRE, choisis, tirage.is_multiple_of(2)),
        };
        self.noter(&suites);
        let avant = self.dernier;
        if self.lecture_retenue && matches!(tirage, 11 | 12) {
            // Un collage a son numéro avant même d'être une opération.
            self.dernier += 1;
        }
        self.suivre();
        // Refusé d'avance, le geste n'a pas de numéro.
        if self.dernier > avant {
            self.demandes.insert(self.dernier, vises);
            self.choisis.insert(self.dernier, au_geste);
            match tirage {
                0..=4 | 11 | 12 => self.envois.insert(self.dernier, vus),
                5..=7 => None,
                _ => self.suppressions.insert(self.dernier, vus),
            };
        }
    }

    /// Ctrl+Z n'est permis qu'au repos : tout finit d'abord, puis le retour est tenu à son tour.
    fn ctrl_z(&mut self) {
        self.tout_finir();
        let suites = self.t.banc.chantier.annuler(FENETRE);
        self.recit.push("Ctrl+Z".to_owned());
        self.noter(&suites);
        let avant = self.dernier;
        self.suivre();
        if self.dernier == avant {
            return;
        }
        self.compte.ctrl_z += 1;
        let tenues = self.t.banc.fictif.tenues.borrow();
        if let Some((Demande::Inverse(Inverse::Deplacer(paires)), _)) = tenues.last() {
            let sources: Vec<PathBuf> = paires.iter().map(|(de, _)| de.clone()).collect();
            self.envois.insert(self.dernier, Self::vus(&sources));
        }
    }

    /// La lecture retenue finit, une fois sur trois sans rien rendre.
    fn finir_la_lecture(&mut self) {
        if !std::mem::take(&mut self.lecture_retenue) {
            return;
        }
        let ratee = self.hasard.sous(3) == 0;
        self.recit.push(format!("lecture, ratée : {ratee}"));
        let fictif = Rc::clone(&self.t.banc.fictif);
        if ratee {
            self.compte.lectures_ratees += 1;
            fictif.panne.replace(Some(ErreurPressePapiers::Occupe));
        }
        fictif.finir_les_lectures();
        fictif.panne.replace(None);
        self.suivre();
    }

    /// Une des opérations parties agit, jusqu'à sa fin ; faux s'il n'y en a aucune.
    fn agir(&mut self) -> bool {
        let nombre = self.t.banc.fictif.tenues.borrow().len();
        if nombre == 0 {
            return false;
        }
        let rang = self.hasard.sous(nombre);
        let (demande, tenue) = self.t.banc.fictif.tenues.borrow_mut().remove(rang);
        self.recit.push(format!("agit : {demande:?}"));
        let avant = Self::lus(std::slice::from_ref(&self.t.racine));
        let vises = Self::identites(&vises_par(&demande));
        // Une fois sur cinq, un autre programme tient un des fichiers.
        let fichiers: Vec<&PathBuf> = avant.keys().collect();
        let tenu = (!fichiers.is_empty() && self.hasard.sous(5) == 0).then(|| {
            let fichier = *self.hasard.un(&fichiers);
            self.recit.push(format!("  tenu : {fichier:?}"));
            verrou(fichier)
        });
        let existent = self.existants();
        self.lacher(&demande, &tenue);
        // Tout le reste est tenu, et `suivre` a vidé le canal : la première fin est la sienne.
        let id = loop {
            let nouvelle = self.t.banc.reception.recv_timeout(GARDE_FOU).unwrap();
            if let Nouvelle::Finie { fin, .. } = &nouvelle {
                let bilan = &fin.bilan;
                // Un fichier disparu entre-temps, ou renvoyé sur lui-même, échoue aussi.
                let par_le_verrou = bilan.erreurs.iter().any(|e| e.ends_with(OCCUPE));
                self.compte.echecs += usize::from(tenu.is_some() && par_le_verrou);
            }
            if let Some(id) = self.recevoir(nouvelle) {
                break id;
            }
        };
        drop(tenu);
        if let Some(demandes) = self.demandes.get(&id) {
            let suivi = vises_par(&demande).iter().any(|c| !demandes.contains(c));
            self.compte.renommages_suivis += usize::from(suivi);
        }
        self.controler_les_vises(id, &demande, &vises, &existent);
        self.controler(id, &demande, &avant);
        self.suivre();
        true
    }

    /// L'opération agit. Une fois sur deux, un déplacement de plusieurs éléments est tenu quand le premier est parti : un
    /// autre en prend le nom, et des gestes le visent aussitôt.
    fn lacher(&mut self, demande: &Demande, tenue: &Retenue) {
        let parti = match demande {
            Demande::Deplacer { sources, .. } if sources.len() > 1 => sources[0].clone(),
            _ => return tenue.lacher(),
        };
        if !parti.is_file() || self.hasard.sous(2) == 0 {
            return tenue.lacher();
        }
        let (retenue, en_route) = self.t.banc.fictif.tenir_au_depart_de(parti.clone());
        tenue.lacher();
        // Elle a pu finir sans rien déplacer.
        if !en_route.recv_timeout(GARDE_FOU).unwrap() {
            return;
        }
        self.compte.noms_repris += 1;
        let contenu = format!("nouveau {}", self.compte.noms_repris);
        self.recit.push(format!("  repris : {parti:?} ({contenu})"));
        fs::write(&parti, contenu).unwrap();
        for _ in 0..2 {
            let (fichiers, dossiers) = Self::sous(&self.t.racine);
            let dossier = self.hasard.un(&dossiers).clone();
            let tirage = *self.hasard.un(&[0, 3, 5, 8, 9]);
            self.geste_sur(vec![parti.clone()], dossier, tirage, &fichiers);
        }
        retenue.lacher();
    }

    /// L'identité de chacun de `chemins`, et celle de son dossier.
    fn identites(chemins: &[PathBuf]) -> Vec<[Option<Identite>; 2]> {
        (chemins.iter())
            .map(|c| [identite_de(c), c.parent().and_then(identite_de)])
            .collect()
    }

    /// Tout ce qui est sous la racine, elle comprise.
    fn existants(&self) -> Vec<Identite> {
        let (fichiers, dossiers) = Self::sous(&self.t.racine);
        (fichiers.iter().chain(&dossiers).chain([&self.t.racine]))
            .filter_map(|c| identite_de(c))
            .collect()
    }

    /// Chaque chemin que `demande` avait à son départ menait à l'élément choisi au geste ; à un autre
    /// seulement si celui-ci n'existe plus, supprimé ou remplacé.
    fn controler_les_vises(
        &mut self,
        id: u64,
        demande: &Demande,
        vises: &[[Option<Identite>; 2]],
        existent: &[Identite],
    ) {
        // Un déplacement déjà fait en partie a perdu des sources : plus de rang à rang.
        let Some(choisis) = (self.choisis.get(&id)).filter(|c| c.len() == vises.len()) else {
            return;
        };
        for ([choisi, d_ou], [vise, ou]) in choisis.iter().zip(vises) {
            let la = choisi.as_ref().is_some_and(|c| existent.contains(c));
            let trompe = la && vise.is_some() && vise != choisi;
            assert!(
                !trompe,
                "{id} vise un autre : {demande:?}\n{}",
                self.recit()
            );
            self.compte.deplacements_suivis += usize::from(la && vise == choisi && ou != d_ou);
        }
    }

    /// Ce qui a disparu en avait le droit.
    fn controler(&mut self, id: u64, demande: &Demande, avant: &BTreeMap<PathBuf, String>) {
        let apres = Self::lus(std::slice::from_ref(&self.t.racine));
        let restent: BTreeSet<&String> = apres.values().collect();
        let partis = avant.values().filter(|c| !restent.contains(c)).cloned();
        let mut partis: BTreeSet<String> = partis.collect();
        // Un « Remplacer » voulu : là où était l'ancien contenu, il y a maintenant celui qu'on y a mis.
        if self.t.banc.fictif.remplacer.get() {
            let arrivees = arrivees_de(demande);
            let remplace = |contenu: &String| {
                (avant.iter().filter(|(_, c)| *c == contenu)).all(|(ou, _)| {
                    let dessous = arrivees.iter().any(|a| ou.starts_with(a));
                    dessous && apres.get(ou).is_some_and(|neuf| neuf != contenu)
                })
            };
            let remplaces: Vec<String> = partis.iter().filter(|c| remplace(c)).cloned().collect();
            self.compte.remplaces += remplaces.len();
            partis.retain(|contenu| !remplaces.contains(contenu));
            self.partis.extend(remplaces);
        }
        let vises = self.suppressions.get(&id).cloned().unwrap_or_default();
        let demandes = match demande {
            // Ctrl+Z d'une copie la met à la corbeille.
            Demande::Inverse(Inverse::Corbeille(copies)) => (avant.iter())
                .filter(|(ou, _)| copies.iter().any(|c| ou.starts_with(c)))
                .map(|(_, contenu)| contenu.clone())
                .collect(),
            _ => contenus_de(&vises),
        };
        let jamais: Vec<_> = partis.difference(&demandes).collect();
        assert!(jamais.is_empty(), "{jamais:?} perdus\n{}", self.recit());
        let gardes = self.gardes.get(&id).map(contenus_de).unwrap_or_default();
        let gardes: Vec<_> = partis.intersection(&gardes).collect();
        assert!(gardes.is_empty(), "{gardes:?} sans copie\n{}", self.recit());
        for (envoi, contenus) in self.envois.range(..id) {
            let trop_tot = contenus.intersection(&vises);
            let trop_tot: Vec<_> = trop_tot.filter(|(_, c)| partis.contains(c)).collect();
            assert!(trop_tot.is_empty(), "avant {envoi}\n{}", self.recit());
        }
        self.compte.supprimes += partis.len();
        self.partis.extend(partis);
    }

    /// Applique une nouvelle ; rend le numéro de l'opération qu'elle finit.
    fn recevoir(&mut self, nouvelle: Nouvelle) -> Option<u64> {
        let (mut finie, mut lecture) = (None, None);
        match &nouvelle {
            Nouvelle::Avancee { id, .. } => self.dernier = self.dernier.max(*id),
            Nouvelle::Finie { id, fin } => {
                self.dernier = self.dernier.max(*id);
                finie = Some(*id);
                let contenus = self.envois.remove(id).unwrap_or_default();
                if fin.bilan.annulee || !fin.bilan.erreurs.is_empty() {
                    self.garder(*id, &contenus);
                }
            }
            Nouvelle::PressePapiers { id, .. } => lecture = Some(*id),
            Nouvelle::Temoins { .. }
            | Nouvelle::Relus { .. }
            | Nouvelle::PosesRelues { .. }
            | Nouvelle::Renoncee { .. }
            | Nouvelle::Videe { .. } => {}
        }
        let suites = self.t.banc.chantier.recevoir(nouvelle);
        // Un avis dès la lecture : rien ne sera collé.
        if let Some(id) = lecture
            && !avis(&suites).is_empty()
        {
            let contenus = self.envois.remove(&id).unwrap_or_default();
            self.garder(id, &contenus);
        }
        self.noter(&suites);
        finie
    }

    /// L'envoi `id` n'a pas abouti : aucune suppression demandée ensuite ne prend ses contenus.
    fn garder(&mut self, id: u64, contenus: &Vus) {
        for (&autre, demandes) in self.suppressions.range(id..) {
            let gardes = self.gardes.entry(autre).or_default();
            gardes.extend(contenus.intersection(demandes).cloned());
        }
    }

    /// Applique ce qui est déjà arrivé : les débuts, et les fins de celles qui n'ont rien tenté.
    fn suivre(&mut self) {
        while let Ok(nouvelle) = self.t.banc.reception.try_recv() {
            if let Nouvelle::Finie { fin, .. } = &nouvelle {
                let bilan = &fin.bilan;
                self.compte.arretees_en_attente += usize::from(bilan.annulee);
            }
            self.recevoir(nouvelle);
        }
    }

    fn noter(&mut self, suites: &[Suite]) {
        for dit in avis(suites) {
            self.compte.abandons += usize::from(dit.starts_with("Suppression abandonnée"));
            self.recit.push(format!("  {dit}"));
        }
    }

    pub(super) fn contenus(&self) -> BTreeSet<String> {
        Self::lus(std::slice::from_ref(&self.t.racine))
            .into_values()
            .collect()
    }

    pub(super) fn recit(&self) -> String {
        self.recit.join("\n")
    }
}
