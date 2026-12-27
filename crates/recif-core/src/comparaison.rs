//! La comparaison de deux dossiers montrés face à face (R619) : ce qui n'est que d'un côté, et ce
//! dont la date ou la taille diffère. Elle ne regarde que les entrées déjà lues, jamais le disque.

mod caches;
pub mod profonde;
mod rapprochement;
mod textes;

use std::collections::HashMap;
use std::ffi::OsStr;
use std::hash::Hash;
use std::path::Path;

use crate::chemin::CleDeChemin;
use crate::distant::Genre;
use crate::entree::{DateLocale, Entree};
use crate::noms::nom_que_windows_change;
pub use caches::Caches;
use profonde::{Bilan, Raison, Source};

/// L'écart que deux dates de modification peuvent avoir sans compter : FAT et exFAT ne gardent la
/// leur qu'à deux secondes près.
const TOLERANCE_MS: u64 = 2_000;

/// Ce qu'il faut montrer de deux dates pour qu'elles se lisent différentes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Precision {
    Jour,
    /// Le même jour : l'heure et la minute.
    Minute,
    /// La même minute : les secondes.
    Seconde,
}

impl Precision {
    fn entre(a: &DateLocale, b: &DateLocale) -> Self {
        if (a.annee, a.mois, a.jour) != (b.annee, b.mois, b.jour) {
            Self::Jour
        } else if (a.heure, a.minute) != (b.heure, b.minute) {
            Self::Minute
        } else {
            Self::Seconde
        }
    }
}

/// En quoi une entrée diffère de celle du même nom en face.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Difference {
    #[default]
    Aucune,
    /// Rien de ce nom en face.
    Seul,
    Taille,
    Date(Precision),
    TailleEtDate(Precision),
    /// Pas vu, ou rien ne dit lequel est en face : ni pareil, ni différent.
    PasCompare(Raison),
    // Ce qui suit ne vient que de la comparaison en profondeur.
    /// La même taille, mais un autre contenu.
    Contenu,
    /// Un dossier des deux côtés, et ce qu'il contient.
    Dedans(Bilan),
    /// Pas encore su.
    EnCours,
    /// Même taille et même date : pareil, sans que le contenu ait été lu.
    Suppose,
    /// Le contenu a été lu en entier : pareil.
    Lu(Source),
    /// Un seul fichier, sous deux noms.
    Meme,
}

impl Difference {
    /// Son numéro pour l'interface (`LigneUi.difference`).
    pub fn numero(self) -> i32 {
        match self {
            Self::Aucune | Self::Suppose | Self::Lu(_) => 0,
            Self::Seul => 1,
            Self::Taille => 2,
            Self::Date(_) => 3,
            Self::TailleEtDate(_) => 4,
            Self::Contenu => 5,
            Self::Dedans(bilan) if bilan.ecarts > 0 => 6,
            Self::Dedans(bilan) if bilan.pas_compares + bilan.memes > 0 => 7,
            Self::Dedans(bilan) if bilan.en_cours > 0 => 8,
            Self::Dedans(_) => 0,
            Self::PasCompare(_) | Self::Meme => 7,
            Self::EnCours => 8,
        }
    }

    /// La précision qu'il faut à sa date.
    pub fn precision(self) -> Precision {
        match self {
            Self::Date(precision) | Self::TailleEtDate(precision) => precision,
            _ => Precision::Jour,
        }
    }
}

/// Compare `a` et `b` : une valeur par entrée de chacun, dans l'ordre reçu. Les noms se comparent
/// sans casse, comme Windows ; un dossier ne compte que par sa présence (sa date change à chaque
/// fichier qu'il reçoit) ; un dossier et un fichier du même nom sont chacun seuls (R667). Un nom
/// que Windows change n'est pas comparé.
pub fn comparer(a: &[Entree], b: &[Entree]) -> (Vec<Difference>, Vec<Difference>) {
    let cles = |entrees: &[Entree]| -> Vec<(CleDeChemin, bool)> {
        let cle = |e: &Entree| (CleDeChemin::de(&e.nom), e.est_dossier);
        entrees.iter().map(cle).collect()
    };
    let (cles_de_a, cles_de_b) = (cles(a), cles(b));
    let mut de_a = differences(a, &cles_de_a, b, &cles_de_b);
    let mut de_b = differences(b, &cles_de_b, a, &cles_de_a);
    rapprochement::rapprocher((a, &mut de_a), (b, &mut de_b));
    (de_a, de_b)
}

/// La différence de chaque entrée d'`ici` avec celle d'`en_face`, retrouvée par sa clé.
fn differences<C: Eq + Hash>(
    ici: &[Entree],
    cles_ici: &[C],
    en_face: &[Entree],
    cles_en_face: &[C],
) -> Vec<Difference> {
    let (rangs_ici, rangs_en_face) = (par_cle(cles_ici), par_cle(cles_en_face));
    let difference = |(entree, cle): (&Entree, &C)| match rangs_en_face.get(cle) {
        None => Difference::Seul,
        Some(&(rang, 1)) if rangs_ici.get(cle).is_some_and(|&(_, noms)| noms == 1) => {
            entre(entree, &en_face[rang])
        }
        Some(_) => entre_homonymes(
            entree,
            &du_nom(ici, cles_ici, cle),
            &du_nom(en_face, cles_en_face, cle),
        ),
    };
    ici.iter().zip(cles_ici).map(difference).collect()
}

/// Le rang d'une entrée de chaque clé, et combien l'ont : un dossier peut distinguer la casse.
fn par_cle<C: Eq + Hash>(cles: &[C]) -> HashMap<&C, (usize, usize)> {
    let mut rangs = HashMap::with_capacity(cles.len());
    for (rang, cle) in cles.iter().enumerate() {
        rangs.entry(cle).or_insert((rang, 0)).1 += 1;
    }
    rangs
}

fn du_nom<'a, C: Eq>(entrees: &'a [Entree], cles: &[C], cle: &C) -> Vec<&'a Entree> {
    let paires = entrees.iter().zip(cles);
    (paires
        .filter(|(_, autre)| *autre == cle)
        .map(|(entree, _)| entree))
    .collect()
}

/// `entree` contre plusieurs que seule la casse distingue : la sienne est celle qui s'écrit pareil. Sinon, elle est
/// seule si chacune de celles d'en face a la sienne, et rien ne dit laquelle prendre dans les autres cas.
fn entre_homonymes(entree: &Entree, ici: &[&Entree], en_face: &[&Entree]) -> Difference {
    let ecrite = |parmi: &[&Entree], nom: &OsStr| parmi.iter().position(|e| e.nom == nom);
    if let Some(rang) = ecrite(en_face, &entree.nom) {
        return entre(entree, en_face[rang]);
    }
    match (en_face.iter()).all(|autre| ecrite(ici, &autre.nom).is_some()) {
        true => Difference::Seul,
        false => Difference::PasCompare(Raison::Homonyme),
    }
}

/// Windows change le nom de l'une des deux : « a. », pour les autres programmes, est « a ».
fn windows_change_un_nom(a: &Entree, b: &Entree) -> bool {
    [a, b]
        .iter()
        .any(|e| nom_que_windows_change(Path::new(&e.nom)).is_some())
}

/// D'un lieu distant, ce qui ne se compare pas : la date et la taille d'un lien ne sont pas celles de sa cible.
fn pas_comparable(entree: &Entree) -> Option<Raison> {
    match entree.ailleurs.as_ref()?.etat.genre {
        Genre::Fichier | Genre::Dossier => None,
        Genre::Lien => Some(Raison::Lien),
        Genre::Special | Genre::Illisible => Some(Raison::PasUnFichier),
    }
}

/// Vrai si son hôte n'en dit pas la date.
fn sans_date(entree: &Entree) -> bool {
    (entree.ailleurs.as_ref()).is_some_and(|la| la.etat.modifie.is_none())
}

/// La différence de deux entrées du même nom et du même genre.
fn entre(entree: &Entree, autre: &Entree) -> Difference {
    if windows_change_un_nom(entree, autre) {
        return Difference::PasCompare(Raison::NomChange);
    }
    if let Some(raison) = pas_comparable(entree).or_else(|| pas_comparable(autre)) {
        return Difference::PasCompare(raison);
    }
    if entree.est_dossier {
        return Difference::Aucune;
    }
    let taille = entree.taille != autre.taille;
    if sans_date(entree) || sans_date(autre) {
        return match taille {
            true => Difference::Taille,
            false => Difference::PasCompare(Raison::SansDate),
        };
    }
    let date = entree.modifie_ms.abs_diff(autre.modifie_ms) > TOLERANCE_MS;
    let precision = Precision::entre(&entree.modifie, &autre.modifie);
    match (taille, date) {
        (false, false) => Difference::Aucune,
        (true, false) => Difference::Taille,
        (false, true) => Difference::Date(precision),
        (true, true) => Difference::TailleEtDate(precision),
    }
}

#[cfg(test)]
mod tests {
    use super::Difference::{Aucune, PasCompare, Seul, Taille};
    use super::*;
    use crate::distant::{EntreeDistante, Etat, NomDistant};
    use crate::entree::attr;

    #[test]
    fn un_nom_que_windows_change_n_est_pas_compare() {
        let nom_change = PasCompare(Raison::NomChange);
        for nom in ["a.", "a "] {
            // Pareils ou non : Windows prendrait l'un ou l'autre pour « a ».
            let ici = [fichier(nom, 5, 0), fichier("a", 5, 0)];
            let en_face = [fichier(nom, 9, 0), fichier("a", 5, 0)];
            let (gauche, droite) = comparer(&ici, &en_face);
            assert_eq!(gauche, [nom_change, Aucune]);
            assert_eq!(droite, [nom_change, Aucune]);
            let (dossiers, _) = comparer(&[dossier(nom, 0)], &[dossier(nom, 0)]);
            assert_eq!(dossiers, [nom_change]);
            // Sans pareil en face, il est seul : « a » n'est pas lui.
            let (seuls, _) = comparer(&[fichier(nom, 5, 0)], &[fichier("a", 5, 0)]);
            assert_eq!(seuls, [Seul]);
        }
    }

    /// Les dates locales des essais sont toutes les mêmes.
    const DATE: Difference = Difference::Date(Precision::Seconde);
    const DEUX: Difference = Difference::TailleEtDate(Precision::Seconde);

    fn fichier(nom: &str, taille: u64, modifie_ms: i64) -> Entree {
        Entree {
            nom: nom.into(),
            taille,
            modifie_ms,
            ..Entree::default()
        }
    }

    fn dossier(nom: &str, modifie_ms: i64) -> Entree {
        Entree {
            est_dossier: true,
            ..fichier(nom, 0, modifie_ms)
        }
    }

    #[test]
    fn chaque_difference_se_dit_des_deux_cotes_dans_l_ordre_recu() {
        let a = [
            fichier("seul.txt", 1, 0),
            fichier("pareil.txt", 5, 0),
            fichier("taille.txt", 5, 0),
            fichier("date.txt", 5, 0),
            fichier("deux.txt", 5, 0),
        ];
        let b = [
            fichier("deux.txt", 6, 60_000),
            fichier("date.txt", 5, 60_000),
            fichier("taille.txt", 6, 0),
            fichier("pareil.txt", 5, 0),
        ];
        let (de_a, de_b) = comparer(&a, &b);
        assert_eq!(de_a, [Seul, Aucune, Taille, DATE, DEUX]);
        assert_eq!(de_b, [DEUX, DATE, Taille, Aucune]);
    }

    /// Un panneau connaît la taille du dossier, pas l'autre : ce n'est pas une différence.
    #[test]
    fn la_taille_d_un_dossier_ne_se_compare_pas() {
        let connue = Entree {
            taille: 1000,
            ..dossier("a", 0)
        };
        assert_eq!(
            comparer(&[connue], &[dossier("a", 0)]),
            (vec![Aucune], vec![Aucune])
        );
    }

    #[test]
    fn noms_sans_casse() {
        let a = [fichier("ÉTÉ.TXT", 1, 0), fichier("Ete.txt", 1, 0)];
        let b = [fichier("été.txt", 1, 0)];
        // La casse ne compte pas, les accents si.
        assert_eq!(comparer(&a, &b), (vec![Aucune, Seul], vec![Aucune]));
    }

    /// Dans un dossier qui distingue la casse, deux noms peuvent n'en faire qu'un pour Windows.
    #[test]
    fn deux_noms_que_la_casse_distingue_ne_taisent_aucune_difference() {
        let homonyme = PasCompare(Raison::Homonyme);
        let a = [fichier("lu.txt", 1, 0), fichier("LU.TXT", 9, 0)];
        // Le même nom, à la lettre près : c'est lui. L'autre n'est pas en face.
        let b = [fichier("lu.txt", 2, 0)];
        assert_eq!(comparer(&a, &b), (vec![Taille, Seul], vec![Taille]));
        let b = [fichier("LU.TXT", 9, 0), fichier("lu.txt", 2, 0)];
        assert_eq!(
            comparer(&a, &b),
            (vec![Taille, Aucune], vec![Aucune, Taille])
        );
        // Lequel des deux est celui d'en face ? Rien ne le dit.
        let b = [fichier("Lu.txt", 9, 0)];
        let (de_a, de_b) = comparer(&a, &b);
        assert_eq!(de_a, [homonyme, homonyme]);
        assert_eq!(de_b, [homonyme]);
        // Deux dossiers ne se confondent pas davantage.
        let (de_a, _) = comparer(&[dossier("d", 0), dossier("D", 0)], &[dossier("d", 0)]);
        assert_eq!(de_a, [Aucune, Seul]);
    }

    fn la_bas(nom: &str, genre: Genre) -> Entree {
        let nom = NomDistant::new(nom).unwrap();
        let etat = Etat {
            genre,
            taille: 5,
            modifie: Some(0),
            ..Etat::default()
        };
        let element = EntreeDistante {
            nom,
            etat,
            cible: None,
        };
        element.en_liste(|_| DateLocale::default())
    }

    /// Un lien a pu mener à un dossier : face à un dossier du même nom, aucun des deux n'est seul.
    #[test]
    fn un_lien_face_a_un_dossier_n_est_pas_absent() {
        let lien = PasCompare(Raison::Lien);
        let (gauche, droite) = comparer(&[la_bas("d", Genre::Lien)], &[dossier("D", 0)]);
        assert_eq!((gauche, droite), (vec![lien], vec![lien]));
        let (gauche, _) = comparer(&[la_bas("d", Genre::Fichier)], &[dossier("d", 0)]);
        assert_eq!(gauche, [Seul]);
    }

    /// Copié sur ce PC, il porte le nom que Windows accepte : c'est lui, ou un autre.
    #[test]
    fn un_nom_que_windows_refuse_retrouve_sa_copie() {
        let corrige = PasCompare(Raison::NomCorrige);
        let ici = [fichier("a_b.txt", 5, 0), fichier("c.txt", 5, 0)];
        let (gauche, droite) = comparer(&[la_bas("a:b.txt", Genre::Fichier)], &ici);
        assert_eq!((gauche, droite), (vec![corrige], vec![corrige, Seul]));
        // Sans sa copie, il est seul ; et un vrai homologue garde le sien.
        let (gauche, _) = comparer(&[la_bas("x:y", Genre::Fichier)], &ici);
        assert_eq!(gauche, [Seul]);
        let deux = [
            la_bas("a:b.txt", Genre::Fichier),
            la_bas("a_b.txt", Genre::Fichier),
        ];
        assert_eq!(comparer(&deux, &ici).0, [Seul, Aucune]);
    }

    #[test]
    fn ce_qui_est_cache_se_compte_une_fois() {
        let cache = |e: Entree, attributs| Entree { attributs, ..e };
        let protege = attr::CACHE | attr::SYSTEME;
        let a = [
            cache(fichier("deux", 5, 0), attr::CACHE),
            cache(fichier("un", 5, 0), attr::CACHE),
            cache(fichier("protege", 5, 0), protege),
            cache(fichier("pareil", 5, 0), attr::CACHE),
            cache(la_bas("lien", Genre::Lien), attr::CACHE),
            fichier("montre", 5, 0),
        ];
        let b = [
            cache(fichier("deux", 6, 0), attr::CACHE),
            fichier("pareil", 5, 0),
            dossier("lien", 0),
        ];
        let (de_a, de_b) = comparer(&a, &b);
        let caches = Caches::de([(&a, &de_a), (&b, &de_b)]);
        assert_eq!(
            caches.dits().as_deref(),
            Some("Éléments cachés : 2 différences, 1 pas comparé")
        );
        assert_eq!(Caches::default().dits(), None);
    }

    /// Un serveur date à la seconde, et ne dit pas tout : ce qui ne se sait pas n'est pas une différence.
    #[test]
    fn un_element_distant_ne_se_compare_que_sur_ce_qu_il_dit() {
        let la_bas = |genre, taille, modifie| {
            let element = EntreeDistante {
                nom: NomDistant::new("a").unwrap(),
                etat: Etat {
                    genre,
                    taille,
                    modifie,
                    ..Etat::default()
                },
                cible: None,
            };
            element.en_liste(|_| DateLocale::default())
        };
        let ici = fichier("a", 5, 60_900);
        for (la, attendu) in [
            (la_bas(Genre::Fichier, 5, Some(60)), Aucune),
            (la_bas(Genre::Fichier, 5, Some(90)), DATE),
            (la_bas(Genre::Fichier, 6, Some(60)), Taille),
            (la_bas(Genre::Fichier, 6, None), Taille),
            (
                la_bas(Genre::Fichier, 5, None),
                PasCompare(Raison::SansDate),
            ),
            (la_bas(Genre::Lien, 5, Some(60)), PasCompare(Raison::Lien)),
            (
                la_bas(Genre::Special, 5, Some(60)),
                PasCompare(Raison::PasUnFichier),
            ),
            (
                la_bas(Genre::Illisible, 0, None),
                PasCompare(Raison::PasUnFichier),
            ),
        ] {
            let (d_ici, de_la) = comparer(std::slice::from_ref(&ici), &[la]);
            assert_eq!((&d_ici, &de_la), (&vec![attendu], &vec![attendu]));
        }
        // Un dossier, sans date, n'en a pas besoin.
        let la = la_bas(Genre::Dossier, 0, None);
        assert_eq!(comparer(&[dossier("a", 0)], &[la]).0, [Aucune]);
    }

    #[test]
    fn deux_secondes_d_ecart_ne_comptent_pas() {
        let a = [fichier("a", 1, 10_000), fichier("b", 1, 10_000)];
        let b = [fichier("a", 1, 12_000), fichier("b", 1, 7_999)];
        assert_eq!(comparer(&a, &b), (vec![Aucune, DATE], vec![Aucune, DATE]));
        // Des dates aux deux bouts de ce que Windows sait écrire ne débordent pas.
        let (de_a, _) = comparer(&[fichier("a", 1, i64::MIN)], &[fichier("a", 1, i64::MAX)]);
        assert_eq!(de_a, [DATE]);
    }

    #[test]
    fn deux_dates_se_montrent_assez_precises_pour_differer() {
        let le = |jour, heure, minute| DateLocale {
            jour,
            heure,
            minute,
            ..DateLocale::default()
        };
        let entre = |autre| Precision::entre(&le(1, 10, 5), &autre);
        assert_eq!(entre(le(2, 10, 5)), Precision::Jour);
        assert_eq!(entre(le(1, 11, 5)), Precision::Minute);
        assert_eq!(entre(le(1, 10, 6)), Precision::Minute);
        assert_eq!(entre(le(1, 10, 5)), Precision::Seconde);
    }

    #[test]
    fn un_dossier_ne_compte_que_par_sa_presence() {
        let a = [dossier("art", 0), dossier("seul", 0), dossier("x", 0)];
        let b = [dossier("ART", 90_000), fichier("x", 0, 0)];
        assert_eq!(
            comparer(&a, &b),
            (vec![Aucune, Seul, Seul], vec![Aucune, Seul]),
            "un fichier du même nom n'est pas ce dossier"
        );
    }

    #[test]
    fn une_liste_vide_rend_tout_seul() {
        let a = [fichier("a", 1, 0), dossier("b", 0)];
        assert_eq!(comparer(&a, &[]), (vec![Seul, Seul], vec![]));
        assert_eq!(comparer(&[], &a), (vec![], vec![Seul, Seul]));
        assert_eq!(comparer(&[], &[]), (vec![], vec![]));
    }

    /// Le coût sur 50 000 fichiers de chaque côté, à lancer à la main en release.
    #[test]
    #[ignore = "une mesure, pas une vérification"]
    fn cinquante_mille_fichiers() {
        let liste = |decalage: i64| -> Vec<Entree> {
            (0..50_000)
                .map(|i| fichier(&format!("Photo de vacances {i:05}.jpg"), 1, i * decalage))
                .collect()
        };
        let (a, b) = (liste(1), liste(2));
        let depart = std::time::Instant::now();
        let copie = (a.clone(), b.clone());
        let copiees = depart.elapsed();
        let rendu = comparer(&copie.0, &copie.1);
        println!(
            "deux copies : {copiees:?} ; comparaison : {:?} ; {}",
            depart.elapsed() - copiees,
            rendu.0.len()
        );
    }
}
