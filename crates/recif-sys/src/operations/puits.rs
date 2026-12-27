//! Le puits des événements d'une opération (`IFileOperationProgressSink`) : il arrête
//! l'opération quand l'annulation est levée, nourrit la récolte de chaque élément demandé
//! réussi ou échoué, et envoie la progression.
//!
//! Constaté sur Windows 11 : Windows signale aussi chaque élément contenu dans
//! un dossier copié ou effacé (d'où les `Sommets`) ; après un `Pre*` refusé, le `Post*` de cet
//! élément arrive avec `ERROR_CANCELLED`, et des pointeurs nuls (nom, nouvel élément). Un
//! dossier fusionné à un dossier qui existait rend `S_OK` (copie) ou `NOT_HANDLED`
//! (déplacement) sous « Oui pour tout », `MERGE` sinon, avec le dossier existant pour nouvel
//! élément ; ses éléments suivent, chacun avec son `Pre*` et son `Post*`. Un fichier ignoré
//! rend `USER_IGNORED` et un nouvel élément nul.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use recif_core::chemin::CleDeChemin;
use recif_core::citation::citer;
use windows::Win32::Foundation::{ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    COPYENGINE_E_PATH_NOT_FOUND_SRC, COPYENGINE_E_USER_CANCELLED,
    COPYENGINE_S_DONT_PROCESS_CHILDREN, COPYENGINE_S_USER_IGNORED, IFileOperationProgressSink,
    IFileOperationProgressSink_Impl, IShellItem, SIGDN, SIGDN_DESKTOPABSOLUTEPARSING,
    SIGDN_FILESYSPATH, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows_core::{Error, HRESULT, PCWSTR, Ref, Result, implement};

use super::Annulation;
use super::cadence::Avancement;
use super::garant::Garants;
use super::mise_en_file::{nom_deja_pris, pris_par_un_autre};
use super::rappel::Rappel;
use super::recolte::{
    Issue, Prevu, Recolte, Sommets, Sorte, Trace, cle, est_saute, issue, nom_affiche, voisin,
};
use super::trace::{disparu, trace};
use crate::erreurs::message_de_windows;
use crate::incidents;
use crate::surveillance::{Identite, identite_de};

/// Vrai si Windows n'a pas trouvé l'élément : « a. », qu'il cherche sous le nom « a ».
fn dit_introuvable(hr: HRESULT) -> bool {
    hr == COPYENGINE_E_PATH_NOT_FOUND_SRC
        || [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND]
            .map(|code| code.to_hresult())
            .contains(&hr)
}

/// Le puits d'une opération. Non agile : COM ne l'appelle que sur le fil STA de l'opération,
/// qui pompe ses messages pendant `PerformOperations`.
#[implement(IFileOperationProgressSink, Agile = false)]
pub(super) struct Puits {
    recolte: RefCell<Recolte>,
    sommets: RefCell<Sommets>,
    /// Combien d'éléments sont demandés, et ceux dont Windows a dit la fin : un `Post*` peut se
    /// répéter.
    demandes: Cell<u32>,
    dits: RefCell<Sommets>,
    /// Les éléments dont Windows a dit l'échec, à toute profondeur.
    rates: RefCell<Sommets>,
    /// Les éléments demandés dits effacés alors qu'ils étaient encore là : Windows annonce un dossier
    /// avant son contenu. La fin de l'opération dit s'ils sont partis.
    a_revoir: RefCell<Vec<PathBuf>>,
    /// Les dossiers dits déplacés avant leur contenu, et ceux à fondre dans un dossier que Récif a refait : le départ,
    /// l'arrivée, et ce qui les identifie. La fin de l'opération dit s'il en reste.
    entames: RefCell<Vec<(PathBuf, PathBuf, Option<Identite>)>>,
    /// Les dossiers que Récif a refaits lui-même pour y rendre un élément, chacun après celui qui le contient, sauf ceux où
    /// un dossier est venu se fondre : ils sont désormais le sien.
    refaits: RefCell<Vec<PathBuf>>,
    /// Les éléments à copier sous un nom que Récif a choisi libre (`Arrivees::nom_de_copie`).
    nommes: RefCell<Sommets>,
    /// Le nom d'origine des éléments de la corbeille, par la clé de leur contenu `$R…` : c'est lui que
    /// dit une erreur.
    origines: RefCell<HashMap<OsString, String>>,
    /// Un de ces noms vient d'être pris (R937), ou un élément n'irait pas à la corbeille : l'opération s'arrête, son
    /// erreur dite.
    refusee: Cell<bool>,
    /// `Options::corbeille_ou_rien`.
    corbeille_ou_rien: bool,
    /// `Options::garants`.
    garants: Garants,
    /// Pour les garants, le chemin demandé de chaque élément, par la clé de celui que Windows lui donne.
    demandes_sous: RefCell<HashMap<OsString, PathBuf>>,
    /// Les dossiers suivis (sources) fusionnés à un dossier qui existait : leurs éléments sont
    /// suivis à leur tour, comme des éléments demandés.
    fusionnes: RefCell<Sommets>,
    /// Ce que le `Pre*` de chaque élément suivi prévoyait, jusqu'à son `Post*`.
    prevus: RefCell<HashMap<OsString, Prevu>>,
    avancement: RefCell<Avancement>,
    annulation: Annulation,
    /// Le puits a arrêté l'opération. `PerformOperations` ne le dit pas toujours : arrêtée avant son
    /// premier élément par `UpdateProgress`, elle rend `S_OK` (constaté).
    arretee: Cell<bool>,
    rappel: Rc<Rappel>,
    /// Le message de la première panique dans un événement : l'opération s'arrête.
    panique: RefCell<Option<String>>,
}

impl Puits {
    pub(super) fn new(recolte: Recolte, annulation: Annulation, rappel: Rc<Rappel>) -> Self {
        Self {
            recolte: RefCell::new(recolte),
            sommets: RefCell::default(),
            demandes: Cell::default(),
            dits: RefCell::default(),
            rates: RefCell::default(),
            a_revoir: RefCell::default(),
            entames: RefCell::default(),
            refaits: RefCell::default(),
            nommes: RefCell::default(),
            origines: RefCell::default(),
            refusee: Cell::default(),
            corbeille_ou_rien: false,
            garants: Garants::default(),
            demandes_sous: RefCell::default(),
            fusionnes: RefCell::default(),
            prevus: RefCell::default(),
            avancement: RefCell::default(),
            annulation,
            arretee: Cell::new(false),
            rappel,
            panique: RefCell::default(),
        }
    }

    /// Voir `Options::corbeille_ou_rien`.
    pub(super) fn corbeille_ou_rien(self, corbeille_ou_rien: bool) -> Self {
        Self {
            corbeille_ou_rien,
            ..self
        }
    }

    /// Voir `Options::garants`.
    pub(super) fn garants(self, garants: Garants) -> Self {
        Self { garants, ..self }
    }

    /// Le message de la panique qui a arrêté l'opération, s'il y en a eu une.
    pub(super) fn panique(&self) -> Option<String> {
        self.panique.borrow().clone()
    }

    /// Vrai si le puits a refusé un élément : une erreur, pas un arrêt voulu.
    pub(super) fn a_refuse(&self) -> bool {
        self.refusee.get()
    }

    /// Vrai si l'utilisateur a demandé l'arrêt, que Windows l'ait vu ou non.
    pub(super) fn arret_demande(&self) -> bool {
        self.annulation.est_levee()
    }

    /// Vrai si le puits a arrêté l'opération.
    pub(super) fn a_arrete(&self) -> bool {
        self.arretee.get()
    }

    /// Mène un événement de Windows sans qu'une panique remonte à travers Windows (une fonction
    /// `extern "system"` qui panique arrête tout le processus) : elle est signalée aux
    /// incidents, gardée pour le bilan, et arrête l'opération (R135).
    fn garder(&self, evenement: impl FnOnce() -> Result<()>) -> Result<()> {
        incidents::intercepter("Opération sur les fichiers", evenement).unwrap_or_else(|message| {
            self.panique.borrow_mut().get_or_insert(message);
            Err(arret())
        })
    }

    /// La récolte, pour y écrire ce qui se décide avant ou après les événements de Windows.
    pub(super) fn recolte(&self) -> std::cell::RefMut<'_, Recolte> {
        self.recolte.borrow_mut()
    }

    /// Un élément demandé par `chemin`, que Windows appelle `nom`.
    pub(super) fn ajouter_sommet(&self, nom: &Path, chemin: &Path) {
        self.sommets.borrow_mut().ajouter(nom);
        if !self.garants.est_vide() {
            let mut demandes = self.demandes_sous.borrow_mut();
            demandes.insert(cle(nom), chemin.to_owned());
        }
    }

    /// L'élément `chemin` ne doit arriver que sur une place libre : copié sous un nom que Récif a choisi, ou
    /// dossier qui sort de la corbeille.
    pub(super) fn nommer(&self, chemin: &Path) {
        self.nommes.borrow_mut().ajouter(chemin);
    }

    /// L'élément de la corbeille `contenu` s'appelait `nom`.
    pub(super) fn retenir_l_origine(&self, contenu: &Path, nom: String) {
        self.origines.borrow_mut().insert(cle(contenu), nom);
    }

    /// Le nom sous lequel une erreur parle de `chemin`.
    pub(super) fn nom_a_dire(&self, chemin: &Path) -> String {
        let origines = self.origines.borrow();
        let origine = origines.get(&cle(chemin)).cloned();
        origine.unwrap_or_else(|| nom_affiche(chemin))
    }

    /// Refuse l'arrivée de `source` (voir [`Self::nommer`]) si sa place est prise depuis : Windows fondrait un
    /// dossier dans le nouveau venu sans rien demander.
    fn refuser_un_nom_pris(&self, source: &Path, prevu: &Prevu) -> Result<()> {
        let pris = !matches!(prevu.avant, None | Some(Trace::Illisible));
        if !pris || !self.nommes.borrow().contient(source) {
            return Ok(());
        }
        Err(self.refuser(format!(
            "{} vient d'être créé par un autre programme : l'opération s'est arrêtée là.",
            citer(&nom_affiche(&prevu.destination))
        )))
    }

    /// Refuse un élément que Windows effacerait pour de bon : ses drapeaux ne disent pas la corbeille.
    fn refuser_un_effacement(&self, drapeaux: u32, element: &Ref<IShellItem>) -> Result<()> {
        let recycle = drapeaux & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0;
        if !self.corbeille_ou_rien || recycle {
            return Ok(());
        }
        let chemin = element.as_ref().and_then(chemin_de);
        let nom = chemin.map_or_else(|| "?".to_owned(), |c| self.nom_a_dire(&c));
        Err(self.refuser(format!(
            "{} ne peut pas aller à la corbeille : Windows l'aurait effacé pour de bon. L'opération s'est arrêtée \
             là.",
            citer(&nom)
        )))
    }

    /// Refuse un doublon dont l'exemplaire gardé n'est plus le même, ou n'est pas connu : ce serait peut-être le dernier.
    fn refuser_sans_garant(&self, element: &Ref<IShellItem>) -> Result<()> {
        if self.garants.est_vide() {
            return Ok(());
        }
        let chemin = element.as_ref().and_then(chemin_de).unwrap_or_default();
        let demandes = self.demandes_sous.borrow();
        let demande = demandes.get(&cle(&chemin)).unwrap_or(&chemin);
        let raison = match self.garants.de(demande) {
            Some(garant) if garant.tient() => return Ok(()),
            Some(garant) => format!(
                "{}, à garder à sa place, a changé ou n'existe plus",
                citer(&nom_affiche(&garant.chemin))
            ),
            None => "Récif ne sait plus lequel garder à sa place".to_owned(),
        };
        Err(self.refuser(format!(
            "{} reste : {raison}. L'opération s'est arrêtée là.",
            citer(&self.nom_a_dire(&chemin))
        )))
    }

    /// L'opération s'arrête là, sur cette erreur : ce n'est pas un arrêt voulu.
    fn arreter_sur(&self, erreur: String) {
        self.recolte.borrow_mut().erreur(erreur);
        self.refusee.set(true);
        self.arretee.set(true);
    }

    /// [`Self::arreter_sur`], avec ce qu'il faut rendre à Windows pour qu'il s'arrête.
    fn refuser(&self, erreur: String) -> Error {
        self.arreter_sur(erreur);
        arret()
    }

    /// `PreRenameItem` : dans un lot, des secondes ont pu passer depuis que la place a été vue libre. Windows
    /// demanderait, et un « Oui » fondrait un dossier dans le nouveau venu.
    fn avant_renommage(&self, element: &Ref<IShellItem>, nom: &PCWSTR) -> Result<()> {
        self.avant()?;
        if !matches!(self.recolte.borrow().sorte(), Sorte::RenommageEnLot) {
            return Ok(());
        }
        let (Some(source), Some(nom)) = (element.as_ref().and_then(chemin_de), texte(nom)) else {
            return Ok(());
        };
        let voulu = voisin(&source, &nom);
        if !pris_par_un_autre(&source, &voulu) {
            return Ok(());
        }
        let erreur = nom_deja_pris(&self.nom_a_dire(&source), &nom_affiche(&voulu));
        Err(self.refuser(erreur))
    }

    /// `total` éléments de plus sont demandés, avant `PerformOperations`.
    pub(super) fn debuter(&self, total: u32) {
        self.demandes.set(self.demandes.get() + total);
        self.avancement.borrow_mut().debuter(total);
    }

    /// L'opération de Windows qui vient est celle de rang `rang`, sur `nombre`.
    pub(super) fn a_l_etage(&self, rang: usize, nombre: usize) {
        self.avancement.borrow_mut().a_l_etage(rang, nombre);
    }

    /// Rend la récolte, l'opération finie.
    pub(super) fn prendre(&self) -> Recolte {
        let sorte = self.recolte.borrow().sorte();
        let mut recolte = self.recolte.replace(Recolte::new(sorte));
        for origine in self.a_revoir.take() {
            if disparu(&origine) {
                self.dit(Some(&origine));
                recolte.efface_pour_de_bon(origine);
            }
        }
        for (depart, arrivee, identite) in self.entames.take() {
            let reste = trace(&depart) == Some(Trace::Dossier) && identite_de(&depart) == identite;
            // Refait pour rien, le dossier d'arrivée est déjà retiré.
            if reste && trace(&arrivee).is_some() {
                recolte.en_deux(depart, arrivee);
            }
        }
        let demandes = self.demandes.get() as usize;
        recolte.tus(demandes.saturating_sub(self.dits.borrow().nombre()));
        recolte
    }

    /// `Pre*` et `UpdateProgress` : arrête l'opération si l'annulation est levée, après une panique
    /// dans un événement, si le rappel a paniqué, ou après un refus.
    fn avant(&self) -> Result<()> {
        if self.annulation.est_levee()
            || self.panique.borrow().is_some()
            || self.rappel.casse()
            || self.refusee.get()
        {
            self.arretee.set(true);
            Err(arret())
        } else {
            Ok(())
        }
    }

    /// Vrai si une erreur de Windows parle déjà de `chemin`.
    pub(super) fn a_rate(&self, chemin: &Path) -> bool {
        self.rates.borrow().contient(chemin)
    }

    /// Vrai si `chemin`, tel que Windows le nomme, est un élément demandé.
    pub(super) fn est_sommet(&self, chemin: Option<&Path>) -> bool {
        chemin.is_some_and(|c| self.sommets.borrow().contient(c))
    }

    /// Windows a dit la fin d'un élément demandé.
    fn dit(&self, element: Option<&Path>) {
        let element = element.unwrap_or(Path::new(""));
        self.dits.borrow_mut().ajouter(element);
    }

    /// Un élément dont la récolte tient compte : demandé, ou contenu dans un dossier suivi
    /// fusionné.
    fn suivi(&self, source: &Path) -> bool {
        self.est_sommet(Some(source))
            || source
                .parent()
                .is_some_and(|parent| self.fusionnes.borrow().contient(parent))
    }

    /// `PreCopyItem` et `PreMoveItem` : arrête l'opération si l'annulation est levée ; sinon,
    /// pour un élément suivi, note sa destination et ce qui s'y trouve déjà (`trace`).
    fn avant_copie_ou_deplacement(
        &self,
        element: &Ref<IShellItem>,
        dossier: &Ref<IShellItem>,
        nom: &PCWSTR,
    ) -> Result<()> {
        self.avant()?;
        let (Some(source), Some(dossier)) = (
            element.as_ref().and_then(chemin_de),
            dossier.as_ref().and_then(chemin_de),
        ) else {
            return Ok(());
        };
        if !self.suivi(&source) {
            return Ok(());
        }
        // Un nom vide garde celui de la source.
        let nom = texte(nom)
            .filter(|n| !n.is_empty())
            .or_else(|| source.file_name().map(|n| n.to_owned()));
        if let Some(nom) = nom {
            let destination = dossier.join(nom);
            let avant = trace(&destination);
            let prevu = Prevu { destination, avant };
            self.refuser_un_nom_pris(&source, &prevu)?;
            self.prevus.borrow_mut().insert(cle(&source), prevu);
        }
        Ok(())
    }

    /// `PostCopyItem` et `PostMoveItem` : seul ce que l'opération a réellement créé entre dans
    /// la récolte ; un dossier fusionné à un dossier qui existait n'y entre pas, mais ses
    /// éléments sont suivis à leur tour.
    fn apres_copie_ou_deplacement(
        &self,
        copie: bool,
        element: &Ref<IShellItem>,
        nom: &PCWSTR,
        hr: HRESULT,
        nouvel_element: &Ref<IShellItem>,
    ) {
        let source = element.as_ref().and_then(chemin_de);
        let sommet = self.est_sommet(source.as_deref());
        if sommet {
            self.dit(source.as_deref());
        }
        if !copie && hr.is_ok() {
            self.quitte(source.as_deref());
        }
        // Noté au `Pre*` pour un élément suivi seulement ; retiré ici, même après un échec.
        let prevu = source
            .as_deref()
            .and_then(|s| self.prevus.borrow_mut().remove(&cle(s)));
        if hr.is_err() {
            self.echec(source.as_deref(), texte(nom), hr);
            if let Some(perdu) = prevu.and_then(ancien_perdu) {
                self.recolte.borrow_mut().perdu(perdu);
            }
        } else if est_saute(hr, !nouvel_element.is_null()) {
            self.recolte.borrow_mut().saute();
        } else if let (Some(source), Some(prevu)) = (source, prevu) {
            let nouveau = nouvel_element.as_ref().and_then(chemin_de);
            let apres = nouveau.as_deref().and_then(trace);
            match (issue(hr, nouveau.as_deref(), apres, &prevu), nouveau) {
                (Issue::Cree, Some(nouveau)) => {
                    // Parti d'un bloc, il n'en reste rien : ce qui serait là est à un autre.
                    let d_un_bloc = hr == COPYENGINE_S_DONT_PROCESS_CHILDREN;
                    if !copie && !d_un_bloc && apres == Some(Trace::Dossier) {
                        self.entamer(source.clone(), nouveau.clone());
                    }
                    let mut recolte = self.recolte.borrow_mut();
                    match (copie, sommet) {
                        (true, true) => recolte.copie(nouveau),
                        (true, false) => recolte.copie_dans_une_fusion(nouveau),
                        (false, true) => recolte.deplace(source, nouveau),
                        (false, false) => recolte.deplace_dans_une_fusion(source, nouveau),
                    }
                }
                (Issue::Fusion, Some(nouveau)) => {
                    self.fusionnes.borrow_mut().ajouter(&source);
                    let place = CleDeChemin::de(&nouveau);
                    (self.refaits.borrow_mut()).retain(|refait| CleDeChemin::de(refait) != place);
                    self.recolte.borrow_mut().fusion(nouveau, sommet);
                }
                (Issue::Aucune, Some(nouveau)) => {
                    let depart = (!copie).then_some(source);
                    self.recolte.borrow_mut().douteux(depart, nouveau);
                }
                _ => {}
            }
        }
        self.element_fait(sommet);
    }

    /// Récif a refait `dossier`.
    pub(super) fn refait(&self, dossier: PathBuf) {
        self.refaits.borrow_mut().push(dossier);
    }

    /// Vrai si `place` est un dossier que Récif a refait, et que personne n'a repris.
    pub(super) fn a_refait(&self, place: &CleDeChemin) -> bool {
        (self.refaits.borrow().iter()).any(|refait| CleDeChemin::de(refait) == *place)
    }

    /// Les dossiers que Récif a refaits, et que personne n'a repris.
    pub(super) fn refaits(&self) -> Vec<PathBuf> {
        self.refaits.borrow().clone()
    }

    /// Le dossier `depart` va à `arrivee`, où il peut n'arriver qu'en partie.
    pub(super) fn entamer(&self, depart: PathBuf, arrivee: PathBuf) {
        let identite = identite_de(&depart);
        self.entames.borrow_mut().push((depart, arrivee, identite));
    }

    /// Windows dit un élément parti de `depart` (voir `Recolte::quitte`).
    fn quitte(&self, depart: Option<&Path>) {
        if let Some(depart) = depart {
            self.recolte.borrow_mut().quitte(depart, disparu);
        }
    }

    /// Un élément a échoué, sauf s'il a été arrêté (l'arrêt n'est pas une erreur).
    fn echec(&self, chemin: Option<&Path>, nom: Option<OsString>, hr: HRESULT) {
        if est_un_arret(hr) {
            return;
        }
        let nom = match (chemin.filter(|c| c.file_name().is_some()), nom) {
            (Some(chemin), _) => self.nom_a_dire(chemin),
            (None, Some(nom)) => nom.to_string_lossy().into_owned(),
            (None, None) => "?".to_owned(),
        };
        if let Some(chemin) = chemin {
            self.rates.borrow_mut().ajouter(chemin);
        }
        let introuvable = chemin.filter(|_| dit_introuvable(hr));
        self.recolte
            .borrow_mut()
            .echec(introuvable, &nom, &message_de_windows(hr));
    }

    /// Un `Post*` est passé : la progression part, au premier élément puis selon la cadence.
    fn element_fait(&self, sommet: bool) {
        let envoi = self.avancement.borrow_mut().element(sommet, Instant::now());
        self.envoyer(envoi);
    }

    fn envoyer(&self, envoi: Option<(u32, u32)>) {
        // Aucun emprunt n'est tenu pendant le rappel.
        if let Some((fait, total)) = envoi {
            self.rappel.avancer(fait, total);
        }
    }
}

/// Après un échec, le fichier qui était à la destination, s'il n'y est sûrement plus : Windows l'a
/// écrasé avant d'écrire le nouveau.
pub(super) fn ancien_perdu(prevu: Prevu) -> Option<PathBuf> {
    let etait_la = matches!(prevu.avant, Some(Trace::Fichier(..)));
    (etait_la && disparu(&prevu.destination)).then_some(prevu.destination)
}

/// L'arrêt demandé par Récif, tel que Windows l'attend d'un `Pre*`.
fn arret() -> Error {
    Error::from_hresult(HRESULT::from_win32(ERROR_CANCELLED.0))
}

impl IFileOperationProgressSink_Impl for Puits_Impl {
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }

    fn FinishOperations(&self, _hrresult: HRESULT) -> Result<()> {
        Ok(())
    }

    // Chaque événement passe par `garder` : aucune panique ne remonte à travers Windows.

    fn PreRenameItem(&self, _: u32, psiitem: Ref<IShellItem>, psznewname: &PCWSTR) -> Result<()> {
        self.garder(|| self.avant_renommage(&psiitem, psznewname))
    }

    fn PostRenameItem(
        &self,
        _dwflags: u32,
        psiitem: Ref<IShellItem>,
        psznewname: &PCWSTR,
        hrrename: HRESULT,
        psinewlycreated: Ref<IShellItem>,
    ) -> Result<()> {
        self.garder(|| {
            let avant = psiitem.as_ref().and_then(chemin_de);
            self.dit(avant.as_deref());
            let nouveau_nom = texte(psznewname);
            if hrrename.is_err() {
                self.echec(avant.as_deref(), None, hrrename);
            } else if let (Some(avant), Some(nom), false) =
                (&avant, nouveau_nom, psinewlycreated.is_null())
            {
                // Le nom que Windows a vraiment donné (un conflit l'a peut-être changé).
                let apres = voisin(avant, &nom);
                self.recolte.borrow_mut().renomme(avant.clone(), apres);
            } else {
                self.recolte.borrow_mut().saute();
            }
            self.element_fait(true);
            Ok(())
        })
    }

    fn PreMoveItem(
        &self,
        _dwflags: u32,
        psiitem: Ref<IShellItem>,
        psidestinationfolder: Ref<IShellItem>,
        psznewname: &PCWSTR,
    ) -> Result<()> {
        self.garder(|| self.avant_copie_ou_deplacement(&psiitem, &psidestinationfolder, psznewname))
    }

    fn PostMoveItem(
        &self,
        _dwflags: u32,
        psiitem: Ref<IShellItem>,
        _psidestinationfolder: Ref<IShellItem>,
        psznewname: &PCWSTR,
        hrmove: HRESULT,
        psinewlycreated: Ref<IShellItem>,
    ) -> Result<()> {
        self.garder(|| {
            self.apres_copie_ou_deplacement(false, &psiitem, psznewname, hrmove, &psinewlycreated);
            Ok(())
        })
    }

    fn PreCopyItem(
        &self,
        _dwflags: u32,
        psiitem: Ref<IShellItem>,
        psidestinationfolder: Ref<IShellItem>,
        psznewname: &PCWSTR,
    ) -> Result<()> {
        self.garder(|| self.avant_copie_ou_deplacement(&psiitem, &psidestinationfolder, psznewname))
    }

    fn PostCopyItem(
        &self,
        _dwflags: u32,
        psiitem: Ref<IShellItem>,
        _psidestinationfolder: Ref<IShellItem>,
        psznewname: &PCWSTR,
        hrcopy: HRESULT,
        psinewlycreated: Ref<IShellItem>,
    ) -> Result<()> {
        self.garder(|| {
            #[cfg(test)]
            super::reglages_d_essai::paniquer_si(
                super::reglages_d_essai::Endroit::DansPostCopyItem,
            );
            self.apres_copie_ou_deplacement(true, &psiitem, psznewname, hrcopy, &psinewlycreated);
            #[cfg(test)]
            super::reglages_d_essai::arreter_entre_deux(
                &self.annulation,
                self.dits.borrow().nombre(),
            );
            Ok(())
        })
    }

    fn PreDeleteItem(&self, dwflags: u32, psiitem: Ref<IShellItem>) -> Result<()> {
        self.garder(|| {
            self.avant()?;
            self.refuser_un_effacement(dwflags, &psiitem)?;
            self.refuser_sans_garant(&psiitem)
        })
    }

    fn PostDeleteItem(
        &self,
        _dwflags: u32,
        psiitem: Ref<IShellItem>,
        hrdelete: HRESULT,
        psinewlycreated: Ref<IShellItem>,
    ) -> Result<()> {
        self.garder(|| {
            let origine = psiitem.as_ref().and_then(chemin_de);
            let sommet = self.est_sommet(origine.as_deref());
            if hrdelete.is_ok() {
                self.quitte(origine.as_deref());
            }
            // Dit effacé sans être à la corbeille, et encore là : rien n'est sûr.
            let ignore = hrdelete == COPYENGINE_S_USER_IGNORED;
            let encore_la = || origine.as_deref().is_some_and(|o| !disparu(o));
            if sommet && (hrdelete.is_err() || ignore || !psinewlycreated.is_null() || !encore_la())
            {
                self.dit(origine.as_deref());
            }
            if hrdelete.is_err() {
                self.echec(origine.as_deref(), None, hrdelete);
            } else if hrdelete == COPYENGINE_S_USER_IGNORED {
                self.recolte.borrow_mut().saute();
            } else if let (true, Some(origine)) = (sommet, origine) {
                match psinewlycreated.as_ref() {
                    // Dans la corbeille : le fichier `$R…` qui le garde.
                    Some(element) => self
                        .recolte
                        .borrow_mut()
                        .mis_a_la_corbeille(origine, nom_d_analyse(element)),
                    // Effacé pour de bon, s'il a sûrement disparu (sinon, la fin le dira).
                    None => {
                        if disparu(&origine) {
                            // Windows avait dit la corbeille : au moins, aucun autre ne suit.
                            if self.corbeille_ou_rien {
                                self.arreter_sur(format!(
                                    "Windows a effacé {} au lieu de le mettre à la corbeille. L'opération s'est \
                                     arrêtée là.",
                                    citer(&self.nom_a_dire(&origine))
                                ));
                            }
                            self.recolte.borrow_mut().efface_pour_de_bon(origine);
                        } else {
                            self.a_revoir.borrow_mut().push(origine);
                        }
                    }
                }
            }
            self.element_fait(sommet);
            Ok(())
        })
    }

    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        self.garder(|| self.avant())
    }

    fn PostNewItem(
        &self,
        _dwflags: u32,
        _psidestinationfolder: Ref<IShellItem>,
        psznewname: &PCWSTR,
        _psztemplatename: &PCWSTR,
        _dwfileattributes: u32,
        hrnew: HRESULT,
        psinewitem: Ref<IShellItem>,
    ) -> Result<()> {
        self.garder(|| {
            self.dit(None);
            if hrnew.is_err() {
                self.echec(None, texte(psznewname), hrnew);
            } else if let Some(nouveau) = psinewitem.as_ref().and_then(chemin_de) {
                self.recolte.borrow_mut().cree(nouveau);
            } else {
                self.recolte.borrow_mut().saute();
            }
            self.element_fait(true);
            Ok(())
        })
    }

    fn UpdateProgress(&self, iworktotal: u32, iworksofar: u32) -> Result<()> {
        self.garder(|| {
            let envoi =
                self.avancement
                    .borrow_mut()
                    .travail(iworksofar, iworktotal, Instant::now());
            self.envoyer(envoi);
            #[cfg(test)]
            if (1..iworktotal).contains(&iworksofar) {
                super::reglages_d_essai::arreter_en_copiant(
                    &self.annulation,
                    iworksofar,
                    iworktotal,
                );
            }
            // Au milieu d'un gros fichier, seul cet événement arrive : Windows s'arrête là et retire
            // ce qu'il avait écrit. À la fin du travail, il n'y a plus rien à arrêter.
            if iworktotal > 0 && iworksofar >= iworktotal {
                return Ok(());
            }
            self.avant()
        })
    }

    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }

    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }

    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

/// L'arrêt demandé par Récif (`ERROR_CANCELLED`) ou par la fenêtre de Windows.
pub(super) fn est_un_arret(hr: HRESULT) -> bool {
    hr == HRESULT::from_win32(ERROR_CANCELLED.0) || hr == COPYENGINE_E_USER_CANCELLED
}

/// Le chemin d'un élément du shell, unité pour unité.
pub(super) fn chemin_de(element: &IShellItem) -> Option<PathBuf> {
    nom_du_shell(element, SIGDN_FILESYSPATH).map(PathBuf::from)
}

/// Le nom d'analyse d'un élément (`SIGDN_DESKTOPABSOLUTEPARSING`), unité pour unité.
fn nom_d_analyse(element: &IShellItem) -> Option<PathBuf> {
    nom_du_shell(element, SIGDN_DESKTOPABSOLUTEPARSING).map(PathBuf::from)
}

fn nom_du_shell(element: &IShellItem, forme: SIGDN) -> Option<OsString> {
    // SAFETY: `element` est un élément valide ; la chaîne rendue est allouée par COM, copiée
    // puis rendue par `CoTaskMemFree`.
    unsafe {
        let nom = element.GetDisplayName(forme).ok()?;
        let copie = OsString::from_wide(nom.as_wide());
        CoTaskMemFree(Some(nom.0 as *const _));
        Some(copie)
    }
}

/// Une chaîne de Windows, qui peut être nulle (après un arrêt).
fn texte(chaine: &PCWSTR) -> Option<OsString> {
    // SAFETY: non nulle, la chaîne est terminée par 0 et valide pendant l'appel du puits.
    (!chaine.is_null()).then(|| OsString::from_wide(unsafe { chaine.as_wide() }))
}
