//! Parler à un hôte distant : un serveur, en SFTP par le `ssh.exe` de Windows (R2203), ou un téléphone, par le serveur
//! adb de ce PC (R2208).
//!
//! L'appli ne connaît que deux traits : [`Annuaire`], qui dit quels hôtes il y a et les joint, et [`Lointain`], une
//! session ouverte. [`Vrais`] les tient pour de bon ; [`Faux`], en mémoire, pour les essais et le rendu.
//!
//! Tout y est bloquant, et ne se fait donc jamais sur le fil de l'interface.

mod adb;
mod carnet;
mod docker;
mod dossier;
mod effacement;
mod ensemble;
pub mod faux;
pub mod installation;
mod provisoire;
mod sftp;
mod ssh;
mod vrais;

use std::io::Read;
use std::ops::ControlFlow;

use recif_core::apercu::Jeton;
use recif_core::distant::connus::Identite;
use recif_core::distant::{Alias, CheminDistant, EntreeDistante, Etat, Hote, Place, Serie, Voulu};

pub use adb::jumelage;
pub use docker::Docker;
pub use dossier::{Contenu, Suppression, effacer, recenser};
pub use effacement::{Efface, Effaces, Juger};
pub use ensemble::{Envoyes, FICHIERS_MAX, OCTETS_MAX, Petit, Sort, TAILLE_MAX};
pub use faux::Faux;
pub use recif_core::distant::Panne;
#[cfg(any(test, feature = "garde-essais"))]
pub use vrais::HoteDEssai;
pub use vrais::Vrais;

/// Un serveur à montrer. Deux alias de mêmes adresse, port et compte n'en font qu'un (R2202).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Serveur {
    pub alias: Alias,
    pub autres: Vec<Alias>,
    pub identite: Identite,
}

/// Un téléphone que le serveur adb connaît.
#[derive(Clone, PartialEq, Eq)]
pub struct Appareil {
    pub serie: Serie,
    /// Le nom à montrer (« Téléphone d'essai »), que le téléphone choisit : déjà passé par
    /// [`sans_tromper`](recif_core::signes::sans_tromper).
    pub nom: String,
    /// Pourquoi il n'est pas prêt : pas autorisé, hors ligne…
    pub panne: Option<Panne>,
}

/// Sans son nom, qui peut être celui de son propriétaire.
impl std::fmt::Debug for Appareil {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Appareil({:?})", self.panne)
    }
}

/// Les hôtes que l'on peut joindre, et comment. Se partage entre les fils.
pub trait Annuaire: Send + Sync {
    /// Ceux de `~/.ssh/config`, dans son ordre, relu à chaque fois ; aucun si elle est absente ou illisible. Ne joint
    /// personne.
    fn serveurs(&self) -> Vec<Serveur>;

    /// Vrai si ce PC a de quoi joindre un téléphone : `adb.exe`, ou son serveur qui tourne déjà. Lit le disque.
    fn sait_joindre_un_telephone(&self) -> bool;

    /// Les téléphones joints à ce PC. `sur_un_geste` : l'utilisateur vient de le demander, et le serveur adb se démarre
    /// donc s'il ne tourne pas ; sinon, [`Panne::AucunAppareil`] (R2208).
    fn telephones(&self, sur_un_geste: bool, jeton: &Jeton) -> Result<Vec<Appareil>, Panne>;

    /// Ouvre une session neuve. Combien, et pendant combien de temps, c'est à l'appelant (R2207) ; lâchée, elle se
    /// ferme.
    fn ouvrir(&self, hote: &Hote, jeton: &Jeton) -> Result<Box<dyn Lointain>, Panne>;

    /// Le Docker des serveurs. Ne joint personne ; ses demandes ont leurs propres connexions (R2566).
    fn docker(&self) -> &dyn Docker;
}

/// Une session ouverte chez un hôte. Un appel à la fois.
///
/// Partout :
/// - un `jeton` périmé rend la main sans tarder, par [`Panne::Arretee`], même si l'hôte se tait ;
/// - après une panne qui [ferme la session](Panne::ferme_la_session), tout autre appel rend [`Panne::Coupee`] ;
/// - un dossier du chemin qui est un lien se suit ; le dernier segment, seulement là où c'est dit ;
/// - suivre un dernier segment qui est un lien cassé, ou en boucle, rend [`Panne::LienSansFin`] : le lien, lui, est là ;
/// - rien ne s'écrase jamais, sauf par [`Self::remplacer`] ;
/// - ce que l'hôte a écrit d'une erreur ne sort pas d'ici.
///
/// Pour ce qui change l'hôte :
/// - une panne qui ne ferme pas la session est un refus : tout ce qui porte un nom final est resté tel quel. Une fois le geste parti,
///   un renommage, une mise en place ou un remplacement ne se dit refusé que si l'arrivée a été relue, et trouvée intacte ;
/// - celle qui la ferme ([`Panne::ferme_la_session`]) ne dit pas si c'est fait, [`Panne::Incertaine`] comprise, où l'hôte a
///   répondu : une session neuve est à relire avant de recommencer ;
/// - `Ok` dit que le geste s'est fait, et rien de ce qu'un autre a pu changer aussitôt après ;
/// - arrêté avant que rien ne parte, un geste rend [`Panne::Arretee`] ; après, il finit. Un hôte trop lent à le dire rend alors
///   [`Panne::Muet`], qui ferme la session : à qui vient d'arrêter, ce n'est pas un lieu en panne.
pub trait Lointain: Send {
    /// Où mène un clic sur cet hôte : le dossier du compte d'un serveur, `/sdcard` d'un téléphone.
    fn depart(&mut self, jeton: &Jeton) -> Result<CheminDistant, Panne>;

    /// Remet ce que contient `dossier` (un lien vers un dossier se suit), par lots, dans l'ordre de l'hôte. `.` et `..`
    /// n'en sont jamais ; tout autre nom impossible arrête la lecture, [`Panne::NomImpossible`] (R2219). Un lot qui rend
    /// `Break` l'arrête aussi : [`Panne::Arretee`]. Ce qui a été remis avant une panne l'a été pour de bon.
    fn lister(
        &mut self,
        dossier: &CheminDistant,
        jeton: &Jeton,
        lot: &mut dyn FnMut(Vec<EntreeDistante>) -> ControlFlow<()>,
    ) -> Result<(), Panne>;

    /// L'état de l'élément lui-même, même d'un lien.
    fn etat(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Etat, Panne>;

    /// L'état de ce à quoi mène `chemin`, tous les liens suivis.
    fn etat_suivi(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Etat, Panne>;

    /// Le chemin réel de `chemin`, tous les liens suivis.
    fn chemin_reel(
        &mut self,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<CheminDistant, Panne>;

    /// Ce qui est écrit dans le lien `chemin`, cassé ou non : pour l'écran seulement, par
    /// [`noms::montrer`](recif_core::distant::noms::montrer).
    fn cible(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Vec<u8>, Panne>;

    /// Remet les octets d'un fichier (un lien se suit), dans l'ordre, `au_plus` ce nombre ; rend combien. Un bloc qui rend
    /// `Break` arrête la lecture : [`Panne::Arretee`]. Un fichier qui n'en est pas un ne se lit pas : [`Panne::PasUnFichier`]
    /// (R2220). Un fichier qui finit avant la taille qu'il dit n'est pas une panne ici (`/proc` ment) : c'est à l'appelant de
    /// comparer le nombre rendu à cette taille, et l'état d'avant à celui d'après (R2214).
    fn lire(
        &mut self,
        chemin: &CheminDistant,
        au_plus: Option<u64>,
        jeton: &Jeton,
        bloc: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
    ) -> Result<u64, Panne>;

    /// Écrit tout `source`, `taille` octets, sous un nom provisoire que rien ne porte ; `avance` reçoit le nombre d'octets
    /// écrits en tout. `provisoire` doit en être un ([`CheminDistant::est_provisoire`]), sinon [`Panne::Interne`], sans rien
    /// demander à l'hôte : c'est la garde de R2210. Rend l'état relu à l'arrivée, dont la taille est alors la bonne.
    ///
    /// Chez un serveur, il n'est lisible que de son compte, et les droits voulus ne se posent qu'à [`Self::mettre_en_place`] :
    /// l'état rendu ne les montre pas. Un téléphone donne à tous ceux du propriétaire (`0600` y devient `0666`), sauf dans
    /// `/sdcard`, où il impose les siens : rien ne s'y garde secret.
    ///
    /// Il s'inscrit au carnet des provisoires avant l'envoi, et s'en raye une fois effacé ou à sa place.
    ///
    /// À placer, ou à effacer, avant d'envoyer le suivant : chez un serveur, chacun reste ouvert jusque-là, et un hôte n'en tient
    /// qu'un nombre limité (souvent 1 024). Au-delà, il refuse sans dire pourquoi.
    ///
    /// Chez un téléphone, rien ne s'envoie dans `Android/data`, `obb` et `media` : [`Panne::NonPrisEnCharge`], avant le premier octet.
    ///
    /// Une panne efface le provisoire, sauf si la session est morte : il reste alors là-bas (R2213). `source` plus courte
    /// ou plus longue que prévu : [`Panne::AChange`] ; illisible : [`Panne::SourceIllisible`].
    fn ecrire_provisoire(
        &mut self,
        provisoire: &CheminDistant,
        source: &mut dyn Read,
        taille: u64,
        voulu: &Voulu,
        jeton: &Jeton,
        avance: &mut dyn FnMut(u64),
    ) -> Result<Etat, Panne>;

    /// Donne à un provisoire son nom, qui doit être libre : [`Panne::NomPris`] sinon, et ses droits. C'est à la session qui l'a
    /// écrit de le faire, sous le même chemin : [`Panne::Interne`] d'une autre, qui ne peut que l'effacer. Après un refus, le
    /// provisoire reste : l'appelant lui donne un autre nom, ou l'efface. Il ne peut plus que s'effacer :
    /// - [`Panne::AChange`] : un remplacement manqué lui a laissé les droits de l'ancien ; il faut l'envoyer de nouveau ;
    /// - [`Panne::Interne`] : l'hôte a refusé de le refermer juste avant, et n'a donc peut-être pas tout pris.
    ///
    /// L'hôte peut refuser ses droits : c'est `Ok` quand même, et il reste lisible de son seul compte. [`Self::etat`] le dit.
    fn mettre_en_place(
        &mut self,
        provisoire: &CheminDistant,
        arrivee: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne>;

    /// Envoie ensemble de petits fichiers d'un même dossier ([`FICHIERS_MAX`], [`TAILLE_MAX`] et [`OCTETS_MAX`] au plus), chacun sous un
    /// nom qui doit être libre : ce que font [`Self::ecrire_provisoire`] puis [`Self::mettre_en_place`], avec les mêmes promesses pour
    /// chacun. Un refus n'arrête que le sien.
    ///
    /// Arrêté, plus rien ne part vers sa place, et ce qui n'y est pas s'efface. Une panne qui ferme la session laisse là-bas les
    /// provisoires de tous ceux qui n'y sont pas : le carnet les a.
    fn envoyer_ensemble(&mut self, petits: &[Petit], jeton: &Jeton) -> Envoyes {
        ensemble::un_par_un(self, petits, jeton)
    }

    /// Met un provisoire à la place du fichier `arrivee`, d'un coup, avec les droits et les propriétaires de l'ancien
    /// (R2215). Un lien se remplace à sa cible : le provisoire doit être dans le dossier de celle-ci (voir
    /// [`Self::chemin_reel`]), sinon [`Panne::Interne`] ; de même s'il n'est pas de cette session. La taille et la date restent
    /// celles que son écriture a rendues.
    ///
    /// Chez un téléphone, là où `rename` refuserait le nouveau (un dossier venu de chez une appli) : [`Panne::NonPrisEnCharge`], sans
    /// avoir approché de l'ancien. Après une panne qui ferme la session, le nouveau peut y porter un second nom provisoire : le carnet
    /// le connaît, et l'envoi suivant dans ce dossier l'efface.
    ///
    /// Après un refus, l'ancien a été relu intact et le provisoire reste. [`Panne::AChange`] : une mise en place ou un remplacement
    /// manqué l'a refermé, et il ne peut plus recevoir les droits de l'ancien ; il faut l'envoyer de nouveau.
    ///
    /// L'ancien emporte ce que ces hôtes ne disent pas : ses autres noms (liens durs), qui gardent l'ancien contenu, ses droits
    /// étendus (ACL) et ses attributs étendus.
    fn remplacer(
        &mut self,
        provisoire: &CheminDistant,
        arrivee: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne>;

    /// Renomme, ou déplace dans le même volume. `vers` déjà pris : [`Panne::NomPris`], même pour un dossier vide, et même
    /// par `de`, là où la casse ne se distingue pas : changer la seule casse d'un nom passe par un autre, sans avoir
    /// regardé `vers` : un téléphone le garderait pris. Autre
    /// volume : [`Panne::AutreVolume`]. Un dossier ou un lien ne quitte ni ne gagne le premier niveau : [`Panne::PremierNiveau`]
    /// (R2216), car il n'en reviendrait pas ; un fichier, si.
    ///
    /// Chez un téléphone, rien n'entre dans `Android/data`, `obb` et `media`, n'en sort, ni n'y change de dossier, même si le
    /// volume est le même : [`Panne::AutreVolume`]. `Android`, ces dossiers et tout ce qu'ils portent ne changent pas non plus de nom
    /// sur place : [`Panne::NonPrisEnCharge`]. Y créer un dossier et y effacer restent permis.
    fn renommer(
        &mut self,
        de: &CheminDistant,
        vers: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne>;

    /// Créé au premier niveau, il ne s'efface plus d'ici.
    fn creer_dossier(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<(), Panne>;

    /// Efface pour de bon tout ce qui n'est pas un dossier ; un lien, jamais sa cible. Un lien de premier niveau reste :
    /// [`Panne::PremierNiveau`].
    fn supprimer_fichier(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<(), Panne>;

    /// Combien de fichiers [`Self::supprimer_fichiers`] gagne à recevoir : un seul, si rien ne s'y regroupe.
    fn suppressions_a_la_fois(&self) -> usize {
        1
    }

    /// Efface plusieurs fichiers : ce que fait [`Self::supprimer_fichier`], avec les mêmes promesses pour chacun. Un refus n'arrête que le
    /// sien. `juger` voit chacun tel qu'il est là-bas, juste avant.
    fn supprimer_fichiers(
        &mut self,
        chemins: &[&CheminDistant],
        juger: Option<&mut Juger>,
        jeton: &Jeton,
    ) -> Effaces {
        effacement::un_par_un(self, chemins, juger, jeton)
    }

    /// Efface un dossier vide, qui n'est ni un lien ni de premier niveau.
    fn supprimer_dossier_vide(
        &mut self,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne>;

    /// La place du volume qui porte `dossier` ; `None` si l'hôte ne la dit pas.
    fn place(&mut self, dossier: &CheminDistant, jeton: &Jeton) -> Result<Option<Place>, Panne>;

    /// Un numéro propre au volume qui porte `dossier` ; `None` si l'hôte ne le dit pas. Un même disque monté à deux endroits n'en
    /// a qu'un.
    fn volume(&mut self, _dossier: &CheminDistant, _jeton: &Jeton) -> Result<Option<u64>, Panne> {
        Ok(None)
    }

    /// Vrai si `dossier`, un vrai chemin, ne se change pas d'ici (R2216).
    fn est_protege(&mut self, dossier: &CheminDistant, _jeton: &Jeton) -> Result<bool, Panne> {
        Ok(dossier.est_de_premier_niveau())
    }
}
