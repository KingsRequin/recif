//! L'avis de la fin d'une copie venue d'un hôte distant, ou envoyée là-bas : ce qui est arrivé, et tout ce qui ne l'est pas, ou pas sous son nom.

use recif_core::citation::{citer, minuscule};
use recif_core::distant::{BilanDistant, Defaut};
use recif_core::format::{accorder, elements};
use recif_sys::operations::Bilan;

use super::{elements_participe, ou};

const LISTE_INCOMPLETE: &str =
    "La liste de ce dossier était incomplète : d'autres éléments peuvent manquer.";

/// `ailleurs` : voir [`super::avis_de_fin`]. Ce qui manque d'abord : la fin d'un avis se coupe dans une fenêtre étroite.
pub(super) fn dire(bilan: &Bilan, distant: &BilanDistant, ailleurs: Option<&str>) -> String {
    let ou = ou(ailleurs);
    // Sur ce PC, ou là-bas.
    let copies = match bilan.crees.len() + distant.crees.len() {
        0 => None,
        n => Some(format!("{} {ou}", elements_participe(n, "copié"))),
    };
    let a_copie = copies.is_some();
    let debut = match (copies, bilan.erreurs.first()) {
        (Some(copies), _) if bilan.annulee => format!("Copie arrêtée : {copies}."),
        (None, _) if bilan.annulee => "Copie arrêtée.".to_owned(),
        (Some(copies), _) => format!("{copies}."),
        // Rien n'a même commencé.
        (None, Some(raison))
            if distant.rates + distant.dossiers_rates + distant.incomplets + distant.incertains
                == 0 =>
        {
            return format!("Rien n'a été copié : {}", minuscule(raison));
        }
        // Rien ne le dit.
        (None, _) if distant.incertains > 0 => String::new(),
        (None, _) => "Rien n'a été copié.".to_owned(),
    };
    // Le premier de ceux que compte la phrase, jamais un autre.
    let raison = |defaut: Defaut| {
        let premier = distant.manquants.iter().find(|m| m.defaut == defaut);
        premier.map_or_else(|| ".".to_owned(), |premier| format!(" : {}", premier.dit()))
    };
    // Celui qui contient les autres.
    let perdus = (distant.manquants.iter()).filter(|m| m.defaut == Defaut::DossierRate);
    let perdu = perdus.min_by_key(|m| m.chemin.matches('/').count());
    let phrases = [
        // Avant tout : « 1 élément » cacherait tout ce qu'il contenait.
        compter(distant.dossiers_rates, |n| match (n, perdu) {
            (1, Some(perdu)) => format!(
                "Le dossier {} n'a pas été copié : {}",
                citer(perdu.nom()),
                minuscule(&perdu.raison)
            ),
            (1, None) => "1 dossier n'a pas été copié, ni rien de ce qu'il contient.".to_owned(),
            _ => format!(
                "{n} dossiers n'ont pas été copiés, ni rien de ce qu'ils contiennent{}",
                perdu.map_or_else(|| ".".to_owned(), |perdu| format!(" : {}", perdu.dit()))
            ),
        }),
        Some(debut).filter(|debut| !debut.is_empty()),
        // Ni arrivé, ni resté.
        compter(distant.incertains, |_| {
            format!("À vérifier{}", raison(Defaut::Incertain))
        }),
        compter(distant.rates, |n| {
            let rates = format!("{} {} pas pu être copié{}", elements(n), ont(n), s(n));
            rates + &raison(Defaut::Rate)
        }),
        compter(distant.incomplets, |n| {
            let sont = accorder(n as u64, "est", "sont");
            let incomplets = format!("{n} dossier{} {sont} incomplet{}", s(n), s(n));
            incomplets + &raison(Defaut::Incomplet)
        }),
        (distant.liste_incomplete && a_copie).then(|| LISTE_INCOMPLETE.to_owned()),
        compter(distant.ignores, |n| {
            let leur = accorder(n as u64, "son nom était", "leurs noms étaient");
            let ignores = elements_participe(n, "ignoré");
            format!("{ignores} : {leur} déjà pris.")
        }),
        compter(distant.non_remplaces, |n| {
            let leur = accorder(
                n as u64,
                "son nom était pris, il en a reçu un autre",
                "leurs noms étaient pris, ils en ont reçu d'autres",
            );
            format!("{} {} rien remplacé : {leur}.", elements(n), ont(n))
        }),
        compter(distant.egares, |n| match n {
            1 => "L'ancien fichier est parti, mais Récif ne l'a pas retrouvé dans la corbeille."
                .to_owned(),
            n => format!(
                "{n} anciens fichiers sont partis, mais Récif ne les a pas retrouvés dans la corbeille."
            ),
        }),
        compter(bilan.effaces.len(), |n| {
            match n {
            1 => "L'ancien fichier a été supprimé définitivement : Windows ne pouvait pas le mettre à la corbeille."
                .to_owned(),
            n => format!(
                "{n} anciens fichiers ont été supprimés définitivement : Windows ne pouvait pas les mettre à la corbeille."
            ),
        }
        }),
        compter(distant.liens, |n| {
            format!("{n} lien{} {} pas été copié{}.", s(n), ont(n), s(n))
        }),
        compter(distant.speciaux, |n| {
            let special = accorder(n as u64, "élément spécial", "éléments spéciaux");
            format!("{n} {special} {} pas été copié{}.", ont(n), s(n))
        }),
        compter(distant.sans_date, |n| {
            let leur = accorder(n as u64, "a perdu sa date", "ont perdu leur date");
            format!("{} {leur} de modification.", elements(n))
        }),
        compter(distant.prives, |n| {
            let ne = accorder(n as u64, "ne se lit", "ne se lisent");
            format!(
                "{} {ne} que de ton compte : ce serveur a refusé leurs droits.",
                elements(n)
            )
        }),
        // Là-bas, l'ancien n'est plus nulle part.
        compter(distant.remplaces, |n| match n {
            1 if !distant.crees.is_empty() => "L'ancien fichier est remplacé.".to_owned(),
            n if !distant.crees.is_empty() => format!("{n} anciens fichiers sont remplacés."),
            1 => "L'ancien fichier est à la corbeille.".to_owned(),
            n => format!("{n} anciens fichiers sont à la corbeille."),
        }),
        compter(distant.corriges, |n| {
            format!("{n} nom{} corrigé{} pour Windows.", s(n), s(n))
        }),
    ];
    phrases.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// Vrai si cette fin dit un manque, ou une perte : son avis attend d'être lu.
pub(in crate::actions::chantier) fn est_a_garder(bilan: &Bilan, distant: &BilanDistant) -> bool {
    // Un ancien fichier a pu partir à la corbeille, et ne pas en revenir.
    let rien_de_fait = bilan.annulee
        && bilan.crees.is_empty()
        && bilan.effaces.is_empty()
        && distant.remplaces == 0;
    !(rien_de_fait && distant.est_sans_defaut())
        && (bilan.annulee
            || !bilan.erreurs.is_empty()
            || !bilan.effaces.is_empty()
            || !distant.est_sans_defaut())
}

fn compter(n: usize, dire: impl FnOnce(usize) -> String) -> Option<String> {
    (n > 0).then(|| dire(n))
}

fn ont(n: usize) -> &'static str {
    accorder(n as u64, "n'a", "n'ont")
}

fn s(n: usize) -> &'static str {
    accorder(n as u64, "", "s")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use recif_core::citation::sans_delimiteurs;
    use recif_core::distant::Manquant;

    use super::*;

    fn dit(copies: usize, erreurs: &[&str], distant: BilanDistant) -> String {
        let bilan = Bilan {
            crees: vec![PathBuf::from("x"); copies],
            erreurs: erreurs.iter().map(|&e| e.to_owned()).collect(),
            ..Bilan::default()
        };
        sans_delimiteurs(&dire(&bilan, &distant, None))
    }

    #[test]
    fn chaque_manque_a_sa_phrase() {
        let rien = BilanDistant::default();
        assert_eq!(dit(2, &[], rien.clone()), "2 éléments copiés ici.");
        assert_eq!(
            dit(0, &["La connexion s'est coupée."], rien.clone()),
            "Rien n'a été copié : la connexion s'est coupée."
        );
        assert_eq!(
            dit(0, &["Windows a refusé d'écrire dans ce dossier."], rien),
            "Rien n'a été copié : Windows a refusé d'écrire dans ce dossier."
        );
        let manquant = |chemin: &str, defaut| Manquant {
            chemin: chemin.to_owned(),
            defaut,
            raison: "Ce lieu en refuse l'accès.".into(),
        };
        // Chaque raison est celle de l'élément que sa phrase compte.
        let rates = BilanDistant {
            rates: 2,
            incomplets: 1,
            corriges: 1,
            liste_incomplete: true,
            manquants: [
                manquant("d", Defaut::Incomplet),
                manquant("e/a", Defaut::Rate),
            ]
            .into(),
            ..BilanDistant::default()
        };
        assert_eq!(
            dit(1, &[], rates),
            "1 élément copié ici. 2 éléments n'ont pas pu être copiés : « a », ce lieu en refuse l'accès. 1 dossier est \
             incomplet : « d », ce lieu en refuse l'accès. La liste de ce dossier était incomplète : d'autres éléments \
             peuvent manquer. 1 nom corrigé pour Windows."
        );
        // Tout un dossier perdu se dit d'abord, et à part : ce n'est pas « 1 élément ».
        let perdu = |copies, dossiers_rates| {
            let perdu = BilanDistant {
                rates: 1,
                dossiers_rates,
                manquants: [
                    manquant("d/x", Defaut::Rate),
                    manquant("d/e", Defaut::DossierRate),
                    manquant("d", Defaut::DossierRate),
                ]
                .into(),
                ..BilanDistant::default()
            };
            dit(copies, &["x"], perdu)
        };
        assert_eq!(
            perdu(1, 1),
            "Le dossier « d » n'a pas été copié : ce lieu en refuse l'accès. 1 élément copié ici. 1 élément n'a pas pu être \
             copié : « x », ce lieu en refuse l'accès."
        );
        assert!(perdu(0, 2).starts_with(
            "2 dossiers n'ont pas été copiés, ni rien de ce qu'ils contiennent : « d », ce lieu en refuse l'accès. Rien n'a été \
             copié."
        ));
        let incomplet = BilanDistant {
            incomplets: 1,
            liens: 2,
            speciaux: 1,
            sans_date: 2,
            manquants: [manquant("l", Defaut::Lien)].into(),
            ..BilanDistant::default()
        };
        assert_eq!(
            dit(1, &[], incomplet),
            "1 élément copié ici. 1 dossier est incomplet. 2 liens n'ont pas été copiés. 1 élément spécial n'a pas été copié. \
             2 éléments ont perdu leur date de modification."
        );
        let pris = BilanDistant {
            ignores: 2,
            remplaces: 1,
            non_remplaces: 1,
            egares: 1,
            ..BilanDistant::default()
        };
        assert_eq!(
            dit(1, &[], pris),
            "1 élément copié ici. 2 éléments ignorés : leurs noms étaient déjà pris. 1 élément n'a rien remplacé : \
             son nom était pris, il en a reçu un autre. L'ancien fichier est parti, mais Récif ne l'a pas retrouvé dans la corbeille. \
             L'ancien fichier est à la corbeille."
        );
    }

    /// Un manque ou une perte attend d'être lu ; une copie entière, ou arrêtée avant de rien faire, passe.
    #[test]
    fn seul_un_manque_se_garde() {
        let garde = |f: fn(&mut Bilan, &mut BilanDistant)| {
            let mut bilan = Bilan {
                crees: vec![PathBuf::from("x")],
                ..Bilan::default()
            };
            let mut distant = BilanDistant::default();
            f(&mut bilan, &mut distant);
            est_a_garder(&bilan, &distant)
        };
        assert!(!garde(|_, _| {}));
        assert!(!garde(|_, d| {
            d.corriges = 1;
            d.remplaces = 1;
        }));
        assert!(!garde(|b, _| {
            b.annulee = true;
            b.crees.clear();
        }));
        // Arrêtée, mais l'ancien fichier n'est pas revenu de la corbeille.
        assert!(garde(|b, d| {
            b.annulee = true;
            b.crees.clear();
            d.remplaces = 1;
        }));
        assert!(garde(|b, _| b.annulee = true));
        assert!(garde(|b, _| b.erreurs.push("x".into())));
        assert!(garde(|b, _| b.effaces.push("x".into())));
        assert!(garde(|_, d| d.rates = 1));
        assert!(garde(|_, d| d.dossiers_rates = 1));
        assert!(garde(|_, d| d.liste_incomplete = true));
        assert!(garde(|_, d| d.egares = 1));
        assert!(garde(|_, d| d.sans_date = 1));
        assert!(garde(|_, d| d.non_remplaces = 1));
    }

    #[test]
    fn arretee_elle_dit_ce_qui_est_la() {
        let arretee = |copies| {
            let bilan = Bilan {
                annulee: true,
                crees: vec![PathBuf::from("x"); copies],
                ..Bilan::default()
            };
            sans_delimiteurs(&dire(&bilan, &BilanDistant::default(), Some("Photos")))
        };
        assert_eq!(arretee(0), "Copie arrêtée.");
        assert_eq!(
            arretee(1),
            "Copie arrêtée : 1 élément copié dans « Photos »."
        );
    }
}
