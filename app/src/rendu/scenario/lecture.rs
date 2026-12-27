//! La lecture d'un geste d'un scénario : la table TOML telle qu'elle s'écrit, puis le [`Geste`]
//! qu'elle dit, ou ce qui n'y va pas.

use std::path::{Path, PathBuf};
use std::time::Duration;

use recif_apercu::office::EvenementOffice;
use recif_apercu::video::EvenementLecteur;
use recif_core::distant::{
    Alias, CheminDistant, Defaut, Hote, LieuDistant, Manquant, NomDistant, Original, Rapporte,
};
use recif_core::extraction::Mot;
use recif_sys::chrome::Sens;
use recif_sys::menu_windows::Choix;
use recif_sys::operations::{BilanDArchive, Manque};
use recif_ui::ActionUi;
use serde::Deserialize;
use slint::platform::PointerEventButton;

use super::touches::texte_de_touche;
use super::{Appui, Geste, Quelle, Theme, element, element_de, page_de, relatif};
use crate::actions::chantier::{AvisDeManque, GenreOperation, Laisses, Originaux};

mod depots;

/// Un geste tel qu'il s'écrit : une table où une seule clé dit le geste.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GesteLu {
    choisir: Option<String>,
    ajouter: Option<String>,
    touche: Option<String>,
    ctrl: Option<bool>,
    maj: Option<bool>,
    alt: Option<bool>,
    repetitions: Option<u32>,
    saisie: Option<String>,
    partout: Option<String>,
    aussitot: Option<bool>,
    clic: Option<[f32; 2]>,
    bouton: Option<String>,
    survol: Option<[f32; 2]>,
    appui: Option<[f32; 2]>,
    relache: Option<[f32; 2]>,
    molette: Option<[f32; 3]>,
    taille: Option<[f32; 2]>,
    photo: Option<String>,
    attendre: Option<u64>,
    presse_papiers: Option<Vec<String>>,
    coupes: Option<bool>,
    operation: Option<String>,
    genre: Option<String>,
    part: Option<f32>,
    autres: Option<usize>,
    apparait: Option<String>,
    disparait: Option<String>,
    renomme: Option<[String; 2]>,
    remplace: Option<[String; 2]>,
    jonction: Option<[String; 2]>,
    montre: Option<String>,
    range: Option<[String; 2]>,
    active: Option<bool>,
    souris: Option<String>,
    lecteur: Option<String>,
    office: Option<String>,
    fenetre: Option<String>,
    position: Option<[f64; 2]>,
    video_sans_fenetre: Option<bool>,
    suspendre: Option<bool>,
    action: Option<String>,
    archive: Option<String>,
    avis: Option<String>,
    manque: Option<String>,
    manquants: Option<Vec<[String; 2]>>,
    /// Les originaux que cet avis propose d'effacer : l'alias et le dossier, puis chaque élément (« cartes/ » : un dossier).
    originaux: Option<Vec<String>>,
    /// Il propose de renvoyer une copie ouverte.
    #[serde(default)]
    renvoi: bool,
    doublons_en_cours: Option<f64>,
    comparaison_en_cours: Option<f64>,
    lancements_en_panne: Option<bool>,
    repond: Option<bool>,
    ne_repond_plus: Option<PathBuf>,
    se_tait: Option<String>,
    docker: Option<String>,
    theme: Option<Theme>,
    relus: Option<bool>,
    everything_lance: Option<bool>,
    menu_de_windows: Option<String>,
    cible_depot: Option<[f32; 2]>,
    depot: Option<[f32; 2]>,
    depot_droit: Option<[f32; 2]>,
    lache: Option<[f32; 2]>,
}

impl TryFrom<GesteLu> for Geste {
    type Error = String;

    fn try_from(lu: GesteLu) -> Result<Self, String> {
        if (lu.alt.is_some() || lu.repetitions.is_some()) && lu.touche.is_none() {
            return Err("alt et repetitions ne vont qu'avec « touche »".into());
        }
        let au_pointeur =
            lu.molette.is_some() || lu.appui.is_some() || lu.survol.is_some() || lu.lache.is_some();
        if lu.ctrl.is_some() && lu.touche.is_none() && !au_pointeur {
            return Err(
                "ctrl ne va qu'avec « touche », « molette », « appui », « survol » ou « lache »"
                    .into(),
            );
        }
        let ctrl = lu.ctrl.unwrap_or(false);
        let maj = lu.maj.unwrap_or(false);
        if lu.maj.is_some()
            && lu.touche.is_none()
            && lu.clic.is_none()
            && lu.appui.is_none()
            && lu.molette.is_none()
            && lu.menu_de_windows.is_none()
            && lu.lache.is_none()
        {
            return Err(
                "maj ne va qu'avec « touche », « clic », « appui », « molette », \
                 « menu_de_windows » ou « lache »"
                    .into(),
            );
        }
        if lu.bouton.is_some() && lu.clic.or(lu.appui).or(lu.relache).is_none() {
            return Err("bouton ne va qu'avec « clic », « appui » ou « relache »".into());
        }
        let bouton = bouton(lu.bouton.as_deref())?;
        if lu.aussitot.is_some()
            && lu.touche.is_none()
            && lu.saisie.is_none()
            && lu.choisir.is_none()
            && lu.ajouter.is_none()
            && lu.suspendre.is_none()
        {
            return Err(
                "aussitot ne va qu'avec « touche », « saisie », « choisir », « ajouter » ou « suspendre »"
                    .into(),
            );
        }
        if lu.coupes.is_some() && lu.presse_papiers.is_none() {
            return Err("coupes ne va qu'avec « presse_papiers »".into());
        }
        let de_l_operation = lu.genre.is_some() || lu.part.is_some() || lu.autres.is_some();
        if de_l_operation && lu.operation.is_none() {
            return Err("genre, part et autres ne vont qu'avec « operation »".into());
        }
        let mut gestes: Vec<Geste> = depots::gestes(&lu, ctrl, maj).collect();
        let aussitot = lu.aussitot.unwrap_or(false);
        if let Some(nom) = lu.choisir {
            gestes.push(Geste::Choisir { nom, aussitot });
        }
        if let Some(nom) = lu.ajouter {
            gestes.push(Geste::Ajouter { nom, aussitot });
        }
        if let Some(nom) = lu.touche {
            let texte =
                texte_de_touche(&nom).ok_or_else(|| format!("touche inconnue « {nom} »"))?;
            gestes.push(Geste::Touche {
                texte,
                ctrl,
                maj,
                alt: lu.alt.unwrap_or(false),
                repetitions: lu.repetitions.unwrap_or(0),
                aussitot,
            });
        }
        if let Some(texte) = lu.saisie {
            gestes.push(Geste::Saisie { texte, aussitot });
        }
        if let Some(texte) = lu.partout {
            gestes.push(Geste::Partout(texte));
        }
        if let Some([x, y]) = lu.clic {
            gestes.push(Geste::Clic { x, y, bouton, maj });
        }
        if let Some([x, y]) = lu.survol {
            gestes.push(Geste::Survol { x, y, ctrl });
        }
        if let Some([x, y]) = lu.appui {
            gestes.push(Geste::Appui(Appui {
                x,
                y,
                bouton,
                maj,
                ctrl,
            }));
        }
        if let Some([x, y]) = lu.relache {
            gestes.push(Geste::Relache { x, y, bouton });
        }
        if let Some([x, y, pas]) = lu.molette {
            gestes.push(Geste::Molette {
                x,
                y,
                pas,
                maj,
                ctrl,
            });
        }
        if let Some([largeur, hauteur]) = lu.taille {
            if !(largeur >= 1.0 && hauteur >= 1.0) {
                return Err("taille : largeur et hauteur d'au moins 1 pixel".into());
            }
            gestes.push(Geste::Taille { largeur, hauteur });
        }
        if let Some(nom) = lu.photo {
            if nom.contains(['/', '\\', ':']) || !nom.ends_with(".png") {
                return Err(format!(
                    "photo : « {nom} » n'est pas le nom d'une image .png"
                ));
            }
            gestes.push(Geste::Photo(nom));
        }
        if let Some(ms) = lu.attendre {
            gestes.push(Geste::Attendre(Duration::from_millis(ms)));
        }
        if let Some(noms) = lu.presse_papiers {
            let chemins = noms
                .iter()
                .map(|nom| relatif(nom).map(Path::to_path_buf))
                .collect::<Option<Vec<_>>>()
                .ok_or("presse_papiers : des chemins relatifs au dossier d'essai sont attendus")?;
            gestes.push(Geste::PressePapiers {
                chemins,
                coupes: lu.coupes.unwrap_or(false),
            });
        }
        if let Some(libelle) = lu.operation {
            gestes.push(operation(libelle, lu.genre, lu.part, lu.autres)?);
        }
        if let Some(texte) = lu.apparait {
            gestes.push(Geste::Apparait(
                element(&texte).map_err(|e| format!("apparait : {e}"))?,
            ));
        }
        if let Some(nom) = lu.disparait {
            gestes.push(Geste::Disparait(nom_seul("disparait", nom)?));
        }
        if let Some([nom, en]) = lu.renomme {
            gestes.push(Geste::Renomme {
                nom: nom_seul("renomme", nom)?,
                en: nom_seul("renomme", en)?,
            });
        }
        if let Some([nom, par]) = lu.remplace {
            gestes.push(Geste::Remplace {
                nom: nom_seul("remplace", nom)?,
                par: nom_seul("remplace", par)?,
            });
        }
        if let Some([nom, cible]) = lu.jonction {
            gestes.push(Geste::Jonction {
                nom: match relatif(&nom) {
                    Some(_) => nom,
                    None => {
                        return Err(format!(
                            "jonction : « {nom} » n'est pas dans le dossier d'essai"
                        ));
                    }
                },
                cible: nom_seul("jonction", cible)?,
            });
        }
        if let Some(nom) = lu.montre {
            gestes.push(Geste::Montre(nom_seul("montre", nom)?));
        }
        if let Some([page, element]) = lu.range {
            page_de(&page)?;
            element_de(&element, Path::new(r"C:\essai"))?;
            gestes.push(Geste::Range { page, element });
        }
        if let Some(active) = lu.active {
            gestes.push(Geste::Active(active));
        }
        if let Some(bouton) = lu.souris {
            gestes.push(Geste::Souris(match bouton.as_str() {
                "precedent" => Sens::Precedent,
                "suivant" => Sens::Suivant,
                _ => return Err(format!("souris : bouton inconnu « {bouton} »")),
            }));
        }
        if let Some(quelle) = lu.fenetre {
            gestes.push(Geste::Fenetre(match quelle.as_str() {
                "autre" => Quelle::Autre,
                "premiere" => Quelle::Premiere,
                "fermee" => Quelle::Fermee,
                "partante" => Quelle::Partante,
                "rouverte" => Quelle::Rouverte,
                _ => return Err(format!("fenetre : inconnue « {quelle} »")),
            }));
        }
        if let Some(quoi) = lu.office {
            gestes.push(Geste::Office(match quoi.as_str() {
                "montre" => EvenementOffice::Montre,
                "echec" => EvenementOffice::Echec,
                "aucun" => EvenementOffice::Aucun,
                "retire" => EvenementOffice::Retire,
                _ => return Err(format!("office : nouvelle inconnue « {quoi} »")),
            }));
        }
        if let Some(quoi) = lu.lecteur {
            gestes.push(Geste::Lecteur(match quoi.as_str() {
                "rien_a_lire" => EvenementLecteur::RienALire,
                "illisible" => EvenementLecteur::Erreur,
                "absent" => EvenementLecteur::Absent,
                _ => return Err(format!("lecteur : nouvelle inconnue « {quoi} »")),
            }));
        }
        if let Some([secondes, duree]) = lu.position {
            gestes.push(Geste::Lecteur(EvenementLecteur::Position {
                secondes,
                duree,
            }));
        }
        if let Some(oui) = lu.video_sans_fenetre {
            gestes.push(Geste::VideoSansFenetre(oui));
        }
        if let Some(oui) = lu.suspendre {
            if !oui {
                return Err("suspendre : seul « true » a un sens".into());
            }
            gestes.push(Geste::Suspendre { aussitot });
        }
        if let Some(part) = lu.doublons_en_cours {
            if !(0.0..=1.0).contains(&part) {
                return Err(format!("doublons_en_cours = {part}, de 0 à 1 attendue"));
            }
            gestes.push(Geste::DoublonsEnCours(part));
        }
        if let Some(nom) = lu.action {
            gestes.push(Geste::Action(match nom.as_str() {
                "compresser" => ActionUi::Compresser,
                "extraire" => ActionUi::ExtraireIci,
                "journaux" => ActionUi::Journaux,
                "demarrer" => ActionUi::Demarrer,
                "arreter" => ActionUi::Arreter,
                "redemarrer" => ActionUi::Redemarrer,
                _ => return Err(format!("action : « {nom} » inconnue")),
            }));
        }
        if let Some(quoi) = lu.archive {
            gestes.push(Geste::Archive(archive(&quoi)?));
        }
        if let Some(part) = lu.comparaison_en_cours {
            if !(0.0..=1.0).contains(&part) {
                return Err(format!("comparaison_en_cours = {part}, de 0 à 1 attendue"));
            }
            gestes.push(Geste::ComparaisonEnCours(part));
        }
        if let Some(texte) = lu.avis {
            if texte.is_empty() {
                return Err("avis : texte vide".into());
            }
            gestes.push(Geste::Avis(texte));
        }
        if let Some(texte) = lu.manque {
            let manquants = lu.manquants.unwrap_or_default().into_iter();
            // « cartes/ » : tout un dossier.
            let manquants = manquants.map(|[chemin, raison]| {
                let (chemin, defaut) = match chemin.strip_suffix('/') {
                    Some(dossier) => (dossier.to_owned(), Defaut::DossierRate),
                    None => (chemin, Defaut::Rate),
                };
                Manquant {
                    chemin,
                    defaut,
                    raison: raison.into(),
                }
            });
            let manquants: Vec<_> = manquants.collect();
            // Ce qui manque, au premier niveau, est encore là-bas aussi.
            let autres = manquants.iter().filter_map(|m| NomDistant::new(&*m.chemin));
            let originaux = lu.originaux.as_deref().map(originaux).transpose()?;
            gestes.push(Geste::Manque(AvisDeManque {
                laisses: originaux.map(|originaux| Laisses::avec(originaux, autres)),
                texte,
                manquants: manquants.into(),
                tus: 0,
                copie: lu.renvoi.then_some(0),
                dossier: None,
            }));
        }
        if let Some(en_panne) = lu.lancements_en_panne {
            gestes.push(Geste::LancementsEnPanne(en_panne));
        }
        if let Some(oui) = lu.repond {
            if !oui {
                return Err("repond : seul « true » a un sens".into());
            }
            gestes.push(Geste::Repond);
        }
        if let Some(dossier) = lu.ne_repond_plus {
            gestes.push(Geste::NeRepondPlus(dossier));
        }
        if let Some(theme) = lu.theme {
            gestes.push(Geste::Theme(theme));
        }
        if let Some(faites) = lu.relus {
            gestes.push(Geste::Relus(faites));
        }
        if let Some(alias) = lu.se_tait {
            gestes.push(Geste::SeTait(alias));
        }
        if let Some(alias) = lu.docker {
            gestes.push(Geste::Docker(alias));
        }
        if let Some(repond) = lu.everything_lance {
            gestes.push(Geste::EverythingLance(repond));
        }
        if let Some(choix) = lu.menu_de_windows {
            gestes.push(Geste::MenuDeWindows(choix_du_menu(&choix, lu.maj)?));
        }
        match gestes.len() {
            1 => Ok(gestes.remove(0)),
            0 => Err(
                "geste vide : choisir, ajouter, touche, saisie, clic, survol, appui, relache, \
                      molette, taille, photo, attendre, presse_papiers, operation, apparait, \
                      disparait, renomme, remplace, jonction, montre, range, active, souris, suspendre, \
                      fenetre, action, archive, avis, manque, doublons_en_cours, comparaison_en_cours, lancements_en_panne, repond, ne_repond_plus, se_tait, docker, theme, relus, \
                      everything_lance, menu_de_windows, \
                      cible_depot, depot, depot_droit ou lache"
                    .into(),
            ),
            _ => Err("un seul geste par table".into()),
        }
    }
}

/// `nom`, s'il est le nom seul d'un élément (sans dossier, ni `.` ou `..`) ; sinon l'erreur du
/// geste `geste`.
fn nom_seul(geste: &str, nom: String) -> Result<String, String> {
    if nom.is_empty() || nom == "." || nom == ".." || nom.contains(['/', '\\', ':']) {
        return Err(format!(
            "{geste} : « {nom} » n'est pas le nom d'un élément du dossier d'essai"
        ));
    }
    Ok(nom)
}

/// Le bouton d'un `clic`, d'un `appui` ou d'un `relache` : le gauche sans rien de dit.
fn bouton(nom: Option<&str>) -> Result<PointerEventButton, String> {
    match nom {
        None | Some("gauche") => Ok(PointerEventButton::Left),
        Some("droit") => Ok(PointerEventButton::Right),
        Some("milieu") => Ok(PointerEventButton::Middle),
        Some(autre) => Err(format!(
            "bouton inconnu « {autre} » (gauche, droit ou milieu)"
        )),
    }
}

/// L'entrée en panne que le geste `menu_de_windows = "rate"` fait échouer.
const ENTREE_D_ESSAI: &str = "Entrée d'essai";

/// Le geste `menu_de_windows` : un verbe que Récif reprend, Maj tenue si `maj` ; « rien »,
/// « fait » ou « rate », sans Maj.
fn choix_du_menu(texte: &str, maj: Option<bool>) -> Result<Choix, String> {
    let sans_maj = |choix| match maj {
        Some(_) => Err(format!(
            "maj ne va qu'avec un verbe de « menu_de_windows », pas « {texte} »"
        )),
        None => Ok(choix),
    };
    match texte {
        "rename" | "delete" | "cut" | "copy" | "paste" => Ok(Choix::Verbe {
            verbe: texte.into(),
            maj: maj.unwrap_or(false),
        }),
        "rien" => sans_maj(Choix::Rien),
        "fait" => sans_maj(Choix::Fait),
        "rate" => sans_maj(Choix::Rate {
            entree: Some(ENTREE_D_ESSAI.into()),
            erreur: "panne simulée".into(),
        }),
        autre => Err(format!(
            "menu_de_windows : « {autre} » inconnu (rename, delete, cut, copy, paste, rien, fait \
             ou rate)"
        )),
    }
}

/// Les originaux d'un avis gardé, dont aucun n'est relu : `["alpha:/srv/jeux", "a.txt", "cartes/"]`.
fn originaux(dits: &[String]) -> Result<Originaux, String> {
    let faux = || format!("originaux : « {} » ne se lit pas", dits.join(" "));
    let (lieu, elements) = dits.split_first().ok_or_else(faux)?;
    let (alias, dossier) = lieu.split_once(':').ok_or_else(faux)?;
    let de = LieuDistant {
        hote: Hote::Serveur(Alias::new(alias).ok_or_else(faux)?),
        chemin: CheminDistant::new(dossier).ok_or_else(faux)?,
    };
    let (mut fichiers, mut dossiers) = (Vec::new(), Vec::new());
    for element in elements {
        let nom = element.strip_suffix('/').unwrap_or(element);
        let mut chemin = de.chemin.clone();
        for segment in nom.split('/') {
            chemin = chemin.joindre(&NomDistant::new(segment).ok_or_else(faux)?);
        }
        if nom.len() < element.len() {
            dossiers.push(chemin);
            continue;
        }
        fichiers.push(Rapporte {
            original: Original {
                chemin,
                taille: 0,
                modifie: None,
            },
            copie: nom.into(),
        });
    }
    Originaux::dans(de, fichiers, dossiers).ok_or_else(faux)
}

/// Le geste `archive` : ce qui lui manque, ou ce qui en est sorti.
fn archive(quoi: &str) -> Result<BilanDArchive, String> {
    let manque = match quoi {
        "mot_de_passe" => Manque::MotDePasse(Mot::Absent),
        "mot_de_passe_faux" => Manque::MotDePasse(Mot::Faux),
        "mot_de_passe_douteux" => Manque::MotDePasse(Mot::Douteux),
        "taux" => Manque::Taux,
        "nuage" => Manque::Nuage {
            fichiers: 3,
            octets: 48 << 20,
        },
        "liens" => {
            return Ok(BilanDArchive {
                fichiers: 214,
                liens_sautes: 3,
                ..BilanDArchive::default()
            });
        }
        "copies" => {
            return Ok(BilanDArchive {
                fichiers: 214,
                copies_manquantes: 3,
                ..BilanDArchive::default()
            });
        }
        "trop_grande" => {
            return Ok(BilanDArchive {
                fichiers: 214_000,
                trop_grande: true,
                ..BilanDArchive::default()
            });
        }
        _ => return Err(format!("archive : « {quoi} » inconnu")),
    };
    Ok(BilanDArchive {
        manque: Some(manque),
        ..BilanDArchive::default()
    })
}

/// Le geste `operation` : libellé non vide, genre connu, part de 0 à 1.
fn operation(
    libelle: String,
    genre: Option<String>,
    part: Option<f32>,
    autres: Option<usize>,
) -> Result<Geste, String> {
    if libelle.is_empty() {
        return Err("operation : libellé vide".into());
    }
    let genre = match genre.as_deref().ok_or("operation : genre manquant")? {
        "copie" => GenreOperation::Copie,
        "deplacement" => GenreOperation::Deplacement,
        "suppression" => GenreOperation::Suppression,
        autre => {
            return Err(format!(
                "operation : genre inconnu « {autre} » (copie, deplacement ou suppression)"
            ));
        }
    };
    let part = part.ok_or("operation : part manquante")?;
    if !(0.0..=1.0).contains(&part) {
        return Err(format!("operation : part = {part}, de 0 à 1 attendue"));
    }
    Ok(Geste::Operation {
        libelle,
        genre,
        part,
        autres: autres.unwrap_or(0),
    })
}
