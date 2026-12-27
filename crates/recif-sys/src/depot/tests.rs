//! Les essais de la cible de dépôt : ses méthodes OLE sont appelées directement, comme le ferait
//! `DoDragDrop`, sans glisser réel, sans fenêtre et sans entrée simulée. Les objets de données
//! sont en mémoire ou ceux du shell, sur des fichiers d'un dossier temporaire.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use recif_core::citation::{citer, sans_delimiteurs};
use recif_core::depot::{EffetsDepot, Touches};
use windows::Win32::Foundation::POINTL;
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE, DROPEFFECT_NONE, MK_ALT,
};
use windows::Win32::System::SystemServices::{
    MK_CONTROL, MK_LBUTTON, MK_RBUTTON, MK_SHIFT, MODIFIERKEYS_FLAGS,
};
use windows::Win32::UI::Shell::{
    DROPIMAGE_COPY, DROPIMAGE_INVALID, DROPIMAGE_MOVE, DROPIMAGE_NONE, DROPIMAGETYPE,
};

use super::source::{VuParLaSource, source_de};
use super::*;
use crate::com::OleSta;
use crate::donnees::{FormatEffet, donnees_de_fichiers, donnees_du_shell, lire_effet};
use crate::essais::nom_long;

/// OLE pour le fil du test : les objets du shell le demandent.
fn ole() -> OleSta {
    OleSta::initialiser().expect("OLE sur le fil du test")
}

/// Un chemin qui n'existe pas : l'objet en mémoire ne touche pas au disque.
fn a() -> PathBuf {
    PathBuf::from(r"C:\essai récif\a.txt")
}

/// Ce que l'hôte a reçu d'un survol ou d'un dépôt.
type Recu = (IDataObject, i32, i32, Touches, EffetsDepot);

/// Un hôte qui note ce qu'il reçoit et rend ce qu'on lui dit.
struct HoteEssai {
    effet: Cell<EffetsDepot>,
    issue: Cell<Issue>,
    entrees: Cell<u32>,
    survols: RefCell<Vec<Recu>>,
    sorties: Cell<u32>,
    depots: RefCell<Vec<Recu>>,
}

impl HoteEssai {
    fn rendant(effet: EffetsDepot, issue: Issue) -> Rc<Self> {
        Rc::new(Self {
            effet: Cell::new(effet),
            issue: Cell::new(issue),
            entrees: Cell::new(0),
            survols: RefCell::default(),
            sorties: Cell::new(0),
            depots: RefCell::default(),
        })
    }
}

impl Hote for HoteEssai {
    fn entree(&self, fenetre: Option<isize>) {
        assert_eq!(fenetre, None, "les essais n'ont pas de fenêtre");
        self.entrees.set(self.entrees.get() + 1);
    }

    fn survol(
        &self,
        donnees: &IDataObject,
        x: i32,
        y: i32,
        touches: Touches,
        permis: EffetsDepot,
    ) -> EffetsDepot {
        self.survols
            .borrow_mut()
            .push((donnees.clone(), x, y, touches, permis));
        self.effet.get()
    }

    fn sortie(&self) {
        self.sorties.set(self.sorties.get() + 1);
    }

    fn deposer(
        &self,
        donnees: &IDataObject,
        x: i32,
        y: i32,
        touches: Touches,
        permis: EffetsDepot,
    ) -> Issue {
        self.depots
            .borrow_mut()
            .push((donnees.clone(), x, y, touches, permis));
        self.issue.get()
    }
}

const COPIE_OU_DEPLACEMENT: DROPEFFECT = DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0);

fn entrer(cible: &IDropTarget, donnees: &IDataObject, touches: MODIFIERKEYS_FLAGS) -> DROPEFFECT {
    let mut effet = COPIE_OU_DEPLACEMENT;
    // SAFETY: objet et effet valides pendant l'appel.
    unsafe { cible.DragEnter(donnees, touches, POINTL { x: 40, y: 60 }, &mut effet) }.unwrap();
    effet
}

fn deposer(cible: &IDropTarget, donnees: &IDataObject, touches: MODIFIERKEYS_FLAGS) -> DROPEFFECT {
    let mut effet = COPIE_OU_DEPLACEMENT;
    // SAFETY: objet et effet valides pendant l'appel.
    unsafe { cible.Drop(donnees, touches, POINTL { x: 42, y: 62 }, &mut effet) }.unwrap();
    effet
}

#[test]
fn cible_ole_appelle_l_hote() {
    let _ole = ole();
    let hote = HoteEssai::rendant(EffetsDepot::COPIE, Issue::ParRecif(EffetsDepot::COPIE));
    let cible = CibleDepot::nouvelle(None, hote.clone());
    let donnees = donnees_de_fichiers(&[a()], EffetsDepot::COPIE);
    let permis = EffetsDepot(EffetsDepot::COPIE.0 | EffetsDepot::DEPLACEMENT.0);

    // Ctrl tenu à l'entrée : l'effet est celui que rend l'hôte.
    assert_eq!(
        entrer(&cible, &donnees, MK_CONTROL | MK_LBUTTON),
        DROPEFFECT_COPY
    );
    {
        let survols = hote.survols.borrow();
        let (recues, x, y, touches, permis_vus) = survols.last().unwrap();
        assert_eq!(recues, &donnees);
        // Sans fenêtre, le point reste celui de l'écran.
        assert_eq!((*x, *y), (40, 60));
        assert_eq!(
            *touches,
            Touches {
                ctrl: true,
                ..Touches::default()
            }
        );
        assert_eq!(*permis_vus, permis);
    }
    assert_eq!(hote.entrees.get(), 1, "l'entrée est dite avant le survol");

    // `DragOver` ne porte pas les données : la cible rend celles de l'entrée à l'hôte.
    hote.effet.set(EffetsDepot::DEPLACEMENT);
    let mut effet = COPIE_OU_DEPLACEMENT;
    // SAFETY: effet valide pendant l'appel.
    unsafe { cible.DragOver(MK_SHIFT | MK_LBUTTON, POINTL { x: 41, y: 61 }, &mut effet) }.unwrap();
    assert_eq!(effet, DROPEFFECT_MOVE);
    {
        let survols = hote.survols.borrow();
        assert_eq!(survols.len(), 2);
        let (recues, x, y, touches, _) = survols.last().unwrap();
        assert_eq!(recues, &donnees);
        assert_eq!((*x, *y), (41, 61));
        assert!(touches.maj && !touches.ctrl && !touches.alt);
    }

    // Le dépôt reçoit les mêmes données, Alt compris.
    assert_eq!(
        deposer(&cible, &donnees, MODIFIERKEYS_FLAGS(MK_ALT)),
        DROPEFFECT_COPY
    );
    {
        let depots = hote.depots.borrow();
        assert_eq!(depots.len(), 1);
        let (recues, x, y, touches, permis_vus) = &depots[0];
        assert_eq!(recues, &donnees);
        assert_eq!((*x, *y), (42, 62));
        assert!(touches.alt && !touches.ctrl && !touches.maj);
        assert_eq!(*permis_vus, permis);
    }
    assert_eq!(hote.sorties.get(), 0, "un dépôt n'est pas une sortie");

    // Un second passage, quitté sans dépôt : la sortie est dite, et un survol égaré ensuite
    // ne va plus à l'hôte.
    entrer(&cible, &donnees, MODIFIERKEYS_FLAGS(0));
    assert_eq!(hote.entrees.get(), 2, "chaque entrée est dite");
    // SAFETY: simple appel.
    unsafe { cible.DragLeave() }.unwrap();
    assert_eq!(hote.sorties.get(), 1);
    let survols_avant = hote.survols.borrow().len();
    let mut effet = COPIE_OU_DEPLACEMENT;
    // SAFETY: effet valide pendant l'appel.
    unsafe { cible.DragOver(MODIFIERKEYS_FLAGS(0), POINTL { x: 1, y: 1 }, &mut effet) }.unwrap();
    assert_eq!(effet, DROPEFFECT_NONE);
    assert_eq!(hote.survols.borrow().len(), survols_avant);
}

#[test]
fn chaque_appel_d_ole_reveille_le_battement_du_glisser() {
    // L'hôte a pu poser une minuterie de l'interface (le défilement d'un dépôt) : pendant un
    // glisser parti de Récif, le battement la suit sans attendre sa veille (R223).
    let _ole = ole();
    let hote = HoteEssai::rendant(EffetsDepot::COPIE, Issue::ParRecif(EffetsDepot::COPIE));
    let cible = CibleDepot::nouvelle(None, hote.clone());
    let donnees = donnees_de_fichiers(&[a()], EffetsDepot::COPIE);
    let avant = crate::glisser::reveils();
    entrer(&cible, &donnees, MK_LBUTTON);
    assert_eq!(crate::glisser::reveils(), avant + 1, "à l'entrée");
    let mut effet = COPIE_OU_DEPLACEMENT;
    // SAFETY: effet valide pendant l'appel.
    unsafe { cible.DragOver(MK_LBUTTON, POINTL { x: 41, y: 61 }, &mut effet) }.unwrap();
    assert_eq!(crate::glisser::reveils(), avant + 2, "au survol");
    // SAFETY: simple appel.
    unsafe { cible.DragLeave() }.unwrap();
    assert_eq!(crate::glisser::reveils(), avant + 3, "à la sortie");
    entrer(&cible, &donnees, MK_LBUTTON);
    deposer(&cible, &donnees, MODIFIERKEYS_FLAGS(0));
    assert_eq!(crate::glisser::reveils(), avant + 5, "au dépôt");
}

#[test]
fn depot_pose_l_effet_accompli() {
    let _ole = ole();
    use EffetsDepot as E;
    let cas = [
        // Déplacement optimisé (R76) : la source ne doit rien effacer, Récif a déplacé.
        (
            Issue::ParRecif(E::DEPLACEMENT),
            DROPEFFECT_NONE,
            Some(E::AUCUN),
            Some(E::DEPLACEMENT),
        ),
        (
            Issue::ParRecif(E::COPIE),
            DROPEFFECT_COPY,
            Some(E::COPIE),
            Some(E::COPIE),
        ),
        // Refusé : rien n'est posé.
        (Issue::ParRecif(E::AUCUN), DROPEFFECT_NONE, None, None),
        // Le shell a fait le dépôt : il pose lui-même ce qu'il a fait.
        (Issue::ParLeShell(E::COPIE), DROPEFFECT_COPY, None, None),
        // Différé (une source asynchrone, le menu du bouton droit) : l'effet est rendu, les
        // formats attendent la fin.
        (Issue::Differe(E::DEPLACEMENT), DROPEFFECT_NONE, None, None),
        (Issue::Differe(E::COPIE), DROPEFFECT_COPY, None, None),
    ];
    for (issue, rendu, accompli, logique) in cas {
        let hote = HoteEssai::rendant(E::COPIE, issue);
        let cible = CibleDepot::nouvelle(None, hote.clone());
        let donnees = donnees_de_fichiers(&[a()], E::COPIE);
        entrer(&cible, &donnees, MODIFIERKEYS_FLAGS(0));
        assert_eq!(
            deposer(&cible, &donnees, MODIFIERKEYS_FLAGS(0)),
            rendu,
            "{issue:?}"
        );
        assert_eq!(
            lire_effet(&donnees, FormatEffet::Accompli),
            accompli,
            "{issue:?}"
        );
        assert_eq!(
            lire_effet(&donnees, FormatEffet::Logique),
            logique,
            "{issue:?}"
        );
    }
}

/// La description posée dans l'objet : son genre, son message et son insertion.
fn description(donnees: &IDataObject) -> Option<(DROPIMAGETYPE, String, String)> {
    let octets = crate::donnees::lire_format(donnees, CFSTR_DROPDESCRIPTION)?;
    let genre = DROPIMAGETYPE(i32::from_le_bytes(*octets.first_chunk()?));
    let unites: Vec<u16> = octets[4..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&paire| u16::from_le_bytes(paire))
        .collect();
    let texte = |tranche: &[u16]| {
        let fin = tranche
            .iter()
            .position(|&u| u == 0)
            .unwrap_or(tranche.len());
        String::from_utf16(&tranche[..fin]).unwrap()
    };
    Some((genre, texte(&unites[..260]), texte(&unites[260..520])))
}

#[test]
fn description_posee() {
    let _ole = ole();
    let dossier = tempfile::Builder::new()
        .prefix("recif-depot-")
        .tempdir()
        .unwrap();
    let fichier = nom_long(dossier.path()).join("x.txt");
    fs::write(&fichier, "x").unwrap();
    let donnees = donnees_du_shell(&[fichier]).unwrap();

    decrire(&donnees, EffetsDepot::DEPLACEMENT, "Photos");
    let attendu = |genre, message: &str, nom: &str| Some((genre, message.into(), nom.into()));
    // Entre guillemets, sans les isolants de `citer` : Windows les dessinerait peut-être.
    let photos = sans_delimiteurs(&citer("Photos"));
    assert_eq!(photos, "« Photos »");
    assert_eq!(
        description(&donnees),
        attendu(DROPIMAGE_MOVE, "Déplacer vers %1", &photos)
    );
    decrire(&donnees, EffetsDepot::COPIE, "Photos");
    assert_eq!(
        description(&donnees),
        attendu(DROPIMAGE_COPY, "Copier dans %1", &photos)
    );
    // Refusé : le curseur interdit, sans texte.
    decrire(&donnees, EffetsDepot::AUCUN, "Photos");
    assert_eq!(description(&donnees), attendu(DROPIMAGE_NONE, "", ""));
    // Refusé par une page : le même curseur, et pourquoi.
    decrire_le_refus_d_une_page(&donnees);
    let pourquoi = "À déposer d'abord dans un dossier";
    assert_eq!(description(&donnees), attendu(DROPIMAGE_NONE, pourquoi, ""));
    effacer_la_description(&donnees);
    assert_eq!(description(&donnees), attendu(DROPIMAGE_INVALID, "", ""));

    // Un nom trop long pour la place se coupe, et reste cité en entier.
    let long = "n".repeat(300);
    decrire(&donnees, EffetsDepot::COPIE, &long);
    let (_, _, insertion) = description(&donnees).unwrap();
    assert!(
        insertion.encode_utf16().count() < 260,
        "{}",
        insertion.len()
    );
    assert!(insertion.starts_with("« nnn"), "{insertion}");
    assert!(insertion.ends_with("… »"), "{insertion}");
}

#[test]
fn cible_du_shell_d_un_dossier() {
    let _ole = ole();
    let racine = tempfile::Builder::new()
        .prefix("recif-depot-")
        .tempdir()
        .unwrap();
    let racine_longue = nom_long(racine.path());
    let source = racine_longue.join("a").join("x.txt");
    let dossier = racine_longue.join("b");
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::create_dir_all(&dossier).unwrap();
    fs::write(&source, "x").unwrap();
    let donnees = donnees_du_shell(std::slice::from_ref(&source)).unwrap();
    let permis = EffetsDepot(EffetsDepot::COPIE.0 | EffetsDepot::DEPLACEMENT.0);

    // Le dossier du shell dit ce qu'il ferait : Ctrl copie. Rien n'est déposé.
    let cible = cible_du_shell(&dossier, None).unwrap();
    let ctrl = Touches {
        ctrl: true,
        ..Touches::default()
    };
    assert_eq!(
        cible.entrer(&donnees, None, 0, 0, ctrl, permis),
        Some(EffetsDepot::COPIE)
    );
    cible.quitter();
    assert!(source.exists());
    assert_eq!(fs::read_dir(&dossier).unwrap().count(), 0);

    assert!(cible_du_shell(&racine_longue.join("parti"), None).is_err());
}

#[test]
fn le_bouton_droit_est_retenu_jusqu_au_depot() {
    let _ole = ole();
    let hote = HoteEssai::rendant(EffetsDepot::COPIE, Issue::ParRecif(EffetsDepot::AUCUN));
    let cible = CibleDepot::nouvelle(None, hote.clone());
    let donnees = donnees_de_fichiers(&[a()], EffetsDepot::COPIE);

    // Entré au bouton droit ; au dépôt, le bouton vient d'être lâché : la cible s'en souvient.
    entrer(&cible, &donnees, MK_RBUTTON);
    assert!(hote.survols.borrow()[0].3.droit);
    deposer(&cible, &donnees, MODIFIERKEYS_FLAGS(0));
    assert!(hote.depots.borrow()[0].3.droit);

    // Le glissé suivant, au bouton gauche, ne l'est plus.
    entrer(&cible, &donnees, MK_LBUTTON);
    deposer(&cible, &donnees, MODIFIERKEYS_FLAGS(0));
    assert!(!hote.depots.borrow()[1].3.droit);

    // Et la cible du shell le reçoit : son menu suit un glissé au bouton droit.
    let droit = Touches {
        droit: true,
        ..Touches::default()
    };
    assert_eq!(etat_de(droit), MK_RBUTTON);
    assert_eq!(etat_de(Touches::default()), MK_LBUTTON);
    assert_eq!(
        touches_de(MK_RBUTTON | MK_CONTROL),
        Touches {
            ctrl: true,
            ..droit
        }
    );
}

fn source_asynchrone(asynchrone: bool) -> (IDataObject, Rc<VuParLaSource>) {
    source_de(donnees_de_fichiers(&[a()], EffetsDepot::COPIE), asynchrone)
}

#[test]
fn une_source_asynchrone_attend_la_fin_du_depot() {
    let _ole = ole();
    use EffetsDepot as E;

    // Sans le mode asynchrone (ou sans l'interface), rien ne commence : le dépôt n'attend pas.
    let (donnees, vu) = source_asynchrone(false);
    assert!(commencer_asynchrone(&donnees).is_none());
    assert!(!vu.commencee.get());
    assert!(commencer_asynchrone(&donnees_de_fichiers(&[a()], E::COPIE)).is_none());

    // Un déplacement : la source garde ses fichiers jusqu'à la fin, puis apprend ce qui a été
    // fait, comme au dépôt synchrone (R76).
    let (donnees, vu) = source_asynchrone(true);
    let depot = commencer_asynchrone(&donnees).expect("la source le permet");
    assert!(vu.commencee.get());
    assert_eq!(vu.fin.get(), None);
    assert_eq!(lire_effet(&donnees, FormatEffet::Accompli), None);
    depot.finir(Some(E::DEPLACEMENT));
    assert_eq!(vu.fin.get(), Some((S_OK, E::AUCUN.0)));
    assert_eq!(lire_effet(&donnees, FormatEffet::Accompli), Some(E::AUCUN));
    assert_eq!(
        lire_effet(&donnees, FormatEffet::Logique),
        Some(E::DEPLACEMENT)
    );

    // Une copie.
    let (donnees, vu) = source_asynchrone(true);
    commencer_asynchrone(&donnees)
        .unwrap()
        .finir(Some(E::COPIE));
    assert_eq!(vu.fin.get(), Some((S_OK, E::COPIE.0)));

    // Le menu annulé : fini, rien de fait, aucun format.
    let (donnees, vu) = source_asynchrone(true);
    commencer_asynchrone(&donnees)
        .unwrap()
        .finir(Some(E::AUCUN));
    assert_eq!(vu.fin.get(), Some((S_OK, E::AUCUN.0)));
    assert_eq!(lire_effet(&donnees, FormatEffet::Accompli), None);

    // Raté, ou lâché sans fin : la source l'apprend quand même.
    let (donnees, vu) = source_asynchrone(true);
    commencer_asynchrone(&donnees).unwrap().finir(None);
    assert_eq!(vu.fin.get(), Some((E_ABORT, E::AUCUN.0)));
    let (donnees, vu) = source_asynchrone(true);
    drop(commencer_asynchrone(&donnees));
    assert_eq!(vu.fin.get(), Some((E_ABORT, E::AUCUN.0)));
}

#[test]
fn un_depot_differe_par_la_cible_ole() {
    let _ole = ole();
    use EffetsDepot as E;
    // L'hôte commence l'asynchrone au dépôt et rend `Differe` : la cible rend l'effet sans
    // poser les formats, que la fin pose.
    let (donnees, vu) = source_asynchrone(true);
    let hote = HoteEssai::rendant(E::COPIE, Issue::Differe(E::COPIE));
    let cible = CibleDepot::nouvelle(None, hote.clone());
    entrer(&cible, &donnees, MODIFIERKEYS_FLAGS(0));
    let depot = commencer_asynchrone(&donnees).unwrap();
    assert_eq!(
        deposer(&cible, &donnees, MODIFIERKEYS_FLAGS(0)),
        DROPEFFECT_COPY
    );
    assert_eq!(lire_effet(&donnees, FormatEffet::Accompli), None);
    assert_eq!(vu.fin.get(), None);
    depot.finir(Some(E::COPIE));
    assert_eq!(lire_effet(&donnees, FormatEffet::Accompli), Some(E::COPIE));
    assert_eq!(vu.fin.get(), Some((S_OK, E::COPIE.0)));
}
