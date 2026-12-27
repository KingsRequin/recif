//! Ce que la version neuve doit prouver (R3005, R3006), celles qu'on ne reprendra plus, et ce qu'on en dira à l'utilisateur.
//!
//! Dix secondes sous les yeux du veilleur, puis dix minutes sous les siens : tant qu'elle ne les a pas vécues d'un trait, chaque
//! départ inscrit son processus dans `epreuve.json` et chaque arrêt voulu l'en ôte. Un inscrit mort est une chute, sauf si sa
//! session de Windows est finie.
//!
//! Tout cela peut se passer en fond. La version d'avant se garde donc jusqu'à ce qu'une fenêtre se soit montrée et ait tenu :
//! une version qui tombe à sa première fenêtre rend la place aussitôt.

use std::io;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::disque;
use crate::lieux::Lieux;
use crate::manifeste::{EXE, LECTEUR, Version};
use crate::processus::Processus;
use crate::relecture::textes_du_lecteur;
use crate::veilleur::Empechement;
use crate::verrou::Verrou;

/// Une version qui tombe autant de fois avant [`VECU`] est refusée.
pub const CHUTES: u8 = 3;
/// Une version qui a vécu ce temps d'un trait est bonne.
pub const VECU: Duration = Duration::from_secs(10 * 60);
/// Ce que doit tenir sa première fenêtre.
pub const FENETRE: Duration = Duration::from_secs(10);
/// Entre deux essais d'une version qui n'a pas pu se poser ; après le dernier, seul un clic l'essaie encore.
const REESSAIS: [Duration; 2] = [
    Duration::from_secs(60 * 60),
    Duration::from_secs(24 * 60 * 60),
];

/// Où en est la première fenêtre de la version installée.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Fenetre {
    #[default]
    Jamais,
    SeMontre,
    Tenue,
}

/// L'épreuve de la version installée. Sans ce fichier, il n'y en a pas.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Epreuve {
    pub version: Version,
    /// Compilée sur ce PC : elle garde son numéro d'une fois à l'autre, le refuser n'aurait pas de sens.
    pub locale: bool,
    /// L'état d'avant l'échange est gardé.
    pub etat: bool,
    pub chutes: u8,
    /// Le Récif qui vit, ou qui est tombé.
    pub ouverte: Option<Processus>,
    /// Celle où revenir, si on la connaît : ses compagnons restent.
    pub avant: Option<Version>,
    /// Elle a vécu [`VECU`] : il ne lui manque qu'une fenêtre.
    pub vecue: bool,
    pub fenetre: Fenetre,
}

/// Les essais ratés d'une version, qui n'y est peut-être pour rien.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Essais {
    version: Version,
    rates: u8,
    /// Le dernier, en secondes Unix.
    dernier: u64,
}

/// Ce que le prochain Récif dira.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Avis {
    /// Cette version a pris la place.
    MisAJour(Version),
    /// Cette version est tombée : la précédente est là, et elle n'essaiera plus.
    Refusee(Version),
    /// Cette version n'a pas pu se poser. La phrase dit pourquoi, et ce qui va suivre.
    Empechee(Version, String),
}

pub(crate) fn lire(lieux: &Lieux) -> Option<Epreuve> {
    relire(lieux).ok().flatten()
}

/// En erreur, il y en a une, et elle ne se lit pas pour l'instant.
pub(crate) fn relire(lieux: &Lieux) -> io::Result<Option<Epreuve>> {
    disque::lire_json(&lieux.epreuve())
}

pub(crate) fn ecrire(lieux: &Lieux, epreuve: &Epreuve) -> io::Result<()> {
    disque::ecrire_json(&lieux.epreuve(), epreuve)
}

/// Vrai tant que la version installée n'a pas fait ses preuves, et dans le doute.
pub fn en_cours(lieux: &Lieux) -> bool {
    relire(lieux).map_or(true, |lue| lue.is_some_and(|epreuve| !epreuve.vecue))
}

/// Vrai si la version installée l'est pour de bon : ni épreuve, ni échange en cours, qui en commencerait une. Elle peut alors
/// renouveler ce qu'elle a posé dans Windows (R3010).
pub fn est_finie(lieux: &Lieux) -> bool {
    // Dans cet ordre : l'épreuve s'écrit avant que le journal de l'échange s'efface.
    !crate::veilleur::est_commence(lieux) && !en_cours(lieux)
}

/// Le Récif qui parle a pris la main, lu son état, et sa boucle tourne : son veilleur attend de le savoir. Sans veilleur, rien
/// ne s'écrit.
pub fn je_vis(lieux: &Lieux) -> io::Result<()> {
    if !Verrou::est_tenu(lieux) {
        return Ok(());
    }
    disque::ecrire_json(&lieux.vivante(), &Processus::courant())
}

pub(crate) fn vivante(lieux: &Lieux) -> Option<Processus> {
    disque::lire_json(&lieux.vivante()).ok().flatten()
}

/// Ce Récif a vécu [`VECU`] : l'échange est fini. Vrai s'il y avait une épreuve.
pub fn eprouvee(lieux: &Lieux) -> io::Result<bool> {
    changer_la_mienne(lieux, |epreuve| {
        let vecue = true;
        (!epreuve.vecue).then_some(Epreuve { vecue, ..epreuve })
    })
}

/// Vrai tant qu'aucune fenêtre de la version installée n'a tenu : la prochaine est à suivre.
pub fn attend_une_fenetre(lieux: &Lieux) -> bool {
    crate::veilleur::est_commence(lieux) || !est_sure(lieux)
}

/// Une fenêtre de ce Récif va se montrer, ou se montre : s'il tombe maintenant, la version est malade.
pub fn fenetre_montree(lieux: &Lieux) -> io::Result<()> {
    la_fenetre(lieux, Fenetre::SeMontre)
}

/// Elle s'est cachée avant [`FENETRE`] : la prochaine sera la première.
pub fn fenetre_cachee(lieux: &Lieux) -> io::Result<()> {
    la_fenetre(lieux, Fenetre::Jamais)
}

/// Elle a tenu [`FENETRE`]. Faux : l'échange n'est pas fini, à redire.
pub fn fenetre_tenue(lieux: &Lieux) -> io::Result<bool> {
    if crate::veilleur::est_commence(lieux) {
        return Ok(false);
    }
    la_fenetre(lieux, Fenetre::Tenue)?;
    Ok(true)
}

fn la_fenetre(lieux: &Lieux, fenetre: Fenetre) -> io::Result<()> {
    changer_la_mienne(lieux, |epreuve| {
        let change = epreuve.fenetre != Fenetre::Tenue && epreuve.fenetre != fenetre;
        change.then_some(Epreuve { fenetre, ..epreuve })
    })
    .map(|_| ())
}

/// Remplace l'épreuve où ce processus est inscrit par ce que rend `changer`. Faux si rien n'a changé. Un fil à la fois :
/// l'arrêt voulu, la fenêtre et les dix minutes ne s'écrivent pas du même. Vécue et vue, la version est là pour de bon : ce qui
/// ne servait qu'à revenir s'en va.
fn changer_la_mienne(
    lieux: &Lieux,
    changer: impl FnOnce(Epreuve) -> Option<Epreuve>,
) -> io::Result<bool> {
    static TOUR: Mutex<()> = Mutex::new(());
    let tour = TOUR.lock().unwrap_or_else(PoisonError::into_inner);
    let mienne = lire(lieux).filter(|epreuve| epreuve.ouverte == Some(Processus::courant()));
    let Some(epreuve) = mienne.and_then(changer) else {
        return Ok(false);
    };
    if !epreuve.vecue || epreuve.fenetre != Fenetre::Tenue {
        ecrire(lieux, &epreuve)?;
        return Ok(true);
    }
    disque::effacer(&lieux.epreuve())?;
    // Le fil de l'interface n'attend pas le ménage.
    drop(tour);
    menage(lieux, epreuve.avant);
    Ok(true)
}

/// Vrai si la version installée vaut celle gardée d'avant, qu'elle peut donc remplacer : une fenêtre y a tenu. Dans le doute,
/// faux : la seule bonne serait perdue.
pub(crate) fn est_sure(lieux: &Lieux) -> bool {
    relire(lieux).is_ok_and(|lue| lue.is_none_or(|epreuve| epreuve.fenetre == Fenetre::Tenue))
}

/// Ce Récif s'arrête parce qu'on le lui demande : ce n'est pas une chute.
pub fn finie_proprement(lieux: &Lieux) -> io::Result<()> {
    changer_la_mienne(lieux, |epreuve| {
        let fenetre = match epreuve.fenetre {
            Fenetre::SeMontre => Fenetre::Jamais,
            autre => autre,
        };
        let ouverte = None;
        Some(Epreuve {
            ouverte,
            fenetre,
            ..epreuve
        })
    })
    .map(|_| ())
}

fn les_essais(lieux: &Lieux, version: Version) -> Option<Essais> {
    let lus: Option<Essais> = disque::lire_json(&lieux.essais()).ok().flatten();
    lus.filter(|essais| essais.version == version)
}

/// Combien de fois cette version n'a pas pu se poser.
pub fn essais_rates(lieux: &Lieux, version: Version) -> u8 {
    les_essais(lieux, version).map_or(0, |essais| essais.rates)
}

/// Vrai si cette version peut s'essayer sans qu'on le demande : jamais encore, ou il y a assez longtemps.
pub fn peut_s_essayer(lieux: &Lieux, version: Version, maintenant: SystemTime) -> bool {
    let Some(essais) = les_essais(lieux, version) else {
        return true;
    };
    let rang = usize::from(essais.rates.saturating_sub(1));
    // Une horloge qui recule ne bloque rien.
    REESSAIS.get(rang).is_some_and(|attente| {
        en_secondes(maintenant).is_none_or(|la| la.abs_diff(essais.dernier) >= attente.as_secs())
    })
}

fn en_secondes(instant: SystemTime) -> Option<u64> {
    Some(instant.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

/// Elle n'a pas pu se poser, ou n'est pas arrivée à démarrer : rien ne dit qu'elle est malade. Le prochain Récif le dira.
pub(crate) fn noter_un_essai(
    lieux: &Lieux,
    version: Version,
    quoi: &Empechement,
) -> io::Result<()> {
    let rates = essais_rates(lieux, version).saturating_add(1);
    noter_les_essais(lieux, version, rates)?;
    let suite = match quoi {
        // Réessayer n'y changera rien : l'avis envoie déjà la télécharger.
        Empechement::SansEcriture => "",
        _ if usize::from(rates) > REESSAIS.len() => ". Récif ne l'essaiera plus de lui-même",
        _ => ". Récif réessaiera",
    };
    let dit = format!("{}{suite}", quoi.en_clair());
    donner_un_avis(lieux, &Avis::Empechee(version, dit))
}

/// L'utilisateur est revenu à celle d'avant : cette version ne se reposera que s'il le demande.
pub(crate) fn ecarter(lieux: &Lieux, version: Version) -> io::Result<()> {
    noter_les_essais(lieux, version, REESSAIS.len() as u8 + 1)
}

fn noter_les_essais(lieux: &Lieux, version: Version, rates: u8) -> io::Result<()> {
    let dernier = en_secondes(SystemTime::now()).unwrap_or_default();
    let essais = Essais {
        version,
        rates,
        dernier,
    };
    disque::ecrire_json(&lieux.essais(), &essais)
}

pub(crate) fn oublier_les_essais(lieux: &Lieux) -> io::Result<()> {
    disque::effacer(&lieux.essais())
}

pub fn est_refusee(lieux: &Lieux, version: Version) -> bool {
    refusees(lieux).contains(&version)
}

fn refusees(lieux: &Lieux) -> Vec<Version> {
    let lues = disque::lire_json(&lieux.refusees()).ok().flatten();
    lues.unwrap_or_default()
}

/// Cette version ne sera plus jamais reprise.
pub(crate) fn refuser(lieux: &Lieux, version: Version) -> io::Result<()> {
    let mut toutes = refusees(lieux);
    if toutes.contains(&version) {
        return Ok(());
    }
    toutes.push(version);
    disque::ecrire_json(&lieux.refusees(), &toutes)
}

pub(crate) fn donner_un_avis(lieux: &Lieux, avis: &Avis) -> io::Result<()> {
    disque::ecrire_json(&lieux.avis(), avis)
}

/// Ce qui reste à dire, tant que [`oublier_l_avis`] n'est pas passé.
pub fn avis(lieux: &Lieux) -> Option<Avis> {
    disque::lire_json(&lieux.avis()).ok().flatten()
}

pub fn oublier_l_avis(lieux: &Lieux) -> io::Result<()> {
    disque::effacer(&lieux.avis())
}

/// Enlève ce qui ne sert plus : l'état d'avant, les téléchargements posés, et ce dont ni la version installée ni celle
/// d'avant ne se servent. Ce qui est encore tenu part la fois suivante.
fn menage(lieux: &Lieux, avant: Option<Version>) {
    let _ = disque::effacer_dossier(&lieux.etat_garde());
    let _ = disque::effacer(&lieux.vivante());
    oublier_les_telechargements(lieux, |version| version > lieux.actuelle);
    let compagnons = lieux.tous_les_compagnons();
    let mut versions: Vec<Version> = (disque::noms(&compagnons).iter())
        .filter_map(|nom| nom.parse().ok())
        .filter(|version| *version != lieux.actuelle)
        .collect();
    versions.sort_unstable();
    // Inconnue, celle d'avant est sans doute la plus récente des autres.
    if let Some(avant) = avant.or(versions.last().copied()) {
        versions.retain(|version| *version != avant);
    }
    for version in versions {
        let _ = disque::effacer_dossier(&lieux.compagnons(version));
    }
    enlever_les_lecteurs(lieux);
    // Les anciens scripts d'installation renommaient ainsi le Récif qui tournait encore.
    for nom in disque::noms(&lieux.programme) {
        if nom.starts_with(EXE) && nom.ends_with(".old") {
            let _ = disque::effacer(&lieux.programme.join(nom));
        }
    }
}

pub(crate) fn oublier_les_telechargements(lieux: &Lieux, garder: impl Fn(Version) -> bool) {
    for nom in disque::noms(&lieux.maj) {
        if let Ok(version) = nom.parse()
            && !garder(version)
        {
            let _ = disque::effacer_dossier(&lieux.telechargee(version));
        }
    }
}

/// Les lecteurs vidéo que ni `recif.exe` ni la version d'avant ne nomment. Un programme illisible ou qui n'en nomme aucun les
/// fait tous rester.
fn enlever_les_lecteurs(lieux: &Lieux) {
    let mut servent = Vec::new();
    for exe in [lieux.exe(), lieux.precedent()] {
        if !disque::present(&exe) {
            continue;
        }
        let Some(nomme) = std::fs::read(&exe)
            .ok()
            .and_then(|octets| lecteur_de(&octets))
        else {
            return;
        };
        servent.push(nomme);
    }
    for nom in disque::noms(&lieux.programme) {
        // Aussi celui qu'une ancienne version gardait sous ce nom.
        let lecteur = nom.strip_suffix(".precedent").unwrap_or(&nom);
        let chemin = lieux.programme.join(&nom);
        if est_un_lecteur(lecteur)
            && !servent.contains(&nom)
            && !servent.is_empty()
            && est_a_nous(&chemin, lecteur)
        {
            let _ = disque::effacer(&chemin);
            // Ses licences, venues avec elle, si aucune version ne la garde.
            if !servent.iter().any(|servi| servi == lecteur) {
                let _ = disque::effacer(&lieux.programme.join(textes_du_lecteur(lecteur)));
            }
        }
    }
}

/// Une DLL que Récif a posée : son nom est le début de son empreinte, ou elle est celle d'avant ces noms. Une autre a été
/// choisie par l'utilisateur, sa licence le permet : elle reste.
fn est_a_nous(chemin: &std::path::Path, nom: &str) -> bool {
    const D_AVANT: &str = "0cdea144d824";
    let voulue = nom.trim_start_matches(LECTEUR).trim_end_matches(".dll");
    disque::empreinte(chemin).is_ok_and(|lue| lue.starts_with(voulue) || lue.starts_with(D_AVANT))
}

/// « libmpv-2.dll », ou les 12 premiers chiffres de l'empreinte (R3009).
fn est_un_lecteur(nom: &str) -> bool {
    let milieu = nom
        .strip_prefix(LECTEUR)
        .and_then(|nom| nom.strip_suffix(".dll"));
    milieu.is_some_and(|milieu| {
        milieu == "2"
            || milieu.len() == 12
                && milieu
                    .bytes()
                    .all(|o| matches!(o, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// Le lecteur que ce programme charge, lu dans ses octets.
pub(crate) fn lecteur_de(octets: &[u8]) -> Option<String> {
    let debut = LECTEUR.as_bytes();
    let places = octets.windows(debut.len()).enumerate();
    let mut noms = places
        .filter(|(_, mot)| *mot == debut)
        .filter_map(|(i, _)| {
            let suite = &octets[i..octets.len().min(i + LECTEUR.len() + 16)];
            let fin = suite.windows(4).position(|mot| mot == b".dll")? + 4;
            let nom = std::str::from_utf8(&suite[..fin]).ok()?;
            est_un_lecteur(nom).then(|| nom.to_owned())
        });
    noms.next()
}
