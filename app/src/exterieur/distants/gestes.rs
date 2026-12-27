//! Créer, renommer et déplacer chez un hôte, et défaire ces deux derniers. Rien ne s'y écrase.

use std::borrow::Cow;
use std::collections::HashMap;

use recif_core::annulation::Faite;
use recif_core::citation::citer;
use recif_core::distant::noms::sans_casse;
use recif_core::distant::{
    BilanDistant, CheminDistant, Defaut, Genre, LieuDistant, NomDistant, Panne, Voulu,
};
use recif_distant::Annuaire;
use recif_sys::operations::{Annulation, Bilan};

use super::super::archives::suivi::Arret;
use super::arbre::Arbre;
use super::envoyer::{DOSSIER_D_APPLIS, est_place};
use super::la_bas::{LaBas, Verdict, libre, nom_neuf};
use crate::ailleurs::PAS_A_LA_RACINE;

const REPRISES_MAX: usize = 5;
const DANS_LUI_MEME: &str = "Un dossier ne va pas dans lui-même.";

/// Crée un dossier, ou un fichier vide, sous ce nom ou son premier voisin libre.
pub(super) fn creer(
    lieux: &dyn Annuaire,
    annulation: &Annulation,
    dans: &LieuDistant,
    nom: &NomDistant,
    dossier: bool,
) -> Result<Bilan, Arret> {
    if dossier && dans.chemin == CheminDistant::racine() {
        return Err(Arret::Echec(format!("{PAS_A_LA_RACINE}.")));
    }
    let mut la = LaBas::ouvrir(lieux, &dans.hote, annulation)?;
    let mut bilan = BilanDistant::default();
    for reprise in 0.. {
        let trouve = la.nom_libre(&dans.chemin, nom, dossier);
        let trouve = trouve.map_err(|panne| la.arret(panne))?;
        let arrivee = dans.chemin.joindre(&trouve);
        let fait = match dossier {
            true => creer_un_dossier(&mut la, &arrivee),
            false => creer_un_fichier(&mut la, &arrivee),
        };
        match fait {
            Ok(Verdict::Fait) => bilan.crees.push(dans.avec(arrivee)),
            // D'un geste qui n'a pas rendu de panne, jamais.
            Ok(Verdict::PasFait) => {}
            Ok(Verdict::Inconnu(pourquoi)) => {
                bilan.incertains = 1;
                let mut arbre = Arbre::default();
                arbre.manquer(None, &trouve, Defaut::Incertain, pourquoi.into());
                bilan.manquants = arbre.manquants.into();
            }
            Err(Panne::NomPris) if reprise < REPRISES_MAX => continue,
            Err(Panne::NonPrisEnCharge) => {
                return Err(Arret::Echec(DOSSIER_D_APPLIS.to_owned()));
            }
            Err(panne) => return Err(la.arret(panne)),
        }
        break;
    }
    Ok(Bilan {
        annulee: bilan.incertains > 0 && la.est_arrete(),
        avance: !bilan.crees.is_empty(),
        distant: Some(bilan),
        ..Bilan::default()
    })
}

fn creer_un_dossier(la: &mut LaBas, arrivee: &CheminDistant) -> Result<Verdict, Panne> {
    let Err(panne) = la.session.creer_dossier(arrivee, &la.jeton) else {
        return Ok(Verdict::Fait);
    };
    let verdict = la.conclure(panne, |session, jeton| {
        Ok(Some(!libre(session, arrivee, jeton)?))
    });
    match verdict {
        Verdict::PasFait => Err(panne),
        verdict => Ok(verdict),
    }
}

fn creer_un_fichier(la: &mut LaBas, arrivee: &CheminDistant) -> Result<Verdict, Panne> {
    let dossier = arrivee.parent().unwrap_or_else(CheminDistant::racine);
    let provisoire = dossier.joindre(&nom_neuf());
    let (session, jeton) = (&mut la.session, &la.jeton);
    let vide = &mut std::io::empty();
    let ecrit =
        session.ecrire_provisoire(&provisoire, vide, 0, &Voulu::default(), jeton, &mut |_| {});
    let etat = match ecrit {
        Ok(etat) => etat,
        Err(panne) => {
            if panne.ferme_la_session() {
                la.effacer(&provisoire);
            }
            return Err(panne);
        }
    };
    let Err(panne) = session.mettre_en_place(&provisoire, arrivee, jeton) else {
        return Ok(Verdict::Fait);
    };
    let verdict = la.conclure(panne, |session, jeton| {
        est_place(session, &provisoire, arrivee, &etat, jeton)
    });
    match verdict {
        Verdict::PasFait => {
            la.effacer(&provisoire);
            Err(panne)
        }
        verdict => Ok(verdict),
    }
}

/// Donne à chaque élément l'autre chemin de sa paire, dans l'ordre ; ce qui ne le peut pas reste, et se dit. `inverse` : c'est
/// Ctrl+Z.
pub(super) fn renommer(
    lieux: &dyn Annuaire,
    annulation: &Annulation,
    paires: Vec<(LieuDistant, LieuDistant)>,
    inverse: bool,
) -> Result<Bilan, Arret> {
    let Some((premier, _)) = paires.first() else {
        return Ok(Bilan::default());
    };
    let hote = premier.hote.clone();
    let mut la = LaBas::ouvrir(lieux, &hote, annulation)?;
    let mut dits = Arbre::default();
    let mut bilan = BilanDistant::default();
    let mut faites = Vec::new();
    let mut dossiers = HashMap::new();
    let mut arret = None;
    for (de, vers) in paires {
        if arret.is_none() && la.est_arrete() {
            arret = Some(Arret::Demande);
        }
        if arret.is_some() {
            bilan.restes.push(de);
            continue;
        }
        let nom = de.chemin.nom();
        let nom = nom.as_ref();
        match renommer_un(&mut la, &de.chemin, &vers.chemin) {
            Ok(()) => {
                // Même si l'arrêt vient d'être demandé : c'est fait, et un fichier ouvert doit le suivre.
                let vrais = la.malgre_l_arret(|la| {
                    [&de, &vers].map(|lieu| vrai_lieu(la, &mut dossiers, lieu))
                });
                bilan.renommes.push(vrais.into());
                bilan.crees.push(vers.clone());
                faites.push((de, vers));
            }
            Err(Rate::Refus(panne)) => {
                if panne.ferme_la_session() || panne == Panne::Arretee {
                    arret = Some(la.arret(panne));
                }
                if arret != Some(Arret::Demande)
                    && let Some(nom) = nom
                {
                    dits.rater(None, nom, panne.phrase().into());
                }
                bilan.restes.push(de);
            }
            Err(Rate::Autre(pourquoi)) => {
                if let Some(nom) = nom {
                    dits.rater(None, nom, pourquoi.into());
                }
                bilan.restes.push(de);
            }
            Err(Rate::Incertain(pourquoi)) => {
                bilan.incertains += 1;
                if let Some(nom) = nom {
                    dits.manquer(None, nom, Defaut::Incertain, pourquoi.clone());
                }
                arret = Some(match la.est_arrete() {
                    true => Arret::Demande,
                    false => Arret::Echec(pourquoi.into_owned()),
                });
                // Ctrl+Z y reviendra : il relit les deux noms d'abord.
                bilan.restes.extend(inverse.then_some(de));
            }
        }
    }
    bilan.rates = dits.rates;
    bilan.manquants = dits.manquants.into();
    bilan.manquants_tus = dits.manquants_tus;
    Ok(Bilan {
        avance: !faites.is_empty(),
        faite: (!faites.is_empty()).then_some(Faite::RenommageDistant { paires: faites }),
        annulee: arret == Some(Arret::Demande),
        erreurs: dits.erreurs,
        distant: Some(bilan),
        ..Bilan::default()
    })
}

/// `lieu`, aucun lien suivi au-dessus de lui ; tel quel si l'hôte ne le dit pas. `dossiers` retient ce qu'il en a dit.
fn vrai_lieu(
    la: &mut LaBas,
    dossiers: &mut HashMap<CheminDistant, CheminDistant>,
    lieu: &LieuDistant,
) -> LieuDistant {
    let (Some(dossier), Some(nom)) = (lieu.chemin.parent(), lieu.chemin.nom()) else {
        return lieu.clone();
    };
    let vrai = dossiers.entry(dossier).or_insert_with_key(|dossier| {
        let vrai = la.session.chemin_reel(dossier, &la.jeton);
        vrai.unwrap_or_else(|_| dossier.clone())
    });
    lieu.avec(vrai.joindre(&nom))
}

enum Rate {
    Refus(Panne),
    Autre(&'static str),
    Incertain(Cow<'static, str>),
}

impl From<Panne> for Rate {
    fn from(panne: Panne) -> Self {
        Self::Refus(panne)
    }
}

/// Les deux noms se relisent d'abord : l'ancien doit être là, et le nouveau, libre.
fn renommer_un(la: &mut LaBas, de: &CheminDistant, vers: &CheminDistant) -> Result<(), Rate> {
    if vers != de && vers.est_dans(de) {
        return Err(Rate::Autre(DANS_LUI_MEME));
    }
    if la.est_libre(de)? {
        return Err(Panne::Introuvable.into());
    }
    let seule_casse = vers != de
        && de.parent() == vers.parent()
        && sans_casse(de.octets()) == sans_casse(vers.octets());
    // Chez un téléphone, regarder « été » avant de renommer « Été » le laisse pris pour longtemps, par un élément qui n'est plus
    // là, et `mv -n` ne fait alors rien : la liste seule dit s'il est libre (R2498).
    let a_ne_pas_regarder = seule_casse && la.est_un_telephone();
    if !a_ne_pas_regarder && la.est_libre(vers)? {
        return passer(la, de, vers);
    }
    // Là où la casse ne se distingue pas, le nouveau nom est déjà pris, par lui-même : il passe par un autre (R2256).
    if !(seule_casse && la.porte_ce_nom(de)? && !la.porte_ce_nom(vers)?) {
        return Err(Panne::NomPris.into());
    }
    let dossier = de.parent().unwrap_or_else(CheminDistant::racine);
    let milieu = dossier.joindre(&nom_neuf());
    let rate = match passer(la, de, &milieu) {
        // Il n'a pas bougé.
        Err(Rate::Refus(panne)) => return Err(panne.into()),
        Err(rate) => rate,
        Ok(()) => match passer(la, &milieu, vers) {
            Ok(()) => return Ok(()),
            Err(rate) => rate,
        },
    };
    let panne = match rate {
        Rate::Refus(panne) => panne,
        Rate::Autre(_) | Rate::Incertain(_) => Panne::Coupee,
    };
    // Il ne reste pas sous un nom caché, même si l'utilisateur vient de tout arrêter.
    match la.malgre_l_arret(|la| demeler(la, de, &milieu, vers)) {
        Ok(true) => Ok(()),
        Ok(false) => Err(panne.into()),
        Err(_) => {
            let nom = milieu.nom().map(|nom| nom.affiche()).unwrap_or_default();
            Err(Rate::Incertain(
                format!(
                    "Il porte peut-être encore un nom provisoire, {}, qui est caché : relis ce dossier avec les éléments cachés, \
                     et renomme-le.",
                    citer(&nom)
                )
                .into(),
            ))
        }
    }
}

/// Un élément passait de `de` à `vers` par `milieu`, et s'est arrêté en route : il retrouve son ancien nom, sauf s'il a déjà le
/// nouveau, ce que `Ok(true)` dit.
fn demeler(
    la: &mut LaBas,
    de: &CheminDistant,
    milieu: &CheminDistant,
    vers: &CheminDistant,
) -> Result<bool, Panne> {
    let au_milieu = match la.est_libre(milieu) {
        // La session ne sert plus.
        Err(_) => {
            la.rouvrir()?;
            !la.est_libre(milieu)?
        }
        Ok(libre) => !libre,
    };
    if au_milieu {
        return la.session.renommer(milieu, de, &la.jeton).map(|()| false);
    }
    match (la.porte_ce_nom(vers)?, la.porte_ce_nom(de)?) {
        (true, false) => Ok(true),
        (false, true) => Ok(false),
        _ => Err(Panne::Incertaine),
    }
}

fn passer(la: &mut LaBas, de: &CheminDistant, vers: &CheminDistant) -> Result<(), Rate> {
    let Err(panne) = la.session.renommer(de, vers, &la.jeton) else {
        return Ok(());
    };
    let verdict = la.conclure(panne, |session, jeton| {
        let parti = libre(session, de, jeton)?;
        let arrive = !libre(session, vers, jeton)?;
        Ok((parti == arrive).then_some(arrive))
    });
    match verdict {
        Verdict::Fait => Ok(()),
        Verdict::PasFait => Err(panne.into()),
        Verdict::Inconnu(pourquoi) => Err(Rate::Incertain(pourquoi.into())),
    }
}

/// Vrai si cet élément est un dossier, lien non suivi.
pub(super) fn est_un_dossier(la: &mut LaBas, chemin: &CheminDistant) -> Result<bool, Panne> {
    Ok(la.session.etat(chemin, &la.jeton)?.genre == Genre::Dossier)
}
