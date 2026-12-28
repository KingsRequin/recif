//! L'extérieur fictif : des disques et des variables fixes, un presse-papiers en mémoire, des
//! opérations simulées, ou réelles dans le seul dossier d'un test, et des programmes, des menus
//! de Windows et des glisser notés sans être lancés, montrés ni partis (voir `super`).

mod ailleurs;
mod lectures;
mod lien;
#[cfg(test)]
mod mi_chemin;
mod recherche;
mod reglages;
mod simulation;
mod tailles;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use recif_apercu::office::Tapee;
use recif_apercu::processus::Lancer;
#[cfg(test)]
use recif_apercu::processus::essais::en_fil;
use recif_core::annulation::{ALaCorbeille, Faite};
use recif_core::chemin::{CleDeChemin, memes_chemins};
use recif_core::depot::EffetsDepot;
use recif_core::entree::Entree;
use recif_core::projet::Projet;
use recif_distant::Faux;
use recif_lien::pose::Etat;

use recif_sys::disques::{Disque, GenreDisque};
use recif_sys::donnees::{ErreurPressePapiers, Fichiers};
use recif_sys::glisser::{Depart, IssueDuGlisser};
use recif_sys::menu_windows::{self, Choix};
use recif_sys::operations::{
    self, Annulation, Avancee, Bilan, BilanDArchive, Demande, Garants, Options, Retenue,
};
use recif_sys::ouvrir::Absent;

use lectures::{LectureRetenue, RelectureRetenue, TemoinsRetenus};
use lien::DemandeRetenue;
#[cfg(test)]
use mi_chemin::MiChemin;
pub use recherche::{LancementRetenu, RechercheRetenue};
use reglages::FauxReglages;
use simulation::{Simulee, bilan_simule};
pub use tailles::TaillesRetenues;

use super::archives::{self, Accords};
use super::boites::BoitesFictives;
use super::corbeille::FausseCorbeille;
use super::distants;
use super::jeux::JeuxFictifs;
use super::muet::Muet;
use super::programmes::avis_d_echec;
use super::{Issue, LectureDuPressePapiers, OrdreLecteur, OrdreOffice, Programme, Relu};
#[cfg(test)]
use crate::incidents::boucle_d_essai;
use crate::journal;
use crate::liaison::depot::Lache;
use crate::maj;
use crate::ouvriers::parcours::BilanDuParcours;
use crate::ouvriers::recherche::Sans;

/// Un gigaoctet, à la façon des tailles montrées (1024³).
const GO: u64 = 1 << 30;

/// L'erreur d'un lancement du fictif en panne, que dit son avis.
const PANNE_DE_LANCEMENT: &str = "panne simulée";

/// Les opérations du fictif.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Operations {
    /// Rien ne touche au disque : la demande est notée et un bilan rendu (rendu, tests qui n'ont
    /// pas besoin du disque).
    #[default]
    Simulees,
    /// Le vrai moteur de Windows, sans fenêtre et sous le garde-fou des essais, dans le seul
    /// dossier `racine` d'un test.
    Reelles { racine: PathBuf },
}

/// Ce que répond l'extérieur fictif.
#[derive(Debug)]
pub struct Fictif {
    /// Les disques, par lettre, avec leur espace.
    pub disques: RefCell<Vec<Disque>>,
    /// Les variables d'environnement que les favoris développent (`USERPROFILE`).
    pub variables: Vec<(String, String)>,
    /// Le `LOCALAPPDATA` d'un rendu.
    pub local: RefCell<Option<PathBuf>>,
    /// Les opérations : simulées, ou réelles dans le dossier d'un test.
    pub operations: RefCell<Operations>,
    /// Les fichiers du presse-papiers, s'il en porte.
    pub presse_papiers: RefCell<Option<Fichiers>>,
    /// Le format des lieux distants, sur le même presse-papiers.
    pub poses: RefCell<Option<Vec<u8>>>,
    /// Ce que Récif y a écrit en dernier.
    pub(super) poses_a_nous: RefCell<Option<Vec<u8>>>,
    /// Le glisser qui vient de finir a été lâché sur un autre programme.
    pub lache_dehors: Cell<bool>,
    /// L'effet que la cible d'un glisser dit avoir fait.
    pub effet_du_glisser: Cell<EffetsDepot>,
    /// Les noms que Récif a donnés aux derniers fichiers posés.
    pub noms_poses: RefCell<Vec<OsString>>,
    /// Le texte du presse-papiers, s'il en porte.
    pub texte: RefCell<Option<OsString>>,
    /// Tant qu'elle est posée, chaque lecture et chaque écriture du presse-papiers échoue ainsi.
    pub panne: RefCell<Option<ErreurPressePapiers>>,
    /// Simulées : tout ce qui a été demandé, dans l'ordre.
    pub demandes: RefCell<Vec<Demande>>,
    /// Celles qui ont consulté les extensions de copie (`Options::avec_extensions`), dans l'ordre.
    pub avec_extensions: RefCell<Vec<Demande>>,
    /// Celles qui n'effacent jamais rien pour de bon (`Options::corbeille_ou_rien`), dans l'ordre.
    pub corbeille_ou_rien: RefCell<Vec<Demande>>,
    /// Leurs garants (`Options::garants`), dans le même ordre.
    pub garants: RefCell<Vec<Garants>>,
    /// Où chaque annulation peut finir de fondre un élément (`Options::en_deux`), dans l'ordre.
    pub en_deux: RefCell<Vec<HashSet<CleDeChemin>>>,
    /// Simulées : les bilans à rendre, dans l'ordre ; sans bilan donné, l'opération a tout fait
    /// (bilan calculé depuis la demande, sans toucher au disque).
    pub bilans: RefCell<VecDeque<Bilan>>,
    /// Simulées : ce que les prochaines archives menées diront d'elles, dans l'ordre ; celle à qui il manque quelque chose ne
    /// fait rien.
    pub archives: RefCell<VecDeque<BilanDArchive>>,
    /// Le mot de passe donné à chacune, tel que `Debug` le montre.
    pub secrets: RefCell<Vec<String>>,
    /// Tant que vrai, une opération reste en cours jusqu'à [`Fictif::finir`] ; réelle, elle ne touche
    /// à rien d'ici là.
    pub retenir: Cell<bool>,
    /// Réelles : un conflit remplace le fichier déjà là, au lieu de renommer le nouveau venu.
    pub remplacer: Cell<bool>,
    /// Tant que vrai, une lecture du presse-papiers attend [`Fictif::finir_les_lectures`].
    pub retenir_les_lectures: Cell<bool>,
    /// Tant que vrai, les témoins d'une suppression attendent [`Fictif::finir_les_temoins`].
    pub retenir_les_temoins: Cell<bool>,
    /// Tant que vrai, une relecture d'éléments attend [`Fictif::finir_les_relectures`] ; ce qu'elle rend
    /// est lu avant.
    pub retenir_les_relectures: Cell<bool>,
    /// Les disques qui dorment, comme les nomme [`volume_de`](crate::ouvriers::volume_de).
    pub endormis: RefCell<HashSet<OsString>>,
    /// Des éléments inventés qu'une relecture dit présents.
    pub presents: RefCell<HashMap<PathBuf, Entree>>,
    /// Les relectures d'éléments demandées, dans l'ordre.
    pub relectures_demandees: RefCell<Vec<Vec<PathBuf>>>,
    /// Tant que vrai, un coup d'œil aux projets attend [`Fictif::finir_les_regards`].
    pub retenir_les_regards: Cell<bool>,
    /// Les dossiers regardés, une liste par demande, dans l'ordre.
    pub projets_regardes: RefCell<Vec<Vec<PathBuf>>>,
    /// Les dossiers lus, et surveillés le plus souvent, dans l'ordre : la lecture, elle, se fait pour de bon.
    pub dossiers_lus: RefCell<Vec<PathBuf>>,
    /// Ce qu'Everything connaît : des éléments nommés par leur chemin entier, ceux de
    /// [`Endroit::Technique`] à part.
    pub indexes: RefCell<Vec<Entree>>,
    /// Ce qu'un étage en rend au plus ; tout, sans lui.
    pub trouves_au_plus: Cell<Option<usize>>,
    /// Pourquoi Everything ne répond pas ; « Ici » trouve alors les mêmes éléments en les lisant.
    pub sans_everything: Cell<Option<Sans>>,
    /// Comment finit un tel parcours.
    pub parcours: Cell<BilanDuParcours>,
    /// Les lancements d'Everything demandés, dans l'ordre : notés, jamais faits.
    pub lancements_d_everything: RefCell<Vec<LancementRetenu>>,
    /// Tant que vrai, une recherche attend sa réponse dans [`Fictif::recherches`].
    pub retenir_les_recherches: Cell<bool>,
    /// Les recherches retenues, dans l'ordre.
    pub recherches: RefCell<Vec<RechercheRetenue>>,
    /// Tant que vrai, une demande de tailles attend sa réponse dans [`Fictif::tailles_demandees`].
    pub retenir_les_tailles: Cell<bool>,
    /// Les demandes de tailles retenues, dans l'ordre.
    pub tailles_demandees: RefCell<Vec<TaillesRetenues>>,
    /// Simulées : tant que vrai, une opération ne peut pas commencer (comme un fil d'opération
    /// que Windows refuse de créer) : rien n'est noté ni fait.
    pub refuser: Cell<bool>,
    /// Réelles : chaque élément mis à la corbeille par une opération ou un inverse, rangé avant
    /// que le bilan ne soit rendu (le ramasseur des tests les en retire).
    pub corbeille: Arc<Mutex<Vec<ALaCorbeille>>>,
    /// Réelles : un ramasseur a été pris. Sans lui, rien ne va dans la corbeille de Windows.
    ramassee: Cell<bool>,
    /// La corbeille que montre l'appli : jamais celle de Windows.
    pub fausse_corbeille: Arc<FausseCorbeille>,
    /// Les programmes et les menus de Windows demandés, dans l'ordre : notés, jamais lancés ni
    /// montrés.
    pub lances: RefCell<Vec<Programme>>,
    /// Tant que vrai, chaque lancement, noté comme les autres, échoue : son avis va au rappel
    /// d'échec, comme celui d'un programme qui n'est pas parti ; le menu de Windows rend
    /// l'erreur.
    pub lancements_en_panne: Cell<bool>,
    /// Un dossier dont la lecture attend, tant qu'il est là.
    pub muet: RefCell<Option<Muet>>,
    /// Tant que vrai, la fenêtre enfant d'une vidéo ne peut pas naître.
    pub video_sans_fenetre: Cell<bool>,
    /// Ce que Windows dit de ses « Effets d'animation ».
    pub animations: Cell<bool>,
    /// Ce que Windows dit du mode de ses applis.
    pub applis_en_clair: Cell<bool>,
    /// La dernière teinte demandée pour les menus de Windows.
    pub menus_sombres: Cell<Option<bool>>,
    /// Une autre appli occupe tout l'écran.
    pub plein_ecran: Cell<bool>,
    /// Combien de fois la question a été posée.
    pub ecran_demande: Cell<usize>,
    /// L'interrupteur « Ouvrir les dossiers de Windows dans Récif » ; sans lui, cette instance n'est pas l'installée.
    pub lien: Cell<Option<Etat>>,
    /// Tant que vrai, il ne se change pas.
    pub lien_en_panne: Cell<bool>,
    /// La porte n'est pas posée : il ne s'allume pas.
    pub lien_sans_porte: Cell<bool>,
    /// Le registre ne se lit pas.
    pub lien_illisible: Cell<bool>,
    /// Rien ne lui répond, jusqu'à [`Self::lacher_le_lien`].
    pub lien_retenu: Cell<bool>,
    pub demandes_au_lien: RefCell<Vec<DemandeRetenue>>,
    pub reglages: FauxReglages,
    /// Ce qui s'est demandé à la mise à jour, dans l'ordre ; son état se pose par `maj::poser`.
    pub mises_a_jour: RefCell<Vec<maj::Demande>>,
    /// Le texte des licences, à la place du vrai.
    pub licences: Cell<Option<&'static str>>,
    /// Alt, ou AltGr, est tenue au clavier.
    pub alt_tenu: Cell<bool>,
    /// Où est la souris, en pixels physiques du bureau.
    pub pointeur: Cell<(i32, i32)>,
    /// Ce que le prochain menu de Windows rendra, une fois ; sans lui, rien n'y est choisi.
    pub choix_du_menu: RefCell<Option<Choix>>,
    /// Les verbes que Windows aurait exécutés lui-même.
    pub verbes_de_windows: RefCell<Vec<String>>,
    /// Où le prochain glisser sera lâché dans sa fenêtre, une fois ; sans lui, il ne l'est nulle part.
    pub lache: Cell<Option<Lache>>,
    /// Chaque glisser demandé, dans l'ordre : noté, jamais glissé.
    pub glisses: RefCell<Vec<Depart>>,
    /// Les ordres donnés au lecteur de chaque fenêtre, dans l'ordre : notés, jamais suivis.
    pub lecteur: RefCell<Vec<(u64, OrdreLecteur)>>,
    /// Ceux donnés à l'hôte Office de chaque fenêtre, de même.
    pub office: RefCell<Vec<(u64, OrdreOffice)>>,
    /// Celles de l'aperçu, qu'un document rendrait à Récif.
    pub touches_de_l_apercu: RefCell<Vec<Tapee>>,
    /// Les fichiers que Récif a posés en dernier sur le presse-papiers.
    pose: RefCell<Option<Fichiers>>,
    /// Simulées : les opérations retenues, à finir.
    retenues: RefCell<Vec<Simulee>>,
    /// Réelles : les opérations retenues, dans l'ordre de leur départ, à lâcher.
    pub tenues: RefCell<Vec<(Demande, Retenue)>>,
    /// Réelles : où tenir la prochaine qui y passera (voir [`MiChemin`]).
    #[cfg(test)]
    pub mi_chemin: Arc<Mutex<Option<MiChemin>>>,
    lectures: RefCell<Vec<LectureRetenue>>,
    temoins: RefCell<Vec<TemoinsRetenus>>,
    relectures: RefCell<Vec<RelectureRetenue<Relu>>>,
    regards: RefCell<Vec<RelectureRetenue<Option<Projet>>>>,
    /// Les jeux de ce PC inventé.
    pub jeux: JeuxFictifs,
    pub partages: RefCell<Vec<PathBuf>>,
    /// Les serveurs et les téléphones, inventés : aucun tant qu'un essai n'en pose pas.
    pub lieux: Faux,
    /// Le fichier où l'utilisateur les nomme.
    pub fichier_des_serveurs: RefCell<Option<PathBuf>>,
    /// Un dossier, et le chemin inventé qui s'écrit à sa place.
    pub montre: RefCell<Option<(PathBuf, PathBuf)>>,
    /// Ceux chez qui les opérations se mènent à leur place, dans un essai fait à la main.
    #[cfg(test)]
    vrais_lieux: RefCell<Option<VraisLieux>>,
    /// Les boîtes où se choisit un dossier ou un fichier.
    pub boites: BoitesFictives,
}

/// Des hôtes qui ne sont pas ceux de [`Fictif::lieux`].
#[cfg(test)]
struct VraisLieux(Arc<dyn recif_distant::Annuaire>);

#[cfg(test)]
impl std::fmt::Debug for VraisLieux {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VraisLieux")
    }
}

#[cfg(test)]
impl Fictif {
    /// Les opérations distantes se mènent chez ceux-là.
    pub fn operer_chez(&self, lieux: Arc<dyn recif_distant::Annuaire>) {
        self.vrais_lieux.replace(Some(VraisLieux(lieux)));
    }
}

impl Default for Fictif {
    /// Trois disques fixes et le seul `USERPROFILE` : de quoi montrer la barre latérale de la
    /// maquette sans dépendre de la machine. Presse-papiers vide, opérations simulées.
    fn default() -> Self {
        let lieux = Faux::default();
        lieux.jamais_sur_ce_fil();
        let fixe = |lettre, nom: &str, total: u64, libre: u64| Disque {
            lettre,
            nom: nom.into(),
            total: total * GO,
            libre: libre * GO,
            genre: GenreDisque::Fixe,
            joignable: true,
        };
        Self {
            disques: RefCell::new(vec![
                fixe('C', "Système", 1000, 412),
                fixe('D', "Projets", 2000, 1210),
                fixe('E', "Données", 4000, 2950),
            ]),
            variables: vec![("USERPROFILE".into(), r"C:\Users\Essai".into())],
            local: RefCell::default(),
            operations: RefCell::default(),
            presse_papiers: RefCell::default(),
            poses: RefCell::default(),
            poses_a_nous: RefCell::default(),
            lache_dehors: Cell::default(),
            effet_du_glisser: Cell::new(EffetsDepot::AUCUN),
            noms_poses: RefCell::default(),
            texte: RefCell::default(),
            panne: RefCell::default(),
            avec_extensions: RefCell::default(),
            corbeille_ou_rien: RefCell::default(),
            garants: RefCell::default(),
            en_deux: RefCell::default(),
            demandes: RefCell::default(),
            bilans: RefCell::default(),
            archives: RefCell::default(),
            secrets: RefCell::default(),
            retenir: Cell::new(false),
            remplacer: Cell::new(false),
            retenir_les_lectures: Cell::new(false),
            retenir_les_temoins: Cell::new(false),
            retenir_les_relectures: Cell::new(false),
            endormis: RefCell::default(),
            presents: RefCell::default(),
            relectures_demandees: RefCell::default(),
            retenir_les_regards: Cell::new(false),
            projets_regardes: RefCell::default(),
            dossiers_lus: RefCell::default(),
            indexes: RefCell::default(),
            trouves_au_plus: Cell::default(),
            sans_everything: Cell::default(),
            parcours: Cell::default(),
            lancements_d_everything: RefCell::default(),
            retenir_les_recherches: Cell::new(false),
            recherches: RefCell::default(),
            retenir_les_tailles: Cell::new(false),
            tailles_demandees: RefCell::default(),
            refuser: Cell::new(false),
            corbeille: Arc::default(),
            ramassee: Cell::new(false),
            fausse_corbeille: Arc::default(),
            lances: RefCell::default(),
            lancements_en_panne: Cell::new(false),
            muet: RefCell::default(),
            video_sans_fenetre: Cell::new(false),
            animations: Cell::new(true),
            applis_en_clair: Cell::new(false),
            menus_sombres: Cell::new(None),
            plein_ecran: Cell::new(false),
            ecran_demande: Cell::new(0),
            lien: Cell::default(),
            lien_en_panne: Cell::new(false),
            lien_sans_porte: Cell::new(false),
            lien_illisible: Cell::new(false),
            lien_retenu: Cell::new(false),
            demandes_au_lien: RefCell::default(),
            reglages: FauxReglages::default(),
            mises_a_jour: RefCell::default(),
            licences: Cell::new(None),
            alt_tenu: Cell::new(false),
            pointeur: Cell::new((0, 0)),
            choix_du_menu: RefCell::default(),
            verbes_de_windows: RefCell::default(),
            lache: Cell::default(),
            glisses: RefCell::default(),
            lecteur: RefCell::default(),
            office: RefCell::default(),
            touches_de_l_apercu: RefCell::default(),
            pose: RefCell::default(),
            retenues: RefCell::default(),
            tenues: RefCell::default(),
            #[cfg(test)]
            mi_chemin: Arc::default(),
            lectures: RefCell::default(),
            temoins: RefCell::default(),
            relectures: RefCell::default(),
            regards: RefCell::default(),
            jeux: JeuxFictifs::default(),
            lieux,
            partages: RefCell::default(),
            fichier_des_serveurs: RefCell::default(),
            montre: RefCell::default(),
            #[cfg(test)]
            vrais_lieux: RefCell::default(),
            boites: BoitesFictives::default(),
        }
    }
}

impl Fictif {
    /// Compte la question, et y répond.
    pub(super) fn ecran_pris(&self) -> bool {
        self.ecran_demande.set(self.ecran_demande.get() + 1);
        self.plein_ecran.get()
    }

    /// Les opérations réelles dans `racine` (le dossier temporaire d'un test), le reste par
    /// défaut.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "seuls les tests opèrent dans un dossier")
    )]
    pub fn dans(racine: PathBuf) -> Self {
        Self {
            operations: RefCell::new(Operations::Reelles { racine }),
            ..Self::default()
        }
    }

    /// En a `nombre` : les premiers, puis des copies du dernier aux lettres suivantes.
    pub fn avoir_des_disques(&self, nombre: usize) {
        let mut disques = self.disques.borrow_mut();
        disques.truncate(nombre);
        while disques.len() < nombre {
            let Some(suivant) = disques.last().and_then(|dernier| {
                let lettre = char::from_u32(dernier.lettre as u32 + 1).filter(|l| *l <= 'Z')?;
                Some(Disque {
                    lettre,
                    ..dernier.clone()
                })
            }) else {
                return;
            };
            disques.push(suivant);
        }
    }

    /// Le bilan d'une opération simulée : celui qu'un essai a donné, sinon celui de qui a tout fait.
    fn bilan_de(&self, demande: &Demande, accords: &Accords) -> Bilan {
        let donne = self.bilans.borrow_mut().pop_front();
        let mut bilan = donne.unwrap_or_else(|| bilan_simule(demande));
        if archives::mene(demande) {
            let secret = format!("{:?}", accords.secret);
            self.secrets.borrow_mut().push(secret);
            let Some(archive) = self.archives.borrow_mut().pop_front() else {
                return bilan;
            };
            if archive.manque.is_some() {
                bilan = Bilan::default();
            }
            bilan.archive = Some(archive);
        }
        bilan
    }

    /// Ce qui s'écrit à la place de `chemin`, s'il est dans le dossier de `montre`.
    pub fn chemin_montre(&self, chemin: &Path) -> Option<PathBuf> {
        let montre = self.montre.borrow();
        let (dossier, invente) = montre.as_ref()?;
        let dedans = chemin.strip_prefix(dossier).ok()?;
        Some(match dedans.as_os_str().is_empty() {
            true => invente.clone(),
            false => invente.join(dedans),
        })
    }

    /// La valeur de la variable `nom`, sans casse comme sous Windows. `LOCALAPPDATA` n'en a une que dans le dossier d'un essai ou d'un rendu.
    pub fn variable(&self, nom: &str) -> Option<String> {
        if nom.eq_ignore_ascii_case("LOCALAPPDATA") {
            let local = match &*self.operations.borrow() {
                Operations::Reelles { racine } => Some(racine.join("local")),
                _ => self.local.borrow().clone(),
            };
            return local?.to_str().map(str::to_owned);
        }
        self.variables
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(nom))
            .map(|(_, valeur)| valeur.clone())
    }

    /// L'espace `(total, libre)` du disque `lettre` ; `None` s'il n'est pas dans la liste.
    pub fn espace(&self, lettre: char) -> Option<(u64, u64)> {
        self.disques
            .borrow()
            .iter()
            .find(|d| d.lettre.eq_ignore_ascii_case(&lettre))
            .map(|d| (d.total, d.libre))
    }

    /// Finit les opérations simulées retenues, dans l'ordre (voir [`Fictif::retenir`]), et laisse
    /// agir les réelles ; une opération arrêtée entre-temps finit arrêtée, sans rien avoir fait.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "seuls les tests retiennent une opération")
    )]
    pub fn finir(&self) {
        let retenues = self.retenues.take();
        for retenue in retenues {
            retenue.finir();
        }
        for (_, tenue) in self.tenues.take() {
            tenue.lacher();
        }
    }

    /// Un garde qui retire de la corbeille, à sa destruction, exactement ce que les opérations
    /// réelles du fictif y ont mis, même après une assertion ratée.
    #[cfg(test)]
    pub fn ramasseur(&self) -> Ramasseur {
        self.ramassee.set(true);
        Ramasseur(Arc::clone(&self.corbeille))
    }

    pub(super) fn operer(
        &self,
        demande: Demande,
        options: Options,
        accords: Accords,
        annulation: Annulation,
        rappel: Box<dyn Fn(Avancee) + Send>,
    ) -> io::Result<()> {
        if demande.est_distante() {
            return self.operer_ailleurs(demande, options, annulation, rappel);
        }
        if options.avec_extensions {
            self.avec_extensions.borrow_mut().push(demande.clone());
        }
        if options.corbeille_ou_rien {
            self.corbeille_ou_rien.borrow_mut().push(demande.clone());
            self.garants.borrow_mut().push(options.garants.clone());
        }
        if matches!(demande, Demande::Inverse(_)) {
            self.en_deux.borrow_mut().push(options.en_deux.clone());
        }
        let operations = self.operations.borrow().clone();
        match operations {
            Operations::Reelles { racine } => {
                let retenue = self.retenir.get().then(Retenue::new);
                if let Some(retenue) = &retenue {
                    let tenue = (demande.clone(), retenue.clone());
                    self.tenues.borrow_mut().push(tenue);
                }
                let options = Options {
                    sans_fenetre: true,
                    remplacer: self.remplacer.get(),
                    racine: Some(racine),
                    ramasse: self.ramassee.get(),
                    repit: Duration::ZERO,
                    retenue,
                    ..options
                };
                let corbeille = Arc::clone(&self.corbeille);
                // Le fil de l'opération naît dans `recif-sys`, qui ne connaît pas la boucle d'un essai.
                #[cfg(test)]
                let boucle = boucle_d_essai::du_fil();
                #[cfg(test)]
                let mi_chemin = Arc::clone(&self.mi_chemin);
                let rappel = Box::new(move |avancee: Avancee| {
                    #[cfg(test)]
                    boucle_d_essai::adopter(boucle.clone());
                    #[cfg(test)]
                    mi_chemin::passer(&mi_chemin, &avancee);
                    if let Avancee::Fin(bilan) = &avancee
                        && let Some(Faite::Corbeille { elements }) = &bilan.faite
                    {
                        corbeille
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .extend(elements.iter().cloned());
                    }
                    rappel(avancee);
                });
                if archives::mene(&demande) {
                    let lecteur = lecteur_de_rar();
                    archives::operer(demande, options, accords, annulation, lecteur, rappel)
                } else {
                    operations::lancer(demande, options, annulation, rappel)
                }
            }
            Operations::Simulees if self.refuser.get() => Err(io::Error::new(
                io::ErrorKind::OutOfMemory,
                "fil d'opération refusé (essai)",
            )),
            Operations::Simulees => {
                journal::info(format_args!(
                    "Opération fictive, rien n'est fait : {demande:?}"
                ));
                let bilan = self.bilan_de(&demande, &accords);
                self.demandes.borrow_mut().push(demande.clone());
                let retenue = Simulee {
                    demande,
                    bilan,
                    annulation,
                    rappel,
                };
                if self.retenir.get() {
                    self.retenues.borrow_mut().push(retenue);
                } else {
                    retenue.finir();
                }
                Ok(())
            }
        }
    }

    /// Note `quoi` sans le lancer, et le dit au journal (un rendu le retrouve dans le sien). En
    /// panne, rend aussitôt l'avis d'un lancement raté à `si_echec`. Un jeu dont le dossier a disparu n'est pas
    /// noté : comme le réel, il ne part pas.
    pub(super) fn lancer(&self, quoi: Programme, issue: &Issue) {
        if let Programme::Jeu(jeu) = &quoi
            && !jeu.dossier.exists()
        {
            let absent = io::Error::new(io::ErrorKind::NotFound, Absent(jeu.dossier.clone()));
            return (issue.ratee)(avis_d_echec(&quoi, &absent));
        }
        journal::info(format_args!(
            "Lancement fictif, rien n'est lancé : {quoi:?}"
        ));
        if self.lancements_en_panne.get() {
            (issue.ratee)(avis_d_echec(&quoi, &io::Error::other(PANNE_DE_LANCEMENT)));
        } else {
            issue.reussir();
        }
        self.lances.borrow_mut().push(quoi);
    }

    /// Note le menu de Windows de `chemins` sans le montrer, et le dit au journal : il rend le
    /// choix posé dans [`Fictif::choix_du_menu`], une fois, sinon rien n'y est choisi. Ses
    /// lancements en panne, il échoue, noté aussi.
    /// Un verbe que Récif ne reprendrait pas va à Windows : il est noté dans [`Fictif::verbes_de_windows`].
    pub(super) fn menu_windows(&self, chemins: &[PathBuf], tout_garder: bool) -> io::Result<Choix> {
        let quoi = Programme::MenuWindows(chemins.to_vec());
        journal::info(format_args!(
            "Menu de Windows fictif, rien n'est montré : {quoi:?}"
        ));
        self.lances.borrow_mut().push(quoi);
        if self.lancements_en_panne.get() {
            return Err(io::Error::other(PANNE_DE_LANCEMENT));
        }
        let choix = self.choix_du_menu.take().unwrap_or(Choix::Rien);
        if let Choix::Verbe { verbe, .. } = &choix
            && !menu_windows::repris(verbe, tout_garder, || true)
        {
            self.verbes_de_windows.borrow_mut().push(verbe.clone());
            return Ok(Choix::Fait);
        }
        Ok(choix)
    }

    /// Note le glisser `depart` sans rien glisser, et le dit au journal : son issue est
    /// aussitôt là, avec l'effet d'`effet_du_glisser` (aucun, d'ordinaire). Ses lancements en panne, il échoue, noté
    /// aussi.
    pub(super) fn glisser(&self, depart: Depart) -> IssueDuGlisser {
        let chemins = &depart.chemins;
        journal::info(format_args!("Glisser fictif, rien ne part : {chemins:?}"));
        self.glisses.borrow_mut().push(depart);
        if self.lancements_en_panne.get() {
            return Err(io::Error::other(PANNE_DE_LANCEMENT));
        }
        Ok(Some(self.effet_du_glisser.get()))
    }

    /// Note l'ordre donné au lecteur de la fenêtre `numero`, et le dit au journal : mpv n'est pas
    /// chargé, et rien ne répond.
    pub(super) fn ordonner_au_lecteur(&self, numero: u64, ordre: OrdreLecteur) {
        journal::info(format_args!("Lecteur fictif, rien ne se lit : {ordre:?}"));
        self.lecteur.borrow_mut().push((numero, ordre));
    }

    /// Note l'ordre donné à l'hôte Office de la fenêtre `numero`, et le dit au journal : aucun
    /// gestionnaire ne naît, et rien ne répond.
    pub(super) fn ordonner_a_office(&self, numero: u64, ordre: OrdreOffice) {
        journal::info(format_args!("Office fictif, rien ne se montre : {ordre:?}"));
        self.office.borrow_mut().push((numero, ordre));
    }

    /// Écrit le presse-papiers (des fichiers, ou du texte), sauf panne.
    pub(super) fn ecrire(
        &self,
        fichiers: Option<Fichiers>,
        texte: Option<OsString>,
    ) -> Result<(), ErreurPressePapiers> {
        if let Some(panne) = self.panne.borrow().clone() {
            return Err(panne);
        }
        self.pose.replace(fichiers.clone());
        self.presse_papiers.replace(fichiers);
        self.poses.replace(None);
        self.poses_a_nous.replace(None);
        self.texte.replace(texte);
        Ok(())
    }

    /// Vrai si ce que Récif a posé en dernier est encore sur le presse-papiers.
    pub(super) fn coupe_a_nous(&self) -> bool {
        let presse_papiers = self.presse_papiers.borrow();
        let poses = self.poses.borrow();
        presse_papiers.is_some() && *presse_papiers == *self.pose.borrow()
            || poses.is_some() && *poses == *self.poses_a_nous.borrow()
    }

    /// Comme le réel (R107) : rien si le presse-papiers ne porte plus ces fichiers, de la même
    /// sorte ; vidé après un couper-coller.
    pub(super) fn collage_fait(&self, chemins: &[PathBuf], coupes: bool) {
        if self.panne.borrow().is_some() {
            return;
        }
        let mut presse_papiers = self.presse_papiers.borrow_mut();
        let porte_encore = presse_papiers
            .as_ref()
            .is_some_and(|f| f.coupes == coupes && memes_chemins(&f.chemins, chemins));
        if porte_encore && coupes {
            *presse_papiers = None;
        }
    }
}

/// L'enfant qui lit un RAR : dans un essai, un fil de celui-ci.
fn lecteur_de_rar() -> Lancer {
    #[cfg(test)]
    return Box::new(|| en_fil(recif_apercu::archives::enfant::servir));
    #[cfg(not(test))]
    archives::lecteur(std::env::current_exe)
}

/// Retire de la corbeille, à sa destruction, chaque élément qu'une opération réelle du fictif y
/// a mis (voir [`Fictif::ramasseur`]). À prendre avant toute opération : il est détruit après.
#[cfg(test)]
pub struct Ramasseur(Arc<Mutex<Vec<ALaCorbeille>>>);

#[cfg(test)]
impl Drop for Ramasseur {
    fn drop(&mut self) {
        let elements = std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
        if let Err(e) = operations::retirer_de_la_corbeille(&elements) {
            // Pas de seconde panique pendant une première : le test échoue déjà.
            if std::thread::panicking() {
                eprintln!("corbeille : retrait impossible de {elements:?} : {e}");
            } else {
                panic!("corbeille : retrait impossible de {elements:?} : {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests;
