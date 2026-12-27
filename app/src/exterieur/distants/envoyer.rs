//! Copier chez un hôte des éléments de ce PC, un fichier à la fois : écrit sous un nom provisoire, vérifié, puis mis à sa place
//! (R2213, R2214). Coupé ou arrêté, l'envoi ne laisse aucun fichier incomplet sous son nom ; ce qui était arrivé reste.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;

use recif_core::apercu::Jeton;
use recif_core::citation::citer;
use recif_core::distant::noms::sans_casse;
use recif_core::distant::{
    BilanDistant, CheminDistant, Defaut, Etat, Genre, LieuDistant, NomDistant, Original, Panne,
    SiPris, Voulu,
};
use recif_distant::{Annuaire, Lointain};
use recif_sys::copie_ouverte::{PasFigee, figer};
use recif_sys::operations::Bilan;

use super::super::archives::suivi::{Arret, Moyens, PLUS_DE_DOSSIER, Suivi};
use super::a_envoyer::{AEnvoyer, Permis, date, est_en_ligne, lister};
use super::arbre::{Arbre, DEJA_PRIS, Quoi};
use super::la_bas::{LaBas, Verdict, libre, nom_neuf};
use crate::ailleurs::PAS_A_LA_RACINE;
use crate::ailleurs::noms_portes::NomsPortes;

mod ensemble;

const ARRETE: &str = "L'envoi a été arrêté avant lui.";
const DISPARU: &str = "L'original n'est plus là-bas.";
const PLUS_DE_DOSSIER_D_UN_RENVOI: &str = "Son dossier n'y est plus ; ta version reste sur ce PC.";
const PAS_DE_PLACE_LA_BAS: &str = "Il n'y a pas assez de place là-bas.";
const CHANGE_TOUJOURS: &str =
    "Il change sans arrêt sur ce PC : réessaie une fois qu'il ne bouge plus.";
const ANCIEN_EN_DOUTE: &str = "L'ancien fichier a pu être abîmé : vérifie-le là-bas, et renvoie celui de ce PC, qui est intact.";
/// Son nom ne se cite pas : personne ne le retiendrait, et le dossier n'en porte guère d'autre.
const COPIE_CACHEE: &str = "Une copie entière y est peut-être restée sous un nom caché, qui commence par « .recif- » et finit par « .partiel » : le \
     prochain envoi l'effacera.";
const PAS_REMPLACE_D_UN_COUP: &str = "ce lieu ne sait pas remplacer un fichier sans risque.";
const REPRIS: &str = "l'ancien n'y était plus, et un autre a pris son nom.";
const CHANGE_LA_BAS: &str = "il a changé là-bas aussi.";
const NOM_GARDE: &str = "l'ancien n'y était plus, mais le téléphone garde encore son nom.";
const EN_LIGNE: &str = "Il est repassé en ligne : l'envoyer le téléchargerait sur ce PC.";
const EN_ECRITURE: &str =
    "Il est encore en cours d'écriture : enregistre-le ou ferme-le dans son programme.";
const RETENUE: &str = "Un autre programme retient ce qui devait partir : réessaie dans un instant.";
const VIDEE: &str = "Sa copie est vide, comme après un enregistrement interrompu.";
const PAS_DE_PLACE_ICI: &str = "Ce PC n'a pas la place de préparer l'envoi.";
const PAS_RENDU: &str = "ce lieu refuse de rendre le fichier à son propriétaire.";
pub(super) const DOSSIER_D_APPLIS: &str =
    "Android garde ce dossier pour ses applis : rien ne peut y être copié d'ici.";
/// Combien de fois un nom que d'autres prennent en route se recherche.
const REPRISES_MAX: usize = 5;
/// Les droits qu'un serveur laisse à un fichier dont il a refusé les droits.
const AU_SEUL_COMPTE: u32 = 0o600;

/// Ce qu'il faut envoyer, et où.
pub(super) struct Envoi<'a> {
    pub sources: &'a [std::path::PathBuf],
    pub vers: &'a LieuDistant,
    pub si_pris: SiPris,
    pub cites: HashSet<NomDistant>,
    /// Les originaux que `sources` renvoient, un par source et dans l'ordre ; ou aucun.
    pub attendus: &'a [Original],
    /// L'un d'eux n'est plus là : il y revient.
    pub recreer: bool,
    pub nuage_accepte: bool,
}

/// L'échec d'un élément.
enum Echec {
    /// Rien ne peut plus partir ; lui non plus.
    DeTout(Arret),
    DeLui(&'static str),
    /// Rien ne peut plus partir, et on ne sait pas s'il est arrivé.
    Incertain(Cow<'static, str>, Arret),
}

/// Comment un fichier prend sa place.
#[derive(Clone)]
enum Voie {
    /// Sous ce nom, qui doit être libre.
    Neuf(CheminDistant),
    /// À la place du fichier qui est là, au bout de ses liens, et qui était ainsi.
    Remplacer(CheminDistant, Etat),
}

/// Ce que devient un provisoire entier.
enum Pose {
    La(CheminDistant),
    /// Il ne peut plus servir : ce fichier est à renvoyer.
    Perdu(&'static str),
    Ignore,
}

struct EnCours<'a, 'b> {
    envoi: &'a Envoi<'a>,
    la: LaBas<'a>,
    suivi: Suivi<'b>,
    a_envoyer: AEnvoyer,
    /// Où est arrivé chaque dossier.
    dossiers: HashMap<usize, CheminDistant>,
    /// Ce que cet envoi a posé au premier niveau : aucun n'est « l'ancien » d'un autre.
    poses: HashSet<Vec<u8>>,
    /// Ce que porte le dossier d'arrivée d'un téléphone : lu une fois, quand un nom y répond (R2600).
    portes: Option<NomsPortes>,
    /// « Ignorer » : les noms qui répondent sans que rien ne les porte. La question ne les a pas cités.
    fantomes: HashSet<Vec<u8>>,
    /// Les fichiers déjà pris dans un ensemble : aucun n'y repasse.
    essayes: HashSet<usize>,
    /// Ceux dont le sort est déjà réglé, avant leur tour.
    regles: HashSet<usize>,
    faits: u64,
    bilan: BilanDistant,
}

pub(super) fn envoyer(lieux: &dyn Annuaire, moyens: Moyens, envoi: &Envoi) -> Result<Bilan, Arret> {
    moyens.verifier_l_arret()?;
    let telephone = envoi.vers.hote.est_un_telephone();
    let permis = Permis {
        vers_un_telephone: telephone,
        nuage: envoi.nuage_accepte,
    };
    let a_envoyer = lister(envoi.sources, envoi.attendus, permis, moyens.annulation)?;
    let mut premiers = (a_envoyer.arbre.elements.iter()).filter(|e| e.parent.is_none());
    if envoi.vers.chemin == CheminDistant::racine()
        && premiers.any(|premier| premier.quoi.est_un_dossier())
    {
        return Err(Arret::Echec(format!("{PAS_A_LA_RACINE}.")));
    }
    let mut la = LaBas::ouvrir(lieux, &envoi.vers.hote, moyens.annulation)?;
    let vers = &envoi.vers.chemin;
    match la.session.etat_suivi(vers, &la.jeton) {
        Ok(etat) if etat.genre == Genre::Dossier => {}
        Ok(_) | Err(Panne::Introuvable) => {
            let plus_de_dossier = match envoi.attendus {
                [] => PLUS_DE_DOSSIER,
                _ => PLUS_DE_DOSSIER_D_UN_RENVOI,
            };
            return Err(Arret::Echec(plus_de_dossier.to_owned()));
        }
        Err(panne) => return Err(la.arret(panne)),
    }
    // La place de ce PC n'y est pour rien.
    let moyens = Moyens {
        place: &|_| None,
        ..moyens
    };
    let mut en_cours = EnCours {
        envoi,
        la,
        suivi: Suivi::nouveau(moyens, Path::new(""), 0),
        a_envoyer,
        dossiers: HashMap::new(),
        poses: HashSet::new(),
        portes: None,
        fantomes: HashSet::new(),
        essayes: HashSet::new(),
        regles: HashSet::new(),
        faits: 0,
        bilan: BilanDistant::default(),
    };
    en_cours.ignorer_les_pris()?;
    en_cours.juger_la_place()?;
    if telephone && en_cours.a_des_fichiers() {
        // Avant le premier dossier : aucune arborescence vide ne reste.
        (en_cours.la.eprouver(vers)).map_err(|panne| match panne {
            Panne::NonPrisEnCharge => Arret::Echec(DOSSIER_D_APPLIS.to_owned()),
            panne => en_cours.la.arret(panne),
        })?;
    }
    let arret = en_cours.tout_envoyer();
    Ok(en_cours.bilan(arret))
}

impl EnCours<'_, '_> {
    fn arbre(&mut self) -> &mut Arbre {
        &mut self.a_envoyer.arbre
    }

    fn a_des_fichiers(&self) -> bool {
        let mut elements = self.a_envoyer.arbre.elements.iter();
        elements.any(|e| matches!(e.quoi, Quoi::Fichier { .. }))
    }

    /// « Ignorer » : ceux dont le nom est pris ne partent pas, ni rien de ce qu'ils contiennent.
    fn ignorer_les_pris(&mut self) -> Result<(), Arret> {
        if self.envoi.si_pris != SiPris::Ignorer {
            return Ok(());
        }
        for groupe in self.a_envoyer.arbre.par_racine() {
            let nom = &self.a_envoyer.arbre.elements[groupe[0]].nom;
            let arrivee = self.envoi.vers.chemin.joindre(nom);
            let nom = nom.clone();
            let libre = self.la.est_libre(&arrivee);
            if libre.map_err(|panne| self.la.arret(panne))? {
                continue;
            }
            let porte = self.est_porte(&nom);
            match porte.map_err(|panne| self.la.arret(panne))? {
                true => self.ignorer(&groupe),
                false => {
                    self.fantomes.insert(self.cle(&arrivee));
                }
            }
        }
        Ok(())
    }

    /// Un nom du dossier d'arrivée répond : vrai si un élément le porte. Seul un téléphone répond d'un nom que rien ne porte plus.
    fn est_porte(&mut self, nom: &NomDistant) -> Result<bool, Panne> {
        if !self.la.est_un_telephone() {
            return Ok(true);
        }
        if self.portes.is_none() {
            let (session, vers) = (&mut *self.la.session, &self.envoi.vers.chemin);
            self.portes = Some(NomsPortes::lire(session, vers, &self.la.jeton)?);
        }
        Ok(self.portes.as_ref().is_some_and(|portes| portes.a(nom)))
    }

    /// Vrai si, pris, ce nom fait ignorer ce qui le voulait.
    fn fait_ignorer(&self, arrivee: &CheminDistant) -> bool {
        self.envoi.si_pris == SiPris::Ignorer && !self.fantomes.contains(&self.cle(arrivee))
    }

    fn ignorer(&mut self, groupe: &[usize]) {
        self.bilan.ignores += 1;
        self.arbre().signaler(groupe[0], Defaut::Ignore, DEJA_PRIS);
        for &rang in groupe {
            let quoi = std::mem::replace(&mut self.arbre().elements[rang].quoi, Quoi::Rate);
            if let Quoi::Fichier { taille, .. } = quoi {
                let arbre = self.arbre();
                arbre.octets = arbre.octets.saturating_sub(taille);
            }
        }
    }

    fn juger_la_place(&mut self) -> Result<(), Arret> {
        let place = (self.la.session).place(&self.envoi.vers.chemin, &self.la.jeton);
        match place {
            Ok(Some(place)) if place.libre < self.a_envoyer.arbre.octets => {
                Err(Arret::Echec(PAS_DE_PLACE_LA_BAS.to_owned()))
            }
            Err(panne) if panne.ferme_la_session() || panne == Panne::Arretee => {
                Err(self.la.arret(panne))
            }
            // Un lieu qui ne la dit pas la refusera bien assez tôt.
            _ => Ok(()),
        }
    }

    /// Envoie les éléments de premier niveau l'un après l'autre ; rend ce qui a tout arrêté.
    fn tout_envoyer(&mut self) -> Option<Arret> {
        let mut arret = None;
        for groupe in self.a_envoyer.arbre.par_racine() {
            for (i, &rang) in groupe.iter().enumerate() {
                if self.arbre().elements[rang].quoi == Quoi::Rate
                    || self.arbre().suit_son_dossier(rang)
                    || self.regles.contains(&rang)
                {
                    continue;
                }
                if arret.is_none() && self.la.est_arrete() {
                    arret = Some(Arret::Demande);
                }
                if arret.is_none() {
                    arret = self.envoyer_un_ensemble(rang);
                    if self.regles.contains(&rang) {
                        continue;
                    }
                }
                if let Some(arret) = &arret {
                    let pourquoi = match arret {
                        Arret::Echec(phrase) => phrase.clone(),
                        _ => ARRETE.to_owned(),
                    };
                    let premier = groupe[0];
                    if i == 0 {
                        self.arbre().abandonner(rang, pourquoi);
                    } else if self.arbre().incomplets.insert(premier) {
                        // Un dossier commencé : tout ce qui n'y est pas encore manque avec lui.
                        self.arbre().signaler(premier, Defaut::Incomplet, pourquoi);
                    }
                    break;
                }
                let fait = match self.arbre().elements[rang].quoi {
                    Quoi::Dossier { .. } => self.creer(&groupe, rang),
                    _ => self.envoyer_un_fichier(&groupe, rang),
                };
                if let Err(echec) = fait {
                    arret = self.noter_l_echec(rang, echec);
                }
            }
        }
        arret
    }

    /// Dit l'échec d'un élément ; rend ce qui arrête aussi les autres.
    fn noter_l_echec(&mut self, rang: usize, echec: Echec) -> Option<Arret> {
        match echec {
            Echec::DeLui(pourquoi) => {
                self.arbre().abandonner(rang, pourquoi);
                None
            }
            Echec::DeTout(tout) => {
                let pourquoi = match &tout {
                    Arret::Echec(phrase) => phrase.clone(),
                    _ => ARRETE.to_owned(),
                };
                self.arbre().abandonner(rang, pourquoi);
                Some(tout)
            }
            Echec::Incertain(pourquoi, tout) => {
                self.bilan.incertains += 1;
                let arbre = self.arbre();
                arbre.signaler(rang, Defaut::Incertain, pourquoi);
                let parent = arbre.elements[rang].parent;
                arbre.incomplets.extend(parent);
                arbre.elements[rang].quoi = Quoi::Rate;
                Some(tout)
            }
        }
    }

    /// Un fichier est à sa place, écrit ainsi.
    fn compter(&mut self, rang: usize, arrivee: CheminDistant, ecrit: &Etat) {
        if let Quoi::Fichier { taille, .. } = self.arbre().elements[rang].quoi {
            self.faits += taille;
        }
        self.retenir(rang, &arrivee);
        // Ce que cet envoi a posé, jamais ce qui se relit après : un autre a pu y écrire entre-temps, et le prochain renvoi le
        // prendrait pour le nôtre.
        self.bilan.vus.push(Original::de(arrivee, ecrit));
    }

    /// Un serveur a pu refuser ses droits à un fichier neuf : il ne se lit alors que de ce compte.
    fn compter_s_il_est_prive(&mut self, droits: Option<u32>) {
        let prive = !self.envoi.vers.hote.est_un_telephone() && droits == Some(AU_SEUL_COMPTE);
        self.bilan.prives += usize::from(prive);
    }

    /// Le dossier d'arrivée d'un élément.
    fn dossier(&self, rang: usize) -> &CheminDistant {
        let parent = self.a_envoyer.arbre.elements[rang].parent;
        let arrive = parent.and_then(|parent| self.dossiers.get(&parent));
        arrive.unwrap_or(&self.envoi.vers.chemin)
    }

    /// Retient un élément de premier niveau, arrivé là.
    fn retenir(&mut self, rang: usize, arrivee: &CheminDistant) {
        if self.a_envoyer.arbre.elements[rang].parent.is_none() {
            self.poses.insert(self.cle(arrivee));
            (self.bilan.crees).push(self.envoi.vers.avec(arrivee.clone()));
        }
    }

    /// Ce que l'hôte ne distingue pas a la même.
    fn cle(&self, chemin: &CheminDistant) -> Vec<u8> {
        match self.envoi.vers.hote.est_un_telephone() {
            true => sans_casse(chemin.octets()).into_bytes(),
            false => chemin.octets().to_vec(),
        }
    }

    fn rompre(&self, panne: Panne) -> Echec {
        match panne.ferme_la_session() || panne == Panne::Arretee || self.la.est_arrete() {
            true => Echec::DeTout(self.la.arret(panne)),
            false => Echec::DeLui(panne.phrase()),
        }
    }

    fn creer(&mut self, groupe: &[usize], rang: usize) -> Result<(), Echec> {
        let premier = rang == groupe[0];
        let dossier = self.dossier(rang).clone();
        let nom = self.arbre().elements[rang].nom.clone();
        let mut reprises = 0;
        let arrivee = loop {
            if premier && self.fait_ignorer(&dossier.joindre(&nom)) {
                // Pris depuis la question, il s'ignore aussi.
                let libre = self.la.est_libre(&dossier.joindre(&nom));
                if !libre.map_err(|panne| self.rompre(panne))? {
                    self.ignorer(groupe);
                    return Ok(());
                }
            }
            let sien = match premier {
                true => (self.la.nom_libre(&dossier, &nom, true)).map_err(|p| self.rompre(p))?,
                false => nom.clone(),
            };
            let arrivee = dossier.joindre(&sien);
            let Err(panne) = self.la.session.creer_dossier(&arrivee, &self.la.jeton) else {
                break arrivee;
            };
            if panne == Panne::NomPris && premier && reprises < REPRISES_MAX {
                reprises += 1;
                continue;
            }
            let verdict = self.la.conclure(panne, |session, jeton| {
                Ok(Some(!libre(session, &arrivee, jeton)?))
            });
            match verdict {
                Verdict::Fait => break arrivee,
                Verdict::PasFait => return Err(self.rompre(panne)),
                Verdict::Inconnu(pourquoi) => {
                    return Err(Echec::Incertain(pourquoi.into(), self.la.arret(panne)));
                }
            }
        };
        self.retenir(rang, &arrivee);
        self.dossiers.insert(rang, arrivee);
        Ok(())
    }

    /// Le fichier que celui-ci renvoie, tel qu'on l'a lu.
    fn attendu(&self, rang: usize) -> Option<&Original> {
        self.a_envoyer.attendus.get(rang)?.as_ref()
    }

    /// Vrai si `rang` renvoie un original qui ne doit pas revenir s'il a disparu.
    fn suit_son_original(&self, rang: usize) -> bool {
        self.attendu(rang).is_some() && !self.envoi.recreer
    }

    /// L'original que `rang` renvoie n'est plus là ; rien n'y revient, et ce qui était écrit s'efface.
    fn renoncer(&mut self, provisoire: Option<&CheminDistant>) -> Echec {
        if let Some(provisoire) = provisoire {
            self.la.effacer(provisoire);
        }
        self.bilan.original_disparu = true;
        Echec::DeLui(DISPARU)
    }

    /// L'état de l'original que `rang` renvoie, si c'est encore celui qu'on a lu. Sans date, rien ne le prouve.
    fn encore_lu(&mut self, rang: usize) -> Result<Option<Etat>, Panne> {
        let Some(lu) = self.attendu(rang).cloned() else {
            return Ok(None);
        };
        let etat = self.la.session.etat(&lu.chemin, &self.la.jeton)?;
        Ok(Some(etat).filter(|etat| lu.modifie.is_some() && lu.est_encore(etat)))
    }

    /// Par où passe un fichier ; `None` : il s'ignore. `reste` dit pourquoi ce qu'il renvoie ne se remplace pas.
    fn voie(
        &mut self,
        rang: usize,
        reste: &mut Option<&'static str>,
    ) -> Result<Option<Voie>, Panne> {
        let dossier = self.dossier(rang).clone();
        let element = &self.a_envoyer.arbre.elements[rang];
        let (nom, premier) = (element.nom.clone(), element.parent.is_none());
        let arrivee = dossier.joindre(&nom);
        if !premier || self.la.est_libre(&arrivee)? {
            return match self.suit_son_original(rang) {
                true => Err(Panne::Introuvable),
                false => Ok(Some(Voie::Neuf(arrivee))),
            };
        }
        if self.attendu(rang).is_some() {
            if let Some(etat) = self.encore_lu(rang)? {
                return Ok(Some(Voie::Remplacer(arrivee, etat)));
            }
            *reste = Some(CHANGE_LA_BAS);
            let voisin = self.la.nom_libre(&dossier, &nom, false)?;
            return Ok(Some(Voie::Neuf(dossier.joindre(&voisin))));
        }
        match self.envoi.si_pris {
            SiPris::Ignorer if self.fait_ignorer(&arrivee) => return Ok(None),
            SiPris::Remplacer
                if self.envoi.cites.contains(&nom) && !self.poses.contains(&self.cle(&arrivee)) =>
            {
                let (session, jeton) = (&mut self.la.session, &self.la.jeton);
                match session.etat_suivi(&arrivee, jeton) {
                    Ok(etat) if etat.genre == Genre::Fichier => {
                        let reel = session.chemin_reel(&arrivee, jeton)?;
                        return Ok(Some(Voie::Remplacer(reel, etat)));
                    }
                    // Un dossier, ou un lien qui ne mène nulle part : les deux se gardent.
                    Ok(_) | Err(Panne::LienSansFin) => {}
                    Err(panne) => return Err(panne),
                }
            }
            _ => {}
        }
        let voisin = self.la.nom_libre(&dossier, &nom, false)?;
        Ok(Some(Voie::Neuf(dossier.joindre(&voisin))))
    }

    fn envoyer_un_fichier(&mut self, groupe: &[usize], rang: usize) -> Result<(), Echec> {
        // Pourquoi l'ancien est resté.
        let mut reste = None;
        let voie = self.voie(rang, &mut reste);
        if matches!(voie, Err(Panne::Introuvable)) && self.suit_son_original(rang) {
            return Err(self.renoncer(None));
        }
        let voie = voie.map_err(|panne| self.rompre(panne))?;
        let Some(mut voie) = voie else {
            self.ignorer(groupe);
            return Ok(());
        };
        let veut_remplacer = matches!(voie, Voie::Remplacer(..)) || self.attendu(rang).is_some();
        // Ce qu'en dire si son nom se révèle pris au moment d'écrire ; vaut aussi pour un renvoi.
        let mut si_repris = veut_remplacer.then_some(REPRIS);
        let mut renvoye = false;
        let (arrivee, ecrit) = loop {
            let pourquoi = match self.ecrire(rang, &voie)? {
                Some((provisoire, etat)) => {
                    let pose = self.poser(
                        rang,
                        &provisoire,
                        &etat,
                        &mut voie,
                        &mut reste,
                        &mut si_repris,
                    );
                    match pose? {
                        Pose::La(arrivee) => break (arrivee, etat),
                        Pose::Ignore => {
                            self.la.effacer(&provisoire);
                            self.ignorer(groupe);
                            return Ok(());
                        }
                        Pose::Perdu(pourquoi) => {
                            self.la.effacer(&provisoire);
                            pourquoi
                        }
                    }
                }
                None => CHANGE_TOUJOURS,
            };
            if renvoye {
                return Err(Echec::DeLui(pourquoi));
            }
            renvoye = true;
        };
        self.compter(rang, arrivee.clone(), &ecrit);
        let remplace = matches!(voie, Voie::Remplacer(..));
        self.bilan.remplaces += usize::from(remplace);
        if remplace {
            self.entamer(rang, &arrivee, false);
        }
        if let Some(la) = arrivee.parent().filter(|la| la != self.dossier(rang)) {
            (self.bilan.changes_ailleurs).push(self.envoi.vers.avec(la));
        }
        if veut_remplacer && let Some(reste) = reste {
            self.bilan.non_remplaces += 1;
            let nom = arrivee.nom().map(|nom| nom.affiche()).unwrap_or_default();
            let raison = format!("Envoyé sous le nom {} : {reste}", citer(&nom));
            self.arbre().signaler(rang, Defaut::NonRemplace, raison);
        }
        if !remplace && !self.envoi.vers.hote.est_un_telephone() {
            // Une panne ici ne change rien à ce qui est arrivé : le suivant la verra.
            let vu = self.la.session.etat_suivi(&arrivee, &self.la.jeton);
            self.compter_s_il_est_prive(vu.ok().and_then(|vu| vu.droits));
        }
        Ok(())
    }

    /// Écrit le fichier sous un nom provisoire, dans le dossier où sa `voie` le veut, et vérifie que celui de ce PC n'a pas
    /// changé pendant ce temps (R2214) ; un renvoi part d'un instantané, que rien ne change ; `None` : il a changé, et rien n'en reste.
    fn ecrire(&mut self, rang: usize, voie: &Voie) -> Result<Option<(CheminDistant, Etat)>, Echec> {
        let ici = self.a_envoyer.ici(rang);
        let illisible = |_| Echec::DeLui(Panne::SourceIllisible.phrase());
        let vu = fs::symlink_metadata(&ici).map_err(illisible)?;
        if est_en_ligne(&vu) && !self.envoi.nuage_accepte {
            return Err(Echec::DeLui(EN_LIGNE));
        }
        let renvoye = self.attendu(rang).map(|lu| lu.taille);
        let ouverte = match renvoye {
            // Personne ne l'écrit : un enregistrement à moitié fait ne prend pas la place de l'original.
            Some(_) => figer(&ici, &self.la.jeton).map_err(|e| match e {
                PasFigee::EnEcriture => Echec::DeLui(EN_ECRITURE),
                PasFigee::Retenue => Echec::DeLui(RETENUE),
                PasFigee::Arretee => self.rompre(Panne::Arretee),
                PasFigee::Rate(e) if e.kind() == io::ErrorKind::StorageFull => {
                    Echec::DeLui(PAS_DE_PLACE_ICI)
                }
                PasFigee::Rate(e) => illisible(e),
            }),
            None => fs::File::open(&ici)
                .and_then(|source| {
                    let vue = source.metadata()?;
                    Ok((source, vue))
                })
                .map_err(illisible),
        };
        let (mut source, avant) = ouverte?;
        if avant.len() == 0 && renvoye.is_some_and(|taille| taille > 0) {
            return Err(Echec::DeLui(VIDEE));
        }
        let (Voie::Neuf(arrivee) | Voie::Remplacer(arrivee, _)) = voie;
        let dossier = arrivee.parent().unwrap_or_else(CheminDistant::racine);
        let provisoire = dossier.joindre(&nom_neuf());
        let voulu = Voulu {
            modifie: date(&avant),
            droits: None,
        };
        let (faits, total) = (self.faits, self.a_envoyer.arbre.octets);
        let suivi = &mut self.suivi;
        let ecrit = self.la.session.ecrire_provisoire(
            &provisoire,
            &mut source,
            avant.len(),
            &voulu,
            &self.la.jeton,
            &mut |ecrits| suivi.passer(faits + ecrits, Some(total)),
        );
        let etat = match ecrit {
            Ok(etat) => etat,
            Err(Panne::AChange) => return Ok(None),
            // Rien d'autre n'y tiendra non plus.
            Err(Panne::PlacePleine) => {
                return Err(Echec::DeTout(Arret::Echec(PAS_DE_PLACE_LA_BAS.to_owned())));
            }
            Err(Panne::NonPrisEnCharge) => return Err(Echec::DeLui(DOSSIER_D_APPLIS)),
            Err(panne) => {
                if panne.ferme_la_session() {
                    // Son nom final n'a pas été touché : il n'est pas arrivé, sans doute possible.
                    self.la.effacer(&provisoire);
                }
                return Err(self.rompre(panne));
            }
        };
        let apres = fs::metadata(&ici).ok();
        let intact = apres.is_some_and(|apres| {
            apres.len() == avant.len() && apres.modified().ok() == avant.modified().ok()
        });
        if !intact && renvoye.is_none() {
            self.la.effacer(&provisoire);
            return Ok(None);
        }
        Ok(Some((provisoire, etat)))
    }

    /// Met le provisoire à sa place. `voie` peut changer en route : un ancien que l'hôte ne sait pas remplacer garde son nom, et
    /// `reste` dit pourquoi ; `si_repris` le dira si c'est son nom qui est pris.
    fn poser(
        &mut self,
        rang: usize,
        provisoire: &CheminDistant,
        ecrit: &Etat,
        voie: &mut Voie,
        reste: &mut Option<&'static str>,
        si_repris: &mut Option<&'static str>,
    ) -> Result<Pose, Echec> {
        let dossier = self.dossier(rang).clone();
        let nom = self.arbre().elements[rang].nom.clone();
        let premier = self.arbre().elements[rang].parent.is_none();
        let nomme = dossier.joindre(&nom);
        let mut reprises = 0;
        loop {
            if matches!(voie, Voie::Remplacer(..)) && self.attendu(rang).is_some() {
                // L'envoi a pu durer : au plus près du remplacement, est-ce toujours lui ?
                let encore = self.encore_lu(rang);
                let voisin = match encore {
                    Ok(Some(_)) => None,
                    Ok(None) => {
                        *reste = Some(CHANGE_LA_BAS);
                        Some(self.la.nom_libre(&dossier, &nom, false))
                    }
                    Err(Panne::Introuvable) if self.suit_son_original(rang) => {
                        return Err(self.renoncer(Some(provisoire)));
                    }
                    Err(Panne::Introuvable) => Some(Ok(nom.clone())),
                    Err(panne) => Some(Err(panne)),
                };
                match voisin {
                    None => {}
                    Some(Ok(nom)) => *voie = Voie::Neuf(dossier.joindre(&nom)),
                    Some(Err(panne)) => {
                        self.la.effacer(provisoire);
                        return Err(self.rompre(panne));
                    }
                }
            }
            if matches!(voie, Voie::Remplacer(..)) {
                match self.est_porte(&nom) {
                    Ok(true) => {}
                    Ok(false) if self.suit_son_original(rang) => {
                        return Err(self.renoncer(Some(provisoire)));
                    }
                    // Ce nom mène à un autre fichier, que personne n'a accepté de perdre (R2600).
                    Ok(false) => {
                        *si_repris = Some(NOM_GARDE);
                        *voie = Voie::Neuf(nomme.clone());
                    }
                    Err(panne) => {
                        self.la.effacer(provisoire);
                        return Err(self.rompre(panne));
                    }
                }
            }
            let (session, jeton) = (&mut self.la.session, &self.la.jeton);
            let (arrivee, pose) = match &*voie {
                Voie::Neuf(la) => (la.clone(), session.mettre_en_place(provisoire, la, jeton)),
                Voie::Remplacer(la, _) => (la.clone(), session.remplacer(provisoire, la, jeton)),
            };
            let Err(panne) = pose else {
                return Ok(Pose::La(arrivee));
            };
            if panne.ferme_la_session() {
                let verdict = self.la.conclure(panne, |session, jeton| {
                    match (
                        est_place(session, provisoire, &arrivee, ecrit, jeton)?,
                        &*voie,
                    ) {
                        (Some(true), _) => Ok(Some(true)),
                        (_, Voie::Remplacer(_, ancien)) => {
                            est_intact(session, &arrivee, ancien, jeton)
                        }
                        (place, _) => Ok(place),
                    }
                });
                return match verdict {
                    Verdict::Fait => Ok(Pose::La(arrivee)),
                    Verdict::PasFait => {
                        self.la.effacer(provisoire);
                        Err(self.rompre(panne))
                    }
                    Verdict::Inconnu(pourquoi) => {
                        // Le provisoire reste : il est peut-être la seule bonne copie là-bas.
                        self.bilan.ancien_en_doute = true;
                        if matches!(voie, Voie::Remplacer(..)) {
                            self.entamer(rang, &arrivee, true);
                        }
                        let pourquoi = match voie {
                            Voie::Remplacer(..) => ANCIEN_EN_DOUTE,
                            Voie::Neuf(_) => pourquoi,
                        };
                        let pourquoi = et_sa_copie(pourquoi);
                        Err(Echec::Incertain(pourquoi.into(), self.la.arret(panne)))
                    }
                };
            }
            let remplacer = matches!(voie, Voie::Remplacer(..));
            let voisin = match panne {
                Panne::AChange => return Ok(Pose::Perdu(panne.phrase())),
                // Écrit là où menait le lien de l'ancien, il se renvoie à côté du lien.
                Panne::Interne | Panne::AutreVolume if !remplacer => {
                    return Ok(Pose::Perdu(panne.phrase()));
                }
                // Pris en route, par un autre : rien ne s'écrase.
                Panne::NomPris if !remplacer && premier && reprises < REPRISES_MAX => {
                    if self.fait_ignorer(&nomme) {
                        return Ok(Pose::Ignore);
                    }
                    *reste = reste.or(*si_repris);
                    true
                }
                Panne::NonPrisEnCharge if remplacer => {
                    *reste = Some(PAS_REMPLACE_D_UN_COUP);
                    true
                }
                Panne::ProprietaireRefuse if remplacer => {
                    *reste = Some(PAS_RENDU);
                    true
                }
                Panne::Introuvable if remplacer && self.suit_son_original(rang) => {
                    return Err(self.renoncer(Some(provisoire)));
                }
                // L'ancien est parti entre-temps : sa place est libre.
                Panne::Introuvable if remplacer => false,
                _ => {
                    self.la.effacer(provisoire);
                    return Err(self.rompre(panne));
                }
            };
            reprises += 1;
            let nom = match voisin {
                true => (self.la.nom_libre(&dossier, &nom, false)).map_err(|p| self.rompre(p)),
                false => Ok(nom.clone()),
            };
            match nom {
                Ok(nom) => *voie = Voie::Neuf(dossier.joindre(&nom)),
                Err(echec) => {
                    self.la.effacer(provisoire);
                    return Err(echec);
                }
            }
        }
    }

    /// L'ancien contenu d'`arrivee` n'est plus là-bas, ou ne l'est peut-être plus (`en_doute`) : sous son nom, et là où menait son lien.
    fn entamer(&mut self, rang: usize, arrivee: &CheminDistant, en_doute: bool) {
        let nom = &self.a_envoyer.arbre.elements[rang].nom;
        let nomme = self.dossier(rang).joindre(nom);
        let ailleurs = (nomme != *arrivee).then(|| arrivee.clone());
        let entames = [nomme].into_iter().chain(ailleurs);
        let entames: Vec<_> = entames.map(|chemin| self.envoi.vers.avec(chemin)).collect();
        if en_doute {
            (self.bilan.entames_en_doute).extend_from_slice(&entames);
        }
        self.bilan.entames.extend(entames);
    }

    fn bilan(self, arret: Option<Arret>) -> Bilan {
        let arbre = self.a_envoyer.arbre;
        let incomplets = arbre.incomplets.iter();
        let incomplets = incomplets.filter(|&&rang| arbre.elements[rang].quoi != Quoi::Rate);
        Bilan {
            annulee: arret == Some(Arret::Demande),
            avance: !self.bilan.crees.is_empty(),
            distant: Some(BilanDistant {
                liens: arbre.liens,
                incomplets: incomplets.count(),
                rates: arbre.rates,
                dossiers_rates: arbre.dossiers_rates,
                manquants: arbre.manquants.into(),
                manquants_tus: arbre.manquants_tus,
                ..self.bilan
            }),
            // Un arrêt demandé n'est pas un échec : ce qui n'est pas parti est parmi les manquants.
            erreurs: match arret {
                Some(Arret::Demande) => Vec::new(),
                _ => arbre.erreurs,
            },
            ..Bilan::default()
        }
    }
}

/// Pourquoi un fichier est incertain, et à quoi se reconnaît sa copie entière.
fn et_sa_copie(pourquoi: &str) -> String {
    format!("{pourquoi} {COPIE_CACHEE}")
}

/// Un remplacement perdu n'est pas fait ; l'ancien est-il encore tel qu'avant ? `None`, sinon : un téléphone a pu le vider.
fn est_intact(
    session: &mut dyn Lointain,
    chemin: &CheminDistant,
    ancien: &Etat,
    jeton: &Jeton,
) -> Result<Option<bool>, Panne> {
    let la = session.etat_suivi(chemin, jeton)?;
    let intact = (la.genre, la.taille, la.modifie) == (ancien.genre, ancien.taille, ancien.modifie);
    Ok(intact.then_some(false))
}

/// Une mise en place, ou un remplacement, s'est perdu : est-il fait ? Le provisoire encore là, et l'arrivée libre, non ; parti,
/// avec à l'arrivée un fichier de sa taille et de sa date, oui. Les deux là, rien ne le dit : l'arrivée est peut-être vide.
pub(super) fn est_place(
    session: &mut dyn Lointain,
    provisoire: &CheminDistant,
    arrivee: &CheminDistant,
    ecrit: &Etat,
    jeton: &Jeton,
) -> Result<Option<bool>, Panne> {
    if !libre(session, provisoire, jeton)? {
        return Ok(libre(session, arrivee, jeton)?.then_some(false));
    }
    let la = session.etat_suivi(arrivee, jeton)?;
    let le_meme =
        la.genre == Genre::Fichier && (la.taille, la.modifie) == (ecrit.taille, ecrit.modifie);
    Ok(le_meme.then_some(true))
}
