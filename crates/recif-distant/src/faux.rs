//! Des hôtes en mémoire, pour les essais et le rendu : un arbre chacun, qui refuse ce qu'un vrai refuserait, et des
//! pannes à la demande. Rien n'en sort, et rien n'y dépend de l'heure.

mod arbre;
mod docker;
mod maison;
mod session;
#[cfg(test)]
mod tests;

use std::fmt;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, ThreadId};
use std::time::Duration;

use recif_core::apercu::Jeton;
use recif_core::distant::adb::DEPART;
use recif_core::distant::connus::{Identite, cles_d_hote};
use recif_core::distant::{
    Alias, CheminDistant, Etat, Genre, Hote, Multimedia, NomDistant, Panne, Place, Serie,
};
use recif_core::signes::sans_tromper;

use crate::effacement::Effaces;
use crate::ensemble::{Envoyes, Petit};
use crate::{Annuaire, Appareil, Docker, Lointain, Serveur};
use arbre::{Contenu, Noeud};
use maison::Maison;
use session::SessionFausse;

/// La date de ce que personne n'a daté, en secondes Unix : le 1er janvier 2026.
pub const DATE: i64 = 1_767_225_600;

/// Ce qui se demande à un hôte, un par fonction de [`Lointain`], et la connexion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Geste {
    Ouvrir,
    Depart,
    Lister,
    Etat,
    EtatSuivi,
    CheminReel,
    Cible,
    Lire,
    EcrireProvisoire,
    /// Avant les gestes de chacun de ses fichiers.
    EnvoyerEnsemble,
    MettreEnPlace,
    Remplacer,
    Renommer,
    CreerDossier,
    SupprimerFichier,
    SupprimerDossierVide,
    Place,
    Volume,
    EstProtege,
}

/// Ce qu'un essai a prévu pendant un geste.
type Pendant = Box<dyn FnOnce(&Faux) + Send>;

/// Ce qu'un essai fait d'un ensemble entier, et ce qu'il en dit.
type SortsPrevus = Box<dyn FnOnce(&Faux, &[Petit]) -> Envoyes + Send>;
type EffacesPrevus = Box<dyn FnOnce(&Faux, &[&CheminDistant]) -> Effaces + Send>;

#[derive(Default)]
struct Monde {
    /// Dans l'ordre où ils ont été ajoutés.
    maisons: Vec<Maison>,
    gestes: Vec<(Hote, Geste)>,
    octets_lus: u64,
    /// Les lectures en cours, et le plus qu'il y en a eu ensemble.
    lectures: usize,
    lectures_au_plus: usize,
    ouvertes: usize,
    sans_appareil: Option<Panne>,
    /// Ce PC n'a rien pour joindre un téléphone.
    sans_adb: bool,
    interface: Option<ThreadId>,
    configuration_ratee: bool,
    taille_d_un_lot: usize,
    taille_d_un_bloc: usize,
}

struct Partage {
    monde: Mutex<Monde>,
    reveil: Condvar,
}

/// Les faux hôtes ; une copie parle aux mêmes.
#[derive(Clone)]
pub struct Faux(Arc<Partage>);

impl Default for Faux {
    fn default() -> Self {
        let monde = Monde {
            taille_d_un_lot: 128,
            taille_d_un_bloc: 32 << 10,
            ..Monde::default()
        };
        Self(Arc::new(Partage {
            monde: Mutex::new(monde),
            reveil: Condvar::new(),
        }))
    }
}

impl fmt::Debug for Faux {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Faux({} hôtes)", self.monde().maisons.len())
    }
}

/// Un chemin écrit dans un essai.
///
/// # Panics
/// S'il n'en est pas un.
pub fn chemin(texte: impl AsRef<[u8]>) -> CheminDistant {
    let texte = texte.as_ref();
    CheminDistant::new(texte)
        .unwrap_or_else(|| panic!("pas un chemin : {}", String::from_utf8_lossy(texte)))
}

impl Faux {
    fn monde(&self) -> MutexGuard<'_, Monde> {
        self.0.monde.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Fait `f` de la maison de `hote`.
    ///
    /// # Panics
    /// Si l'hôte n'a pas été ajouté.
    fn chez<R>(&self, hote: &Hote, f: impl FnOnce(&mut Maison) -> R) -> R {
        let mut monde = self.monde();
        let maison = monde.maisons.iter_mut().find(|m| m.hote == *hote);
        let rendu = f(maison.expect("un hôte ajouté"));
        drop(monde);
        self.0.reveil.notify_all();
        rendu
    }

    fn ajouter(&self, hote: Hote, nom: &str, depart: &str) -> Hote {
        let maison = Maison::nouvelle(hote.clone(), nom, chemin(depart));
        self.monde().maisons.push(maison);
        hote
    }

    /// Un serveur de plus, dont le dossier de départ est `/root`.
    ///
    /// # Panics
    /// Si `alias` n'en est pas un.
    pub fn serveur(&self, alias: &str) -> Hote {
        let hote = Hote::Serveur(Alias::new(alias).expect("un alias"));
        self.ajouter(hote, alias, "/root")
    }

    pub fn multimedias(&self) -> Vec<Multimedia> {
        self.monde()
            .maisons
            .iter()
            .filter_map(|m| match &m.hote {
                Hote::Multimedia(nom) => Some(nom.clone()),
                Hote::Serveur(_) | Hote::Telephone(_) => None,
            })
            .collect()
    }

    /// Un serveur multimédia de « Ce PC », visible à partir de sa racine en lecture seule.
    ///
    /// # Panics
    /// Si le nom est impossible.
    pub fn multimedia(&self, nom: &str) -> Hote {
        let hote = Hote::Multimedia(Multimedia::new(nom).expect("un nom de serveur multimédia"));
        let hote = self.ajouter(hote, nom, "/");
        self.proteger(&hote, "/");
        hote
    }

    /// Un téléphone de plus, dont le dossier de départ est `/sdcard`.
    ///
    /// # Panics
    /// Si `serie` n'est pas un numéro de série.
    pub fn telephone(&self, serie: &str, nom: &str) -> Hote {
        let hote = Hote::Telephone(Serie::new(serie).expect("un numéro de série"));
        let hote = self.ajouter(hote, nom, DEPART);
        self.distinguer_la_casse(&hote, false);
        hote
    }
}

/// L'arbre d'un hôte, posé et relu par un essai : sans panne, sans geste compté. Les dossiers qui manquent au-dessus
/// d'un élément se font.
impl Faux {
    fn poser(&self, hote: &Hote, ou: impl AsRef<[u8]>, noeud: Noeud) {
        self.chez(hote, |maison| maison.arbre.poser(&chemin(ou), noeud));
    }

    pub fn dossier(&self, hote: &Hote, ou: impl AsRef<[u8]>) {
        self.poser(hote, ou, Noeud::dossier());
    }

    /// Un fichier, ou son nouveau contenu.
    pub fn fichier(&self, hote: &Hote, ou: impl AsRef<[u8]>, contenu: impl Into<Vec<u8>>) {
        self.poser(hote, ou, Noeud::fichier(Contenu::Octets(contenu.into())));
    }

    /// Un fichier de `taille` octets nuls, sans leur mémoire.
    pub fn gros_fichier(&self, hote: &Hote, ou: impl AsRef<[u8]>, taille: u64) {
        self.poser(hote, ou, Noeud::fichier(Contenu::Zeros(taille)));
    }

    /// Un lien ; `cible` est ce qui y est écrit, absolu ou relatif à son dossier.
    pub fn lien(&self, hote: &Hote, ou: impl AsRef<[u8]>, cible: impl Into<Vec<u8>>) {
        self.poser(hote, ou, Noeud::lien(cible.into()));
    }

    /// Une prise, un tube ou un périphérique.
    pub fn special(&self, hote: &Hote, ou: impl AsRef<[u8]>) {
        self.poser(hote, ou, Noeud::special());
    }

    /// Change ce que l'hôte dit d'un élément : sa date, ses droits, ses propriétaires.
    ///
    /// # Panics
    /// S'il n'est pas là.
    pub fn regler(&self, hote: &Hote, ou: impl AsRef<[u8]>, f: impl FnOnce(&mut Etat)) {
        self.chez(hote, |maison| {
            let noeud = maison.arbre.noeud_mut(&chemin(ou)).expect("un élément");
            f(&mut noeud.etat);
        });
    }

    /// L'hôte dit cette taille d'un fichier, quoi qu'il contienne.
    ///
    /// # Panics
    /// S'il n'est pas là.
    pub fn mentir_sur_la_taille(&self, hote: &Hote, ou: impl AsRef<[u8]>, taille: u64) {
        self.chez(hote, |maison| {
            let noeud = maison.arbre.noeud_mut(&chemin(ou)).expect("un élément");
            noeud.taille_dite = Some(taille);
        });
    }

    /// Le dossier `ou` se contient lui-même, sous ce `nom`, comme un volume monté dans lui-même.
    ///
    /// # Panics
    /// Si `nom` n'en est pas un.
    pub fn boucler(&self, hote: &Hote, ou: impl AsRef<[u8]>, nom: &str) {
        self.dossier(hote, &ou);
        let nom = NomDistant::new(nom).expect("un nom");
        self.chez(hote, |maison| maison.arbre.boucles.push((chemin(ou), nom)));
    }

    /// La liste du dossier `ou` ne finit jamais.
    pub fn lister_sans_fin(&self, hote: &Hote, ou: impl AsRef<[u8]>) {
        self.dossier(hote, &ou);
        self.chez(hote, |maison| maison.sans_fin.push(chemin(ou)));
    }

    pub fn oter(&self, hote: &Hote, ou: impl AsRef<[u8]>) {
        self.chez(hote, |maison| maison.arbre.oter(&chemin(ou)));
    }

    /// L'état d'un élément, lien non suivi ; `None` s'il n'est pas là.
    pub fn voir(&self, hote: &Hote, ou: impl AsRef<[u8]>) -> Option<Etat> {
        self.chez(hote, |maison| {
            maison.arbre.noeud(&chemin(ou)).map(Noeud::etat)
        })
    }

    /// Le contenu d'un fichier ; `None` si ce n'en est pas un.
    pub fn contenu(&self, hote: &Hote, ou: impl AsRef<[u8]>) -> Option<Vec<u8>> {
        self.chez(hote, |maison| {
            match &maison.arbre.noeud(&chemin(ou))?.contenu {
                Contenu::Octets(octets) => Some(octets.clone()),
                Contenu::Zeros(taille) => Some(vec![0; usize::try_from(*taille).ok()?]),
                Contenu::Aucun | Contenu::Cible(_) => None,
            }
        })
    }

    /// Tout ce que l'hôte porte sous sa racine, trié, un dossier finissant par `/`.
    pub fn tout(&self, hote: &Hote) -> Vec<String> {
        self.chez(hote, |maison| {
            let elements = maison.arbre.tous().skip(1);
            elements
                .map(|(chemin, noeud)| match noeud.etat.genre {
                    Genre::Dossier => format!("{}/", chemin.affiche()),
                    _ => chemin.affiche(),
                })
                .collect()
        })
    }
}

/// Les pannes, et ce qu'un essai compte.
impl Faux {
    /// Personne n'entre, pour cette raison ; `None` rouvre. Les sessions ouvertes le restent.
    pub fn fermer(&self, hote: &Hote, pourquoi: Option<Panne>) {
        self.chez(hote, |maison| maison.ferme = pourquoi);
    }

    /// L'hôte se tait : tout appel, connexion comprise, attend qu'il reparle, ou que son jeton soit périmé.
    pub fn taire(&self, hote: &Hote, muet: bool) {
        self.chez(hote, |maison| maison.muet = muet);
    }

    /// L'hôte qui porte ce nom.
    pub fn nomme(&self, nom: &str) -> Option<Hote> {
        let monde = self.monde();
        let maison = monde.maisons.iter().find(|m| m.nom == nom);
        maison.map(|maison| maison.hote.clone())
    }

    pub fn se_tait(&self, hote: &Hote) -> bool {
        let monde = self.monde();
        monde.maisons.iter().any(|m| m.hote == *hote && m.muet)
    }

    /// Le serveur a aussi ces alias-là, qui mènent au même compte.
    ///
    /// # Panics
    /// Si l'un d'eux n'en est pas un.
    pub fn aussi_nomme(&self, hote: &Hote, autres: &[&str]) {
        let autres = autres.iter().map(|a| Alias::new(a).expect("un alias"));
        self.chez(hote, |maison| maison.autres = autres.collect());
    }

    /// Le compte de ce serveur, et sa clé d'hôte.
    pub fn identifier(&self, hote: &Hote, compte: &str, cle: &str) {
        let identite = Identite {
            compte: Some(compte.to_owned()),
            cles: cles_d_hote(&format!("x essai {cle}"), "x"),
        };
        self.chez(hote, |maison| maison.identite = identite);
    }

    /// La prochaine lecture de la configuration panique, une fois.
    pub fn rater_la_configuration(&self) {
        self.monde().configuration_ratee = true;
    }

    /// Le prochain `geste` échoue ainsi, une fois.
    pub fn rater(&self, hote: &Hote, geste: Geste, panne: Panne) {
        self.chez(hote, |maison| maison.pannes.push((geste, panne)));
    }

    /// Fait `f` pendant le prochain `geste` : une fois un premier bloc passé pour une lecture ou une écriture, juste avant
    /// que l'hôte ne le fasse pour les autres.
    pub fn pendant(&self, hote: &Hote, geste: Geste, f: impl FnOnce(&Self) + Send + 'static) {
        self.chez(hote, |maison| maison.pendant.push((geste, Box::new(f))));
    }

    /// Mène le prochain ensemble à la place de l'hôte : comme un vrai, il peut laisser plusieurs fichiers en doute à la fois.
    pub fn mener_l_ensemble(
        &self,
        hote: &Hote,
        f: impl FnOnce(&Self, &[Petit]) -> Envoyes + Send + 'static,
    ) {
        self.chez(hote, |maison| maison.ensemble = Some(Box::new(f)));
    }

    /// De même, la prochaine suppression de plusieurs fichiers ; chacun a déjà été jugé.
    pub fn mener_la_suppression(
        &self,
        hote: &Hote,
        f: impl FnOnce(&Self, &[&CheminDistant]) -> Effaces + Send + 'static,
    ) {
        self.chez(hote, |maison| maison.suppression = Some(Box::new(f)));
    }

    /// Ce chemin, et tout ce qu'il contient, se refuse : [`Panne::DroitRefuse`].
    pub fn interdire(&self, hote: &Hote, ou: impl AsRef<[u8]>) {
        self.chez(hote, |maison| maison.interdits.push(chemin(ou)));
    }

    /// Ce dossier et ce qu'il contient se lisent, mais rien ne s'y crée, ne s'y renomme ni ne s'y efface :
    /// [`Panne::DroitRefuse`].
    pub fn proteger(&self, hote: &Hote, ou: impl AsRef<[u8]>) {
        self.chez(hote, |maison| maison.proteges.push(chemin(ou)));
    }

    /// L'hôte distingue `A` de `a`, ou non : partout chez un serveur, sous `/sdcard` seulement chez un téléphone. Au départ, un
    /// serveur le fait ; un téléphone, non.
    pub fn distinguer_la_casse(&self, hote: &Hote, oui: bool) {
        let ici = match hote {
            Hote::Serveur(_) | Hote::Multimedia(_) => CheminDistant::racine(),
            Hote::Telephone(_) => chemin(DEPART),
        };
        self.chez(hote, |maison| {
            maison.arbre.sans_casse = (!oui).then_some(ici)
        });
    }

    /// La prochaine liste remet `elements` éléments, puis échoue ainsi.
    pub fn couper_la_liste_apres(&self, hote: &Hote, elements: usize, panne: Panne) {
        self.chez(hote, |maison| maison.liste_coupee = Some((elements, panne)));
    }

    /// Le fil qui appelle ceci est celui de l'interface : tout ce qui s'y demande ensuite, liste des serveurs comprise,
    /// panique. Un vrai hôte l'y figerait.
    pub fn jamais_sur_ce_fil(&self) {
        self.monde().interface = Some(thread::current().id());
    }

    /// Un volume à part : rien n'en sort, ni n'y entre, par un renommage.
    pub fn monter(&self, hote: &Hote, ou: impl AsRef<[u8]>) {
        self.dossier(hote, &ou);
        self.chez(hote, |maison| maison.volumes.push(chemin(ou)));
    }

    /// L'hôte ne rend plus un fichier remplacé à son propriétaire.
    pub fn refuser_le_proprietaire(&self, hote: &Hote) {
        self.chez(hote, |maison| maison.proprietaire_refuse = true);
    }

    /// L'hôte ne sait pas remplacer d'un coup (`posix-rename` absent).
    pub fn sans_remplacement(&self, hote: &Hote) {
        self.chez(hote, |maison| maison.sans_remplacement = true);
    }

    /// La session se coupe après `octets` octets lus ou écrits, une fois.
    pub fn couper_apres(&self, hote: &Hote, octets: u64) {
        self.chez(hote, |maison| maison.avant_la_coupure = Some(octets));
    }

    /// La place que dit l'hôte ; au-delà de ce qui est libre, il refuse.
    pub fn poser_la_place(&self, hote: &Hote, place: Option<Place>) {
        self.chez(hote, |maison| maison.place = place);
    }

    /// Chercher les téléphones échoue ainsi.
    pub fn sans_appareil(&self, panne: Option<Panne>) {
        self.monde().sans_appareil = panne;
    }

    /// Ce PC a de quoi joindre un téléphone, ou non.
    pub fn avec_adb(&self, oui: bool) {
        self.monde().sans_adb = !oui;
    }

    pub fn par_lots_de(&self, elements: usize) {
        self.monde().taille_d_un_lot = elements.max(1);
    }

    pub fn par_blocs_de(&self, octets: usize) {
        self.monde().taille_d_un_bloc = octets.max(1);
    }

    /// Combien de fois `geste` a été demandé, à tous les hôtes, même en vain.
    pub fn compte(&self, geste: Geste) -> usize {
        self.gestes().iter().filter(|(_, g)| *g == geste).count()
    }

    /// Tout ce qui a été demandé, dans l'ordre.
    pub fn gestes(&self) -> Vec<(Hote, Geste)> {
        self.monde().gestes.clone()
    }

    pub fn octets_lus(&self) -> u64 {
        self.monde().octets_lus
    }

    /// Le plus de fichiers qui se soient lus en même temps.
    pub fn lectures_a_la_fois(&self) -> usize {
        self.monde().lectures_au_plus
    }

    /// Les sessions qui n'ont pas été lâchées.
    pub fn sessions_ouvertes(&self) -> usize {
        self.monde().ouvertes
    }
}

impl Faux {
    /// Ce par quoi tout geste commence : il se compte, attend un hôte muet, puis échoue s'il le doit.
    fn commencer(&self, hote: &Hote, geste: Geste, jeton: &Jeton) -> Result<(), Panne> {
        self.pas_sur_l_interface();
        self.monde().gestes.push((hote.clone(), geste));
        self.ecouter(hote, jeton)?;
        if !matches!(geste, Geste::Lire | Geste::EcrireProvisoire) {
            self.interrompre(hote, geste);
        }
        self.chez(hote, |maison| {
            match maison.pannes.iter().position(|(g, _)| *g == geste) {
                Some(rang) => Err(maison.pannes.remove(rang).1),
                None => Ok(()),
            }
        })
    }

    fn pas_sur_l_interface(&self) {
        let interface = self.monde().interface;
        assert!(
            interface != Some(thread::current().id()),
            "un hôte distant se demande sur le fil de l'interface"
        );
    }

    /// Attend tant que l'hôte se tait.
    fn ecouter(&self, hote: &Hote, jeton: &Jeton) -> Result<(), Panne> {
        let mut monde = self.monde();
        loop {
            if jeton.perime() {
                return Err(Panne::Arretee);
            }
            if !monde.maisons.iter().any(|m| m.hote == *hote && m.muet) {
                return Ok(());
            }
            // Rien ne réveille un jeton périmé : on le regarde.
            let attente = (self.0.reveil).wait_timeout(monde, Duration::from_millis(5));
            monde = attente.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Ce qu'un essai a prévu pendant `geste`.
    fn interrompre(&self, hote: &Hote, geste: Geste) {
        let prevu = self.chez(hote, |maison| {
            let rang = maison.pendant.iter().position(|(g, _)| *g == geste)?;
            Some(maison.pendant.remove(rang).1)
        });
        // Hors du verrou : il change l'arbre.
        if let Some(prevu) = prevu {
            prevu(self);
        }
    }
}

impl Annuaire for Faux {
    fn serveurs(&self) -> Vec<Serveur> {
        self.pas_sur_l_interface();
        let ratee = std::mem::take(&mut self.monde().configuration_ratee);
        assert!(!ratee, "la configuration ratée d'un essai");
        let monde = self.monde();
        let serveurs = monde.maisons.iter().filter_map(|m| match &m.hote {
            Hote::Serveur(alias) => Some(Serveur {
                alias: alias.clone(),
                autres: m.autres.clone(),
                identite: m.identite.clone(),
            }),
            Hote::Telephone(_) | Hote::Multimedia(_) => None,
        });
        serveurs.collect()
    }

    fn sait_joindre_un_telephone(&self) -> bool {
        self.pas_sur_l_interface();
        !self.monde().sans_adb
    }

    fn telephones(&self, _: bool, jeton: &Jeton) -> Result<Vec<Appareil>, Panne> {
        self.pas_sur_l_interface();
        if jeton.perime() {
            return Err(Panne::Arretee);
        }
        let monde = self.monde();
        if let Some(panne) = monde.sans_appareil {
            return Err(panne);
        }
        let appareils = monde.maisons.iter().filter_map(|m| match &m.hote {
            Hote::Serveur(_) | Hote::Multimedia(_) => None,
            Hote::Telephone(serie) => Some(Appareil {
                serie: serie.clone(),
                nom: sans_tromper(&m.nom).into_owned(),
                panne: m.ferme,
            }),
        });
        let appareils: Vec<_> = appareils.collect();
        match appareils.is_empty() {
            true => Err(Panne::AucunAppareil),
            false => Ok(appareils),
        }
    }

    fn ouvrir(&self, hote: &Hote, jeton: &Jeton) -> Result<Box<dyn Lointain>, Panne> {
        if !self.monde().maisons.iter().any(|m| m.hote == *hote) {
            return Err(match hote {
                Hote::Serveur(_) | Hote::Multimedia(_) => Panne::Injoignable,
                Hote::Telephone(_) => Panne::TelephoneParti,
            });
        }
        self.commencer(hote, Geste::Ouvrir, jeton)?;
        self.chez(hote, |maison| maison.ferme.map_or(Ok(()), Err))?;
        Ok(Box::new(SessionFausse::nouvelle(
            self.clone(),
            hote.clone(),
        )))
    }

    fn docker(&self) -> &dyn Docker {
        self
    }
}
