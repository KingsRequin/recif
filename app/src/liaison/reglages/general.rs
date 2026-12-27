//! La rubrique « Général » : le thème, le dossier au démarrage, les fichiers cachés et la vue d'un dossier jamais réglé.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use recif_core::chemin::{lettre_du_chemin, memes_composants, parent};
use recif_core::reglages::{ChampDeVue, Changement, ChoixDuTheme, Reglages};
use recif_core::tri::{Colonne, Tri};
use recif_core::vues::{Affichage, GenreVue};
use recif_sys::coquille::{AChoisir, Boite};
use recif_ui::{LigneDeReglage, SorteDeLigne};

use super::Acte;
use super::lignes::{bascule, chemin, choix, gestes, ligne, titre};
use crate::exterieur::{self, Relu};
use crate::incidents::sur_la_boucle;
use crate::liaison::{Liaison, a_chaque_fenetre};
use crate::navigation::dossier_de_depart;
use crate::reglages;

const THEME: &str = "theme";
const DEPART: &str = "depart";
const CACHES: &str = "caches";
const VUE: &str = "vue";
const TAILLE: &str = "taille";
const TRI: &str = "tri";

const THEMES: [(ChoixDuTheme, &str); 3] = [
    (ChoixDuTheme::CommeWindows, "Comme Windows"),
    (ChoixDuTheme::Sombre, "Sombre"),
    (ChoixDuTheme::Clair, "Clair"),
];

const VUES: [(GenreVue, &str); 3] = [
    (GenreVue::Details, "Détails"),
    (GenreVue::Miniatures, "Miniatures"),
    (GenreVue::Compacte, "Compacte"),
];

/// La largeur des miniatures ; une autre, réglée à la main, montre la plus proche.
const TAILLES: [(u16, &str); 4] = [
    (96, "Petite"),
    (132, "Moyenne"),
    (180, "Grande"),
    (260, "Très grande"),
];

/// La colonne, puis son sens (vrai : croissant).
const TRIS: [((Colonne, bool), &str); 8] = [
    ((Colonne::Nom, true), "Nom, de A à Z"),
    ((Colonne::Nom, false), "Nom, de Z à A"),
    ((Colonne::Modifie, false), "Plus récents d'abord"),
    ((Colonne::Modifie, true), "Plus anciens d'abord"),
    ((Colonne::Taille, false), "Plus gros d'abord"),
    ((Colonne::Taille, true), "Plus petits d'abord"),
    ((Colonne::Type, true), "Type, de A à Z"),
    ((Colonne::Type, false), "Type, de Z à A"),
];

/// Ce qu'est le dossier au démarrage, au dernier regard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Vu {
    La,
    Parti,
    Muet,
    PasUnDossier,
}

thread_local! {
    static VU: RefCell<Option<(PathBuf, Vu)>> = const { RefCell::new(None) };
}

/// Regarde, sur un ouvrier, si le dossier au démarrage est là ; les pages ouvertes le diront.
pub(super) fn regarder_le_depart() {
    let depart = dossier_de_depart(None);
    // La racine d'un disque ne se relit pas comme un élément : la liste des disques dit s'il est là.
    if parent(&depart).is_none() {
        return;
    }
    let vise = depart.clone();
    let rendre = Arc::new(move |relus: Vec<Relu>| {
        let vu = match relus.first() {
            Some(Relu::La(entree)) if !entree.est_dossier => Vu::PasUnDossier,
            Some(Relu::La(_) | Relu::Refuse) => Vu::La,
            Some(Relu::Absent) => Vu::Parti,
            Some(Relu::Illisible) | None => Vu::Muet,
        };
        let depart = vise.clone();
        let noter = move || {
            VU.set(Some((depart, vu)));
            a_chaque_fenetre(Liaison::remontrer_les_reglages);
        };
        sur_la_boucle(|| "le regard sur le dossier au démarrage", noter);
    });
    exterieur::avec(|e| e.relire(vec![depart], rendre));
}

/// Ce qu'on en sait ; rien tant qu'aucun regard n'a répondu.
fn vu(liaison: &Liaison, depart: &Path) -> Option<Vu> {
    if parent(depart).is_none() {
        let lettre = lettre_du_chemin(depart)?;
        let la = liaison.barre.a_le_disque(lettre);
        return Some(if la { Vu::La } else { Vu::Muet });
    }
    VU.with_borrow(|vu| {
        let (dossier, vu) = vu.as_ref()?;
        (dossier == depart).then_some(*vu)
    })
}

/// Le dossier que montre le panneau actif, s'il peut devenir celui du démarrage : ce ne l'est pas déjà, écrit autrement.
fn montre(liaison: &Liaison) -> Option<String> {
    let montre = liaison.nav.panneau().dossier()?;
    if memes_composants(montre, &dossier_de_depart(None)) {
        return None;
    }
    montre.to_str().map(str::to_owned)
}

/// Le rang de la valeur que `est` reconnaît.
fn rang<T>(valeurs: &[(T, &str)], est: impl Fn(&T) -> bool) -> usize {
    let rang = valeurs.iter().position(|(valeur, _)| est(valeur));
    rang.unwrap_or_default()
}

fn noms<'a, T>(valeurs: &[(T, &'a str)]) -> Vec<&'a str> {
    valeurs.iter().map(|(_, nom)| *nom).collect()
}

fn rang_de_la_taille(mini: u16) -> usize {
    let ecart = |rang: &usize| TAILLES[*rang].0.abs_diff(mini);
    (0..TAILLES.len()).min_by_key(ecart).unwrap_or_default()
}

pub(super) fn lignes(liaison: &Liaison) -> Vec<LigneDeReglage> {
    let mut lignes = Vec::new();
    reglages::avec(|r| {
        let origine = Reglages::default();
        lignes.push(LigneDeReglage {
            change: r.theme != origine.theme,
            ..choix(
                THEME,
                "palette",
                "Thème",
                &noms(&THEMES),
                rang(&THEMES, |t| *t == r.theme),
            )
        });
        lignes.push(depart(liaison, r, &origine));
        lignes.push(LigneDeReglage {
            change: r.voir_caches != origine.voir_caches,
            ..bascule(CACHES, "eye", "Montrer les fichiers cachés", r.voir_caches)
        });
        lignes.push(LigneDeReglage {
            detail: "Celle des dossiers dont tu n'as pas réglé l'affichage.".into(),
            ..titre("titre.vue", "Vue par défaut")
        });
        de_la_vue(&r.vue_par_defaut, &origine.vue_par_defaut, &mut lignes);
    });
    lignes
}

fn depart(liaison: &Liaison, r: &Reglages, origine: &Reglages) -> LigneDeReglage {
    let absent = match vu(liaison, &dossier_de_depart(None)) {
        None | Some(Vu::La) => "",
        Some(Vu::Parti) => "Ce dossier n'existe plus.",
        Some(Vu::Muet) => "Ce dossier ne répond pas.",
        Some(Vu::PasUnDossier) => "Ce n'est pas un dossier.",
    };
    let note = match absent {
        "" => String::new(),
        _ => format!("{absent} Récif s'ouvre sur ton dossier personnel à la place."),
    };
    let tous = [("Changer…", ""), ("Prendre le dossier montré", "")];
    let combien = 1 + usize::from(montre(liaison).is_some());
    LigneDeReglage {
        chemin: chemin(&r.dossier_demarrage),
        note: note.into(),
        gestes: gestes(&tous[..combien]),
        change: r.dossier_demarrage != origine.dossier_demarrage,
        ..ligne(SorteDeLigne::Chemin, DEPART, "folder-open", "Au démarrage")
    }
}

fn de_la_vue(defaut: &Affichage, origine: &Affichage, lignes: &mut Vec<LigneDeReglage>) {
    let genre = defaut.vue.genre;
    lignes.push(LigneDeReglage {
        change: genre != origine.vue.genre,
        ..choix(
            VUE,
            "layout-grid",
            "Affichage",
            &noms(&VUES),
            rang(&VUES, |v| *v == genre),
        )
    });
    if genre == GenreVue::Miniatures {
        let mini = defaut.vue.mini;
        lignes.push(LigneDeReglage {
            change: mini != origine.vue.mini,
            ..choix(
                TAILLE,
                "maximize-2",
                "Taille",
                &noms(&TAILLES),
                rang_de_la_taille(mini),
            )
        });
    }
    let sens = |tri: &Tri| (tri.colonne, tri.croissant);
    let tri = sens(&defaut.tri);
    let mut tris = noms(&TRIS);
    let connu = TRIS.iter().position(|(valeur, _)| *valeur == tri);
    if connu.is_none() {
        tris.push("Celui du fichier");
    }
    lignes.push(LigneDeReglage {
        change: tri != sens(&origine.tri),
        ..choix(
            TRI,
            "arrow-down-up",
            "Tri",
            &tris,
            connu.unwrap_or(TRIS.len()),
        )
    });
}

pub(super) fn agir(liaison: &mut Liaison, cle: &str, acte: Acte) {
    let vue = |champ| reglages::changer(Changement::Vue(champ));
    let trier = |colonne, croissant| {
        reglages::changer_ensemble([
            Changement::Vue(ChampDeVue::Colonne(colonne)),
            Changement::Vue(ChampDeVue::Croissant(croissant)),
        ]);
    };
    let origine = Reglages::default();
    match (cle, acte) {
        (THEME, Acte::Prendre(rang)) => {
            if let Some((theme, _)) = THEMES.get(rang) {
                reglages::changer(Changement::Theme(*theme));
            }
        }
        (THEME, Acte::Remettre) => reglages::changer(Changement::Theme(origine.theme)),
        (DEPART, Acte::Faire(0)) => liaison.choisir_le_depart(),
        (DEPART, Acte::Faire(_)) => {
            if let Some(montre) = montre(liaison) {
                reglages::changer(Changement::Depart(montre));
            }
        }
        (DEPART, Acte::Remettre) => reglages::changer(Changement::Depart(String::new())),
        (CACHES, Acte::Choisir) => {
            let montres = reglages::avec(|r| r.voir_caches);
            reglages::changer(Changement::Caches(!montres));
        }
        (CACHES, Acte::Remettre) => reglages::changer(Changement::Caches(origine.voir_caches)),
        (VUE, Acte::Prendre(rang)) => {
            if let Some((genre, _)) = VUES.get(rang) {
                vue(ChampDeVue::Genre(*genre));
            }
        }
        (VUE, Acte::Remettre) => vue(ChampDeVue::Genre(origine.vue_par_defaut.vue.genre)),
        (TAILLE, Acte::Prendre(rang)) => {
            if let Some((mini, _)) = TAILLES.get(rang) {
                vue(ChampDeVue::Mini(*mini));
            }
        }
        (TAILLE, Acte::Remettre) => vue(ChampDeVue::Mini(origine.vue_par_defaut.vue.mini)),
        (TRI, Acte::Prendre(rang)) => {
            if let Some(((colonne, croissant), _)) = TRIS.get(rang) {
                trier(*colonne, *croissant);
            }
        }
        (TRI, Acte::Remettre) => {
            let tri = origine.vue_par_defaut.tri;
            trier(tri.colonne, tri.croissant);
        }
        _ => {}
    }
}

impl Liaison {
    /// « Changer… » : la boîte de Windows, qui s'ouvre sur le dossier réglé s'il est là.
    fn choisir_le_depart(&mut self) {
        let depart = dossier_de_depart(None);
        let la = vu(self, &depart) == Some(Vu::La);
        let boite = Boite {
            quoi: AChoisir::Dossier,
            titre: "Choisir le dossier au démarrage".into(),
            depart: la.then_some(depart),
        };
        self.choisir_dans(boite, |liaison, dossier| match dossier.to_str() {
            Some(dossier) => reglages::changer(Changement::Depart(dossier.to_owned())),
            None => liaison.dire("Récif ne sait pas écrire le nom de ce dossier.".to_owned()),
        });
    }
}
