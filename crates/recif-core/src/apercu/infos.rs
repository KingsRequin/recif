//! Les infos de l'aperçu mises en mots : ce que la liste sait déjà d'un élément, puis les durées,
//! dimensions, réglages de photo et totaux que les lecteurs y ajoutent.

use std::cmp::Reverse;

use super::genre::Genre;
use super::sujet::{Element, Plusieurs};
use crate::distant::apercu::droits_lisibles;
use crate::distant::{Etat, Genre as GenreDistant};
use crate::entree::DateLocale;
use crate::famille::Famille;
use crate::format::{accorder, date_courte, nombre, taille_lisible};

/// Une ligne de la fiche : un libellé et sa valeur, sur une seule ligne (R328). Une valeur
/// `chemin` s'abrège au milieu faute de place (« E:\…\Vacances »,
/// [`crate::citation::abreges_d_un_chemin`]) ; les autres (une date, une taille) tiennent
/// entières.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub libelle: &'static str,
    pub valeur: String,
    pub chemin: bool,
}

impl Info {
    pub fn new(libelle: &'static str, valeur: String) -> Self {
        Self {
            libelle,
            valeur,
            chemin: false,
        }
    }

    /// Une ligne dont la valeur est un chemin.
    pub fn chemin(libelle: &'static str, valeur: String) -> Self {
        Self {
            chemin: true,
            ..Self::new(libelle, valeur)
        }
    }
}

/// Les infos immédiates d'un fichier : Type, Taille, Modifié, Emplacement.
pub(super) const IMMEDIATES_D_UN_FICHIER: usize = 4;
/// Celles d'un fichier distant : Type, Taille, Modifié, Droits, Propriétaire, Cible.
const IMMEDIATES_D_AILLEURS: usize = 6;

/// Celles d'un dossier, une fois lu : Contenu, Taille, Type, Modifié, Emplacement.
pub const LIGNES_D_UN_DOSSIER: usize = 5;

/// Les lignes d'infos qu'un fichier de genre `genre` montre au plus, connues avant sa lecture
/// (R332) : ses immédiates, `ailleurs` s'il est distant, puis celles que son lecteur ajoute. Une image se décode pour
/// le média qu'elles laissent : il ne rapetisse pas quand la lecture arrive, l'image n'est pas
/// relue.
pub fn lignes_au_plus(genre: Genre, ailleurs: bool) -> usize {
    let lues = match genre {
        // Dimensions, Prise le, Appareil, Objectif, Prise de vue.
        Genre::Image => 5,
        // Dimensions (R350).
        Genre::Animation | Genre::Vectoriel => 1,
        // Lignes, Encodage, Langage.
        Genre::Code | Genre::Autre => 3,
        // Lignes, Encodage.
        Genre::Texte | Genre::Markdown => 2,
        // Produit, Éditeur, Version, Description, Copyright.
        Genre::Programme => 5,
        // Cible, Arguments, Démarrer dans.
        Genre::Raccourci => 3,
        // Famille, Style, Version, Glyphes.
        Genre::Police => 4,
        // Son résumé est au-dessus de sa liste.
        Genre::Archive => 0,
        // Pages, Titre, Auteur.
        Genre::Pdf => 3,
        // Durée, Dimensions, Format, Images par seconde.
        Genre::Video => 4,
        // Durée, Débit.
        Genre::Son => 2,
        // Triangles, Dimensions, Format.
        Genre::Modele3d => 3,
        Genre::Office => 0,
    };
    let immediates = match ailleurs {
        true => IMMEDIATES_D_AILLEURS,
        false => IMMEDIATES_D_UN_FICHIER,
    };
    immediates + lues
}

/// Ce que l'aperçu montre tout de suite, sans rien lire : Type (celui de la colonne de la liste,
/// que l'exe passe), Taille (un fichier seulement), Modifié, Emplacement ; d'un élément de la corbeille,
/// Supprimé et Origine à la place des deux derniers. D'un élément absent, dont le disque n'a jamais rien
/// dit, ni taille ni date.
pub fn infos_immediates(element: &Element, type_lisible: &str) -> Vec<Info> {
    if let Some(ailleurs) = &element.ailleurs {
        return infos_d_ailleurs(element, &ailleurs.etat, type_lisible);
    }
    let mut infos = vec![Info::new("Type", type_lisible.to_string())];
    let connu = element.present || element.modifie_ms != 0;
    if connu && !element.est_dossier {
        infos.push(Info::new("Taille", taille_lisible(element.taille)));
    }
    let (libelle, chemin) = match &element.jete {
        Some(jete) => {
            infos.push(Info::new("Supprimé", date_et_heure(&jete.supprime)));
            ("Origine", &jete.origine)
        }
        None => {
            if connu {
                infos.push(Info::new("Modifié", date_et_heure(&element.modifie)));
            }
            ("Emplacement", &element.chemin)
        }
    };
    // La racine d'un lecteur (`C:\`) n'a pas de dossier parent : pas de ligne vide.
    if let Some(parent) = chemin.parent().filter(|p| !p.as_os_str().is_empty()) {
        infos.push(Info::chemin(libelle, parent.to_string_lossy().into_owned()));
    }
    infos
}

/// Celles d'un élément distant, telles que son hôte les a dites en listant son dossier. Un lien n'a pas de taille tant qu'on ne sait
/// pas où il mène. Le propriétaire et le groupe sont des numéros : leurs noms ne se demandent pas.
fn infos_d_ailleurs(element: &Element, etat: &Etat, type_lisible: &str) -> Vec<Info> {
    let mut infos = vec![Info::new("Type", type_lisible.to_owned())];
    if etat.genre == GenreDistant::Fichier || element.present {
        infos.push(Info::new("Taille", taille_lisible(element.taille)));
    }
    if etat.modifie.is_some() {
        infos.push(Info::new("Modifié", date_et_heure(&element.modifie)));
    }
    if let Some(droits) = etat.droits {
        infos.push(Info::new("Droits", droits_lisibles(droits)));
    }
    if let Some(proprietaire) = etat.proprietaire {
        let groupe = etat.groupe.map(|groupe| format!(" (groupe {groupe})"));
        let groupe = groupe.unwrap_or_default();
        infos.push(Info::new("Propriétaire", format!("{proprietaire}{groupe}")));
    }
    infos
}

/// Un nombre à la française (virgule), avec au plus `decimales` chiffres après elle et sans
/// zéro inutile : 25,0 → « 25 », 29,97 → « 29,97 ».
fn decimal(valeur: f64, decimales: usize) -> String {
    let texte = format!("{valeur:.decimales$}");
    let texte = if texte.contains('.') {
        texte.trim_end_matches('0').trim_end_matches('.')
    } else {
        texte.as_str()
    };
    texte.replace('.', ",")
}

/// « 0 s », « 12 s », « 3 min 12 s », « 1 h 02 min » (les secondes sont tronquées ; sous une
/// heure les secondes restent, au-delà elles disparaissent).
pub fn duree_lisible(ms: u64) -> String {
    let secondes = ms / 1000;
    let (heures, minutes, reste) = (secondes / 3600, secondes / 60 % 60, secondes % 60);
    if heures > 0 {
        format!("{heures} h {minutes:02} min")
    } else if minutes > 0 {
        format!("{minutes} min {reste:02} s")
    } else {
        format!("{reste} s")
    }
}

/// « 1200 × 800 ».
pub fn dimensions(largeur: u32, hauteur: u32) -> String {
    format!("{largeur} × {hauteur}")
}

/// Les côtés d'un modèle 3D, dans son unité s'il la dit : « 120 × 80,5 × 45 mm ».
pub fn cotes_d_un_modele(cotes: [f32; 3], unite: Option<&str>) -> String {
    let mut texte = cotes.map(cote).join(" × ");
    if let Some(unite) = unite {
        texte.push(' ');
        texte.push_str(unite);
    }
    texte
}

/// Un côté : deux chiffres après la virgule, ou, sous 1, trois chiffres utiles ; très petit ou très
/// grand, avec son exposant.
fn cote(cote: f32) -> String {
    let cote = f64::from(cote);
    if cote != 0.0 && !(1e-6..1e9).contains(&cote) {
        return format!("{:e}", format!("{cote:.1e}").parse::<f64>().unwrap_or(cote))
            .replace('.', ",");
    }
    if cote < 1.0 {
        let zeros = if cote > 0.0 {
            -cote.log10().ceil()
        } else {
            0.0
        };
        return decimal(cote, zeros as usize + 3);
    }
    let arrondi = decimal(cote, 2);
    let (entier, reste) = arrondi.split_once(',').unwrap_or((&arrondi, ""));
    let entier = entier.parse().map_or_else(|_| entier.to_owned(), nombre);
    if reste.is_empty() {
        entier
    } else {
        format!("{entier},{reste}")
    }
}

/// « 29,97 images/s », « 25 images/s ».
pub fn images_par_seconde(ips: f64) -> String {
    format!("{} images/s", decimal(ips, 2))
}

/// « 320 kbit/s », « 2,5 Mbit/s ».
pub fn debit(bits_par_s: u64) -> String {
    // Le seuil se prend sur la valeur arrondie : 999 600 bit/s font « 1 Mbit/s », non
    // « 1000 kbit/s ».
    let kilobits = (bits_par_s + 500) / 1000;
    if kilobits >= 1000 {
        format!("{} Mbit/s", decimal(bits_par_s as f64 / 1e6, 1))
    } else {
        format!("{kilobits} kbit/s")
    }
}

/// « 1/250 s » sous la seconde, « 2,5 s » au-delà.
pub fn exposition(secondes: f64) -> String {
    if secondes.is_nan() || secondes <= 0.0 {
        return "0 s".to_string();
    }
    // Le dénominateur arrondi décide : 0,9999 s s'écrit « 1 s », non « 1/1 s ».
    let denominateur = (1.0 / secondes).round();
    if denominateur >= 2.0 && denominateur.is_finite() {
        format!("1/{denominateur} s")
    } else {
        format!("{} s", decimal(secondes, 1))
    }
}

/// « f/2,8 ».
pub fn ouverture(f: f64) -> String {
    format!("f/{}", decimal(f, 1))
}

/// « 35 mm ».
pub fn focale(mm: f64) -> String {
    format!("{} mm", decimal(mm, 1))
}

/// La date d'une donnée EXIF (« 2026:07:14 18:32:05 », l'heure de l'appareil, sans fuseau) ;
/// `None` pour une date vide (« 0000:00:00 00:00:00 », des espaces) ou impossible.
pub fn date_exif(texte: &str) -> Option<DateLocale> {
    let texte = texte.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    let (date, heure) = texte.split_once(' ')?;
    let mut date = date.split([':', '-']).map(str::parse::<u16>);
    let mut heure = heure.trim().split(':').map(str::parse::<u8>);
    let (annee, mois, jour) = (date.next()?.ok()?, date.next()?.ok()?, date.next()?.ok()?);
    let (h, minute) = (heure.next()?.ok()?, heure.next()?.ok()?);
    let valide = annee > 0 && (1..=jours_du_mois(annee, mois)).contains(&jour);
    (valide && h < 24 && minute < 60).then_some(DateLocale {
        annee,
        mois: mois as u8,
        jour: jour as u8,
        heure: h,
        minute,
    })
}

/// Le nombre de jours du mois `mois` (1 à 12) de l'année `annee`, au calendrier grégorien ; 0
/// pour un mois qui n'existe pas.
fn jours_du_mois(annee: u16, mois: u16) -> u16 {
    let bissextile =
        annee.is_multiple_of(4) && (!annee.is_multiple_of(100) || annee.is_multiple_of(400));
    match mois {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if bissextile => 29,
        2 => 28,
        _ => 0,
    }
}

/// « 14/07/2026 à 18:32 ».
pub fn date_et_heure(d: &DateLocale) -> String {
    format!("{} à {:02}:{:02}", date_courte(d), d.heure, d.minute)
}

/// « 0:12 / 3:45 » ; dès que la durée passe une heure, les deux temps ont les heures :
/// « 0:00:12 / 1:02:03 ». Une durée inconnue (0) ne s'écrit pas : « 0:12 ». Les fractions de seconde
/// sont tronquées.
pub fn temps_de_lecture(position_s: f64, duree_s: f64) -> String {
    let secondes = |s: f64| {
        if s.is_finite() && s > 0.0 {
            s as u64
        } else {
            0
        }
    };
    let (position, duree) = (secondes(position_s), secondes(duree_s));
    let temps = |s: u64| {
        if duree.max(position) >= 3600 {
            format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
        } else {
            format!("{}:{:02}", s / 60, s % 60)
        }
    };
    if duree_s > 0.0 {
        format!("{} / {}", temps(position), temps(duree))
    } else {
        temps(position)
    }
}

/// « 2 dossiers, 3 fichiers ».
pub fn dossiers_et_fichiers(dossiers: u64, fichiers: u64) -> String {
    format!(
        "{} {}, {} {}",
        nombre(dossiers),
        accorder(dossiers, "dossier", "dossiers"),
        nombre(fichiers),
        accorder(fichiers, "fichier", "fichiers")
    )
}

/// « 12,4 Mo, dont 2 dossiers » (ceux que cette taille compte) ; `None` quand elle n'est pas connue.
pub fn taille_totale(octets: Option<u64>, dossiers: usize) -> Option<String> {
    let taille = taille_lisible(octets?);
    Some(if dossiers == 0 {
        taille
    } else {
        let n = dossiers as u64;
        let mot = accorder(n, "dossier", "dossiers");
        format!("{taille}, dont {} {mot}", nombre(n))
    })
}

/// La taille d'un dossier : « 1,2 Go », « au moins 1,2 Go » si une partie n'a pas pu se lire,
/// « plus de 20 000 éléments » (`borne`) sans taille.
pub fn taille_d_un_dossier(octets: Option<u64>, partielle: bool, borne: usize) -> String {
    match octets {
        None => format!("plus de {} éléments", nombre(borne as u64)),
        Some(octets) if partielle => format!("au moins {}", taille_lisible(octets)),
        Some(octets) => taille_lisible(octets),
    }
}

/// Le résumé de plusieurs éléments (R284) : leur taille totale, si l'un d'eux en a une, et leurs
/// familles. Les dossiers que la taille compte n'y sont pas redits ; ceux qui y restent, elle les ignore.
pub fn infos_de_plusieurs(plusieurs: &Plusieurs) -> Vec<Info> {
    let taille = taille_totale(plusieurs.taille, plusieurs.dossiers_mesures);
    let mut familles = plusieurs.familles.clone();
    for (famille, n) in &mut familles {
        if *famille == Famille::Dossier {
            *n = n.saturating_sub(plusieurs.dossiers_mesures);
        }
    }
    familles.retain(|&(_, n)| n > 0);
    familles.sort_by_key(|&(famille, n)| (Reverse(n), famille));
    let types = (!familles.is_empty()).then(|| Info::new("Types", familles_lisibles(&familles)));
    let taille = taille.map(|t| Info::new("Taille totale", t));
    taille.into_iter().chain(types).collect()
}

/// Le nom d'une famille accordé au nombre : « image », « vidéos »…
fn nom_de_famille(famille: Famille, n: usize) -> &'static str {
    let (singulier, pluriel) = match famille {
        Famille::Dossier => ("dossier", "dossiers"),
        Famille::Image => ("image", "images"),
        Famille::Video => ("vidéo", "vidéos"),
        Famille::Son => ("son", "sons"),
        Famille::Document => ("document", "documents"),
        Famille::Code => ("fichier de code", "fichiers de code"),
        Famille::Archive => ("archive", "archives"),
        Famille::Executable => ("programme", "programmes"),
        Famille::Jeu => ("jeu", "jeux"),
        Famille::Modele3d => ("modèle 3D", "modèles 3D"),
        Famille::Autre => ("autre fichier", "autres fichiers"),
    };
    accorder(n as u64, singulier, pluriel)
}

/// « 3 images, 2 documents ».
pub fn familles_lisibles(familles: &[(Famille, usize)]) -> String {
    familles
        .iter()
        .map(|&(famille, n)| format!("{} {}", nombre(n as u64), nom_de_famille(famille, n)))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests;
