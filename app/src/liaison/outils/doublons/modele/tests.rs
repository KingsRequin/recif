//! La liste, par toute suite de gestes et d'arrivées : elle dit toujours vrai, ne bouge pas quand elle est tenue, et
//! laisse un fichier de chaque groupe.

mod mesures;

use std::collections::HashSet;
use std::rc::Rc;

use essais_par_regles::prelude::*;
use recif_core::doublons::Exemplaire;
use recif_core::entree::DateLocale;
use slint::{FilterModel, ModelRc};

use super::*;

const DOSSIER: &str = r"C:\Photos";

/// Un groupe de fichiers de `taille` octets ; pour chacun, combien de noms trouvés, et combien ailleurs.
fn groupe(numero: usize, taille: u64, fichiers: &[(usize, u32)]) -> Groupe {
    let un = |(rang, &(noms, ailleurs)): (usize, &(usize, u32))| Exemplaire {
        chemins: (0..noms)
            .map(|nom| format!(r"{DOSSIER}\{numero}\{rang}-{nom}.jpg").into())
            .collect(),
        identite: (1, (numero * 100 + rang) as u128),
        liens: noms as u32 + ailleurs,
        place: taille,
        modifie: rang as u64,
        change: 0,
        date: DateLocale::default(),
    };
    Groupe::nouveau(taille, fichiers.iter().enumerate().map(un).collect()).unwrap()
}

fn lignes(modele: &ModeleDesDoublons) -> Vec<LigneDeDoublon> {
    let toutes = 0..modele.row_count();
    toutes.map(|i| modele.row_data(i).unwrap()).collect()
}

#[derive(Debug, Clone)]
enum Geste {
    /// Un clic sur la case d'une ligne, prise au hasard parmi celles qui se voient.
    Clic(prop::sample::Index),
    Garder(bool),
    ToutDecocher,
    Arrivent(Vec<(u64, Vec<(usize, u32)>)>),
    Tenir(bool),
    /// Un groupe s'en va, ou seulement un de ses fichiers.
    Retirer(prop::sample::Index, bool),
}

fn gestes() -> impl Strategy<Value = Vec<Geste>> {
    let fichiers = vec((1..3_usize, 0..2_u32), 2..4);
    let geste = prop_oneof![
        6 => any::<prop::sample::Index>().prop_map(Geste::Clic),
        2 => any::<bool>().prop_map(Geste::Garder),
        1 => Just(Geste::ToutDecocher),
        3 => vec((1..9_u64, fichiers), 0..4).prop_map(Geste::Arrivent),
        2 => any::<bool>().prop_map(Geste::Tenir),
        2 => any::<(prop::sample::Index, bool)>().prop_map(|(ou, un)| Geste::Retirer(ou, un)),
    ];
    vec(geste, 1..30)
}

proptest! {
    #![proptest_config(reglages(1000))]
    #[test]
    fn la_liste_dit_vrai_et_garde_un_fichier_de_chaque_groupe(gestes in gestes()) {
        let modele = Rc::new(ModeleDesDoublons::sur(DOSSIER.into()));
        // Il ne sait de la liste que ce qu'elle annonce, comme l'écran.
        let ecran = FilterModel::new(ModelRc::from(Rc::clone(&modele)), |_| true);
        let (mut tenue, mut arrives) = (false, 0);
        for geste in gestes {
            let avant = lignes(&modele);
            match geste {
                Geste::Clic(ou) if !avant.is_empty() => {
                    let ligne = ou.get(&avant);
                    let fait = modele.basculer(Vise::de(ligne).unwrap());
                    if ligne.genre == GenreDeLigne::Fichier {
                        prop_assert_eq!(fait == Bascule::Refusee, ligne.dernier);
                    }
                }
                Geste::Garder(recent) => {
                    modele.regler(Some(if recent { Garder::Recent } else { Garder::Ancien }));
                }
                Geste::ToutDecocher => modele.regler(None),
                Geste::Arrivent(groupes) => {
                    let mut neufs = Vec::new();
                    for (taille, fichiers) in groupes {
                        neufs.push(groupe(arrives, taille, &fichiers));
                        arrives += 1;
                    }
                    modele.ajouter(neufs, tenue);
                    if tenue {
                        prop_assert_eq!(&lignes(&modele)[..avant.len()], &avant[..], "rien ne bouge");
                    }
                }
                Geste::Tenir(voulu) => {
                    tenue = voulu;
                    if !tenue {
                        modele.trier();
                    }
                }
                Geste::Retirer(ou, un) if !avant.is_empty() => {
                    let ligne = ou.get(&avant);
                    let (groupe, rang) = (ligne.groupe as usize, ligne.rang as usize);
                    let mut contenu = modele.copie();
                    match un {
                        true => contenu.retirer(&[], &[(groupe, vec![rang])]),
                        false => contenu.retirer(&[groupe], &[]),
                    }
                    if !tenue {
                        contenu.trier();
                    }
                    modele.remplacer(contenu);
                }
                Geste::Clic(_) | Geste::Retirer(..) => {}
            }

            let vues = lignes(&modele);
            prop_assert_eq!(ecran.iter().collect::<Vec<_>>(), vues.clone());
            prop_assert!(modele.row_data(vues.len()).is_none());
            let groupes = modele.groupes();
            let titres = vues.iter().filter(|l| l.genre == GenreDeLigne::Groupe);
            let ordre: Vec<_> = titres.map(|l| l.groupe as usize).collect();
            if tenue {
                let uniques: HashSet<_> = ordre.iter().collect();
                prop_assert_eq!(uniques, groupes.ordre().iter().collect());
            } else {
                prop_assert_eq!(&ordre[..], groupes.ordre());
            }
            let mut coches = 0;
            for &numero in &ordre {
                let lui = groupes.groupe(numero).unwrap();
                let du_groupe = vues.iter().filter(|l| l.groupe as usize == numero).skip(1);
                let noms: Vec<_> = du_groupe.collect();
                prop_assert_eq!(noms.len(), lui.noms());
                for ligne in &noms {
                    let vise = Vise::de(ligne).unwrap();
                    let chemin = modele.chemin(vise).unwrap();
                    prop_assert!(chemin.ends_with(ligne.nom_du_fichier.as_str()));
                    prop_assert_eq!(ligne.coche, groupes.est_coche(numero, vise.rang));
                }
                let fichiers = noms.iter().filter(|l| l.genre == GenreDeLigne::Fichier);
                let restent = fichiers.clone().filter(|l| !l.coche).count();
                prop_assert!(restent > 0, "un exemplaire reste");
                let derniers = fichiers.clone().filter(|l| l.dernier).count();
                prop_assert_eq!(derniers, usize::from(restent == 1));
                coches += fichiers.count() - restent;
            }
            prop_assert_eq!(groupes.coches().fichiers, coches);
        }
    }
}

#[test]
fn une_ligne_dit_ou_est_le_fichier_et_ce_qu_il_vaut() {
    let modele = ModeleDesDoublons::sur(DOSSIER.into());
    modele.ajouter(vec![groupe(7, 2048, &[(1, 0), (2, 0), (1, 1)])], false);
    assert_eq!(
        modele.basculer(Vise {
            groupe: 0,
            rang: 0,
            nom: 0
        }),
        Bascule::Faite
    );
    assert_eq!(
        modele.basculer(Vise {
            groupe: 0,
            rang: 2,
            nom: 0
        }),
        Bascule::SansGain
    );
    let vues = lignes(&modele);
    let dites: Vec<_> = (vues.iter())
        .map(|l| {
            (
                l.nom_du_fichier.as_str(),
                l.dossier.as_str(),
                l.note.as_str(),
                l.coche,
            )
        })
        .collect();
    let dossier = r"Photos\7";
    assert_eq!(
        dites,
        [
            (
                "3 fichiers (4 noms) de 2,0 Ko",
                "",
                "4,0 Ko à gagner",
                false
            ),
            ("0-0.jpg", dossier, "", true),
            ("1-0.jpg", dossier, LE_DERNIER, false),
            ("1-1.jpg", dossier, MEME_FICHIER, false),
            ("2-0.jpg", dossier, NE_LIBERE_RIEN, true),
        ]
    );
}
