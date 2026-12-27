//! Supprimer pour de bon chez un hôte, qui n'a pas de corbeille : tout se recense d'abord, puis s'efface élément par élément
//! (R2216). Ni commande récursive, ni lien suivi.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::Path;

use recif_core::chemin::chemin_exact;
use recif_core::distant::{
    AEffacer, BilanDistant, CheminDistant, Defaut, Etat, LieuDistant, NomDistant, Original, Panne,
    Rapporte, Recense,
};
use recif_distant::{Annuaire, Efface, Juger, effacer, recenser};
use recif_sys::operations::Bilan;

use super::super::archives::suivi::{Arret, Moyens, Suivi};
use super::a_envoyer::date;
use super::arbre::Arbre;
use super::gestes::est_un_dossier;
use super::la_bas::{LaBas, Verdict, libre};
use crate::ailleurs::recensement::{Partie, recenser_les};

const A_CHANGE: &str =
    "Il y a maintenant d'autres éléments que ceux que Récif avait comptés : rien n'a été supprimé.";
const ORIGINAL_CHANGE: &str = "Il a changé depuis sa copie : il reste.";
const SANS_COPIE: &str = "Sa copie a changé, ou n'est plus sur ce PC : il reste.";
const PLUS_LE_MEME_DOSSIER: &str =
    "Son dossier n'est plus celui de la copie : Récif n'a rien effacé.";
const RELU_PRESENT: &str = "Sa suppression n'a pas abouti : il reste.";
const TROP_DE_COUPURES: &str =
    "La connexion s'est coupée trop souvent : la suppression s'arrête là, et il reste.";
/// Autant de coupures qui ont laissé quelque chose, et tout s'arrête : rouvrir à chaque fois n'aurait pas de fin.
const PERTES_MAX: usize = 3;

/// Ce que devient un élément à effacer ; du plus sûr au moins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Issue {
    Reste,
    /// Rien ne dit si c'est fait.
    EnDoute,
    /// Il n'y est plus, de notre fait ou non.
    Parti,
}

/// Ce que devient le dossier d'un original.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dossier {
    Meme,
    /// Un lien, ou autre chose, a pris sa place : rien ne dit où est ce qu'il contenait.
    Autre,
    /// Il ne se lit pas : c'est peut-être le même.
    Illisible(Panne),
    /// Il n'y est plus, ni ce qu'il contenait.
    Absent,
}

pub(super) struct Suppression<'a> {
    pub de: &'a LieuDistant,
    pub noms: &'a [NomDistant],
    pub quoi: &'a AEffacer,
}

struct EnCours<'a, 'b> {
    la: LaBas<'a>,
    suivi: Suivi<'b>,
    total: usize,
    dits: Arbre,
    bilan: BilanDistant,
    /// Les coupures qui ont laissé quelque chose.
    pertes: usize,
    arret: Option<Arret>,
}

pub(super) fn supprimer(
    lieux: &dyn Annuaire,
    moyens: Moyens,
    demande: &Suppression,
) -> Result<Bilan, Arret> {
    moyens.verifier_l_arret()?;
    let moyens = Moyens {
        place: &|_| None,
        ..moyens
    };
    let mut en_cours = EnCours {
        la: LaBas::ouvrir(lieux, &demande.de.hote, moyens.annulation)?,
        suivi: Suivi::nouveau(moyens, Path::new(""), 0),
        total: match demande.quoi {
            AEffacer::Recenses(annonces) => annonces.len(),
            AEffacer::Originaux { fichiers, dossiers } => fichiers.len() + dossiers.len(),
        },
        dits: Arbre::default(),
        bilan: BilanDistant::default(),
        pertes: 0,
        arret: None,
    };
    match demande.quoi {
        AEffacer::Recenses(annonces) => en_cours.tout(demande, annonces),
        AEffacer::Originaux { fichiers, dossiers } => {
            en_cours.les_originaux(demande, fichiers, dossiers);
        }
    }
    Ok(en_cours.finir())
}

impl EnCours<'_, '_> {
    /// Cet élément reste, pour cette raison.
    fn rater(&mut self, de: &LieuDistant, chemin: &CheminDistant, panne: Panne) {
        if panne.ferme_la_session() || panne == Panne::Arretee || self.la.est_arrete() {
            self.arret = Some(self.la.arret(panne));
        }
        if self.arret != Some(Arret::Demande) {
            self.dire(de, chemin, Defaut::Rate, panne.phrase());
        }
    }

    fn dire(
        &mut self,
        de: &LieuDistant,
        chemin: &CheminDistant,
        defaut: Defaut,
        raison: &'static str,
    ) {
        let Some(nom) = relatif(de, chemin) else {
            return;
        };
        self.dits.dire(&nom, defaut, raison.into());
    }

    fn avancer(&mut self) {
        self.bilan.supprimes += 1;
        (self.suivi).passer(self.bilan.supprimes as u64, Some(self.total as u64));
    }

    /// Un geste a rendu `panne` pendant l'effacement de `chemins` : ce que chacun est devenu. Relu présent, il reste, et cela n'arrête pas
    /// les suivants.
    fn sont_partis(
        &mut self,
        de: &LieuDistant,
        chemins: &[&CheminDistant],
        panne: Panne,
    ) -> Vec<Issue> {
        let verdicts = (self.la).conclure_tous(panne, chemins, |session, chemin, jeton| {
            Ok(Some(libre(session, chemin, jeton)?))
        });
        // Un lot ne se perd qu'une fois, quel que soit le nombre de ceux qui restent.
        let perdue = panne.ferme_la_session() && verdicts.contains(&Verdict::PasFait);
        self.pertes += usize::from(perdue);
        let trop = self.pertes >= PERTES_MAX;
        let mut partis = Vec::with_capacity(chemins.len());
        for (chemin, verdict) in chemins.iter().zip(verdicts) {
            partis.push(match verdict {
                Verdict::Fait => {
                    self.avancer();
                    Issue::Parti
                }
                Verdict::PasFait if perdue => {
                    let pourquoi = if trop { TROP_DE_COUPURES } else { RELU_PRESENT };
                    self.dire(de, chemin, Defaut::Rate, pourquoi);
                    Issue::Reste
                }
                Verdict::PasFait => {
                    self.rater(de, chemin, panne);
                    Issue::Reste
                }
                Verdict::Inconnu(pourquoi) => {
                    self.bilan.incertains += 1;
                    self.dire(de, chemin, Defaut::Incertain, pourquoi);
                    self.arret = Some(self.la.arret(panne));
                    Issue::EnDoute
                }
            });
        }
        if perdue && trop {
            self.arret = Some(self.la.arret(panne));
        }
        partis
    }

    /// Tout ce que portent les éléments demandés, recensé en entier avant le premier geste. Rien ne part s'il y a là un seul
    /// élément que la question n'a pas compté.
    fn tout(&mut self, demande: &Suppression, annonces: &[Recense]) {
        let de = demande.de;
        let parties = recenser_les(
            &mut *self.la.session,
            &de.chemin,
            demande.noms,
            &self.la.jeton,
        );
        let parties = match parties {
            Ok(parties) => parties,
            Err((chemin, panne)) => {
                self.rater(de, &chemin, panne);
                for nom in demande.noms {
                    let element = de.joindre(nom);
                    let parti =
                        !panne.ferme_la_session() && self.la.est_libre(&element.chemin) == Ok(true);
                    match parti {
                        true => self.bilan.entames.push(element),
                        false => self.bilan.restes.push(element),
                    }
                }
                return;
            }
        };
        let annonces: HashSet<&Recense> = annonces.iter().collect();
        let (mut revus, mut un_nouveau) = (HashSet::new(), false);
        for element in parties.iter().flat_map(Partie::elements) {
            match annonces.get(&element) {
                Some(annonce) => _ = revus.insert(*annonce),
                None => un_nouveau = true,
            }
        }
        // Partis sans nous, même en partie : leurs copies sont peut-être les seules.
        let manquants: Vec<_> = annonces.difference(&revus).collect();
        let trouves: HashSet<_> = parties.iter().map(|partie| &partie.chemin).collect();
        let disparus: BTreeSet<_> = (demande.noms.iter())
            .map(|nom| de.chemin.joindre(nom))
            .filter(|element| {
                !trouves.contains(element) || manquants.iter().any(|e| e.chemin.est_dans(element))
            })
            .collect();
        (self.bilan.entames).extend(disparus.iter().map(|chemin| de.avec(chemin.clone())));
        if un_nouveau {
            self.dits.erreurs.push(A_CHANGE.to_owned());
            self.arret = Some(Arret::Echec(A_CHANGE.to_owned()));
        }
        let a_la_fois = self.la.session.suppressions_a_la_fois();
        let mut parties = parties.into_iter().peekable();
        while let Some(Partie { chemin, contenu }) = parties.next() {
            let mut lot = vec![chemin];
            while contenu.is_none()
                && lot.len() < a_la_fois
                && let Some(voisin) = parties.next_if(|voisin| voisin.contenu.is_none())
            {
                lot.push(voisin.chemin);
            }
            if self.arret.is_none() && self.la.est_arrete() {
                self.arret = Some(Arret::Demande);
            }
            let avant = (self.bilan.supprimes, self.bilan.incertains);
            let partis = match contenu {
                _ if self.arret.is_some() => vec![Issue::Reste; lot.len()],
                Some(contenu) => vec![self.vider(de, &lot[0], &contenu)],
                None => self.des_fichiers(de, &lot.iter().collect::<Vec<_>>(), None),
            };
            // D'un dossier qui reste, une part a pu partir.
            let entame = match lot.len() {
                1 if self.bilan.supprimes > avant.0 => Issue::Parti,
                1 if self.bilan.incertains > avant.1 => Issue::EnDoute,
                _ => Issue::Reste,
            };
            for (chemin, issue) in lot.into_iter().zip(partis) {
                let pris = if issue == Issue::Reste { entame } else { issue };
                if pris != Issue::Reste && !disparus.contains(&chemin) {
                    self.entamer(de.avec(chemin.clone()), pris);
                }
                if issue == Issue::Reste {
                    self.bilan.restes.push(de.avec(chemin));
                }
            }
        }
    }

    fn entamer(&mut self, element: LieuDistant, issue: Issue) {
        if issue == Issue::EnDoute {
            self.bilan.entames_en_doute.push(element.clone());
        }
        self.bilan.entames.push(element);
    }

    /// Efface un dossier recensé.
    fn vider(
        &mut self,
        de: &LieuDistant,
        chemin: &CheminDistant,
        contenu: &recif_distant::Contenu,
    ) -> Issue {
        let deja = self.bilan.supprimes;
        let (suivi, total) = (&mut self.suivi, self.total as u64);
        let fait = effacer(&mut *self.la.session, contenu, &self.la.jeton, &mut |n| {
            suivi.passer((deja + n) as u64, Some(total));
        });
        self.bilan.supprimes += fait.effaces;
        let Some(panne) = fait.panne else {
            return Issue::Parti;
        };
        let (doutes, surs) = fait.restes.split_at(fait.incertains);
        for (refuse, pourquoi) in surs.iter().zip(&fait.refus) {
            self.rater(de, refuse, *pourquoi);
        }
        if doutes.is_empty() {
            // Autre chose qu'un de ces refus a tout arrêté : le premier qui n'a pas eu son tour le dit.
            if !fait.refus.contains(&panne)
                && let Some(suivant) = surs.get(fait.refus.len())
            {
                self.rater(de, suivant, panne);
            }
            return Issue::Reste;
        }
        let partis = self.sont_partis(de, &doutes.iter().collect::<Vec<_>>(), panne);
        // Le dossier lui-même, en dernier : le seul dont le sort décide.
        if fait.restes.len() == 1 {
            return partis[0];
        }
        if self.arret.is_none() && partis.iter().all(|issue| *issue == Issue::Parti) {
            // Reprendre ce dossier demanderait de le recenser. Les suivants, eux, ont leur tour.
            self.dire(de, chemin, Defaut::Rate, RELU_PRESENT);
        }
        Issue::Reste
    }

    /// Efface ces fichiers, tant que `juger` le permet.
    fn des_fichiers(
        &mut self,
        de: &LieuDistant,
        chemins: &[&CheminDistant],
        mut juger: Option<&mut Juger>,
    ) -> Vec<Issue> {
        // Jugé, un absent n'est pas de ceux qui partent d'ici ; mais sa copie est peut-être la seule.
        let absent_compte = juger.is_none();
        let mut issues = vec![Issue::Reste; chemins.len()];
        let mut a_faire: Vec<usize> = (0..chemins.len()).collect();
        loop {
            let ceux: Vec<_> = a_faire.iter().map(|&rang| chemins[rang]).collect();
            let mut un_seul = |i: usize, etat: &Etat| {
                (juger.as_mut()).is_none_or(|juger| juger(a_faire[i], etat))
            };
            let relais: Option<&mut Juger> = match absent_compte {
                true => None,
                false => Some(&mut un_seul),
            };
            let (sorts, fait) = (self.la.session).supprimer_fichiers(&ceux, relais, &self.la.jeton);
            let (mut doutes, mut suivants) = (Vec::new(), Vec::new());
            for (&rang, sort) in a_faire.iter().zip(&sorts) {
                match sort {
                    Efface::Absent if !absent_compte => issues[rang] = Issue::Parti,
                    Efface::Parti | Efface::Absent => {
                        self.avancer();
                        issues[rang] = Issue::Parti;
                    }
                    Efface::Refuse(panne) => self.rater(de, chemins[rang], *panne),
                    Efface::Incertain => doutes.push(rang),
                    Efface::PasTente => suivants.push(rang),
                    Efface::Garde => {}
                }
            }
            let Err(panne) = fait else {
                return issues;
            };
            let en_doute: Vec<_> = doutes.iter().map(|&rang| chemins[rang]).collect();
            if !en_doute.is_empty() {
                for (&rang, issue) in doutes.iter().zip(self.sont_partis(de, &en_doute, panne)) {
                    issues[rang] = issue;
                }
            }
            if suivants.is_empty() || self.arret.is_some() {
                return issues;
            }
            if doutes.is_empty() {
                // Rien n'a rouvert la session : ceux qui n'ont pas eu leur tour ne l'auront plus.
                for rang in suivants {
                    self.rater(de, chemins[rang], panne);
                }
                return issues;
            }
            a_faire = suivants;
        }
    }

    /// Les originaux d'un F8 : seuls ceux que la copie a lus, s'ils sont encore les mêmes et que leur copie est toujours sur ce
    /// PC ; puis les dossiers copiés avec eux, s'ils sont vides.
    fn les_originaux(
        &mut self,
        demande: &Suppression,
        fichiers: &[Rapporte],
        dossiers: &[CheminDistant],
    ) {
        let de = demande.de;
        let demandes: Vec<_> = demande
            .noms
            .iter()
            .map(|nom| de.chemin.joindre(nom))
            .collect();
        // Le vrai chemin de chaque dossier, tant qu'aucun lien n'y mène ailleurs.
        let mut vrais: BTreeMap<CheminDistant, Dossier> = BTreeMap::new();
        // Vrai : sûrement.
        let mut entames: BTreeMap<CheminDistant, bool> = BTreeMap::new();
        for lot in fichiers.chunks(self.la.session.suppressions_a_la_fois()) {
            if self.arret.is_none() && self.la.est_arrete() {
                self.arret = Some(Arret::Demande);
            }
            let mut retenus = Vec::with_capacity(lot.len());
            for rapporte in lot {
                if self.arret.is_some() {
                    break;
                }
                let chemin = &rapporte.original.chemin;
                let Some(demande) = demandes.iter().find(|la| chemin.est_dans(la)) else {
                    continue;
                };
                match self.dossier_de(de, chemin, &mut vrais) {
                    Dossier::Meme => retenus.push((rapporte, demande)),
                    // Parti avec lui, sans nous : sa copie est peut-être la seule.
                    Dossier::Absent => {
                        entames.insert(demande.clone(), true);
                    }
                    Dossier::Autre => {
                        entames.entry(demande.clone()).or_default();
                        self.dire(de, chemin, Defaut::Rate, PLUS_LE_MEME_DOSSIER);
                    }
                    Dossier::Illisible(panne) => self.rater(de, chemin, panne),
                }
            }
            if self.arret.is_some() {
                break;
            }
            let chemins: Vec<_> = retenus.iter().map(|(r, _)| &r.original.chemin).collect();
            let mut gardes = Vec::new();
            let mut juger = |rang: usize, etat: &Etat| {
                let Rapporte { original, copie } = retenus[rang].0;
                let pourquoi = if !original.est_encore(etat) {
                    ORIGINAL_CHANGE
                } else if !est_toujours_la(copie, original) {
                    // Au dernier moment : sans elle, l'original est le seul.
                    SANS_COPIE
                } else {
                    return true;
                };
                gardes.push((rang, pourquoi));
                false
            };
            let partis = self.des_fichiers(de, &chemins, Some(&mut juger));
            for (rang, pourquoi) in gardes {
                self.dire(de, chemins[rang], Defaut::Rate, pourquoi);
            }
            for ((_, demande), issue) in retenus.iter().zip(partis) {
                if issue != Issue::Reste {
                    *entames.entry((*demande).clone()).or_default() |= issue == Issue::Parti;
                }
            }
        }
        for demande in &demandes {
            if self.arret.is_none() {
                self.dossiers_vides(de, demande, dossiers, &mut vrais);
            }
            if self.la.est_libre(demande) != Ok(true) {
                self.bilan.restes.push(de.avec(demande.clone()));
            }
        }
        for (chemin, surement) in entames {
            let issue = if surement {
                Issue::Parti
            } else {
                Issue::EnDoute
            };
            self.entamer(de.avec(chemin), issue);
        }
    }

    /// Le dossier de ce fichier : le même si aucun lien n'a pris sa place, ni celle d'un dossier entre celui de la copie et lui.
    fn dossier_de(
        &mut self,
        de: &LieuDistant,
        chemin: &CheminDistant,
        vrais: &mut BTreeMap<CheminDistant, Dossier>,
    ) -> Dossier {
        let Some(dossier) = chemin.parent() else {
            return Dossier::Autre;
        };
        if dossier == de.chemin {
            return Dossier::Meme;
        }
        if let Some(vrai) = vrais.get(&dossier) {
            return *vrai;
        }
        // Celui du dessus d'abord : au bout d'un lien, « absent » ne dirait rien de l'original.
        let vrai = match self.dossier_de(de, &dossier, vrais) {
            Dossier::Meme => match est_un_dossier(&mut self.la, &dossier) {
                Ok(true) => Dossier::Meme,
                Err(Panne::Introuvable) => Dossier::Absent,
                Ok(false) => Dossier::Autre,
                Err(panne) => Dossier::Illisible(panne),
            },
            dessus => dessus,
        };
        vrais.insert(dossier, vrai);
        vrai
    }

    /// Efface, du plus profond au moins profond, ceux de `dossiers` que porte `racine`, elle comprise, s'ils sont vides. Un dossier né
    /// depuis la copie n'en est pas, et garde tous ceux où il est.
    fn dossiers_vides(
        &mut self,
        de: &LieuDistant,
        racine: &CheminDistant,
        dossiers: &[CheminDistant],
        vrais: &mut BTreeMap<CheminDistant, Dossier>,
    ) {
        let mut siens: Vec<_> = dossiers.iter().filter(|d| d.est_dans(racine)).collect();
        if siens.is_empty() {
            return;
        }
        // Il refuse ce qui ne s'efface jamais : un dossier protégé, un volume monté.
        match recenser(&mut *self.la.session, racine, &self.la.jeton, &mut |_| {}) {
            Ok(_) => {}
            Err(Panne::Introuvable) => return,
            Err(panne) => return self.rater(de, racine, panne),
        }
        siens.sort_by_key(|dossier| std::cmp::Reverse(dossier.segments().count()));
        for dossier in siens {
            if self.arret.is_none() && self.la.est_arrete() {
                self.arret = Some(Arret::Demande);
            }
            if self.arret.is_some() {
                return;
            }
            match est_un_dossier(&mut self.la, dossier) {
                Ok(true) if self.dossier_de(de, dossier, vrais) == Dossier::Meme => {}
                Err(Panne::Introuvable) => continue,
                Ok(_) => {
                    if self.arret.is_none() {
                        self.dire(de, dossier, Defaut::Rate, PLUS_LE_MEME_DOSSIER);
                    }
                    continue;
                }
                Err(panne) => {
                    self.rater(de, dossier, panne);
                    continue;
                }
            }
            match (self.la.session).supprimer_dossier_vide(dossier, &self.la.jeton) {
                Ok(()) => self.avancer(),
                // Autre chose y est : il reste avec.
                Err(Panne::Introuvable | Panne::PasVide) => {}
                Err(panne) => {
                    self.sont_partis(de, &[dossier], panne);
                }
            }
        }
    }

    fn finir(self) -> Bilan {
        let dits = self.dits;
        Bilan {
            annulee: self.arret == Some(Arret::Demande),
            avance: self.bilan.supprimes > 0,
            erreurs: dits.erreurs,
            distant: Some(BilanDistant {
                rates: dits.rates,
                manquants: dits.manquants.into(),
                manquants_tus: dits.manquants_tus,
                ..self.bilan
            }),
            ..Bilan::default()
        }
    }
}

/// Un disque en FAT ne garde que des dates paires.
const JEU_DES_DATES: u64 = 2;

/// Vrai si la copie de ce fichier est encore où elle est arrivée, de la même taille et à la date de l'original. Arrivée sans sa
/// date, rien ne dit qu'elle n'a pas été réécrite.
fn est_toujours_la(copie: &Path, original: &Original) -> bool {
    let Ok(vue) = fs::metadata(chemin_exact(copie)) else {
        return false;
    };
    let meme_date = match (original.modifie, date(&vue)) {
        (Some(la_bas), Some(ici)) => la_bas.abs_diff(ici) <= JEU_DES_DATES,
        (la_bas, _) => la_bas.is_none(),
    };
    vue.is_file() && vue.len() == original.taille && meme_date
}

/// Les noms qui mènent de `de` à `chemin`.
fn relatif(de: &LieuDistant, chemin: &CheminDistant) -> Option<Vec<NomDistant>> {
    let noms: Vec<_> = chemin
        .segments()
        .skip(de.chemin.segments().count())
        .collect();
    (!noms.is_empty()).then_some(noms)
}
