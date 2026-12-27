//! Ce que l'aperçu demande à un hôte distant : où mène un lien, et le contenu d'un fichier. Sa session ne sert qu'à cela, et ses
//! demandes s'y suivent : un hôte ne lit pour lui qu'un fichier à la fois.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Instant;

use recif_core::apercu::Jeton;
use recif_core::distant::{Etat, LieuDistant, NomDistant, Panne, noms};

use super::Retour;
use super::distant::{Reponse, en_insistant};
use crate::ailleurs::apercus::{Cache, Rate, Venu};
use crate::ailleurs::{Session, Usage, regarder_pour};
use crate::journal;

/// Où mène un lien.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bout {
    /// Ce qui y est écrit, pour l'écran.
    pub ecrit: String,
    /// Le nom et l'état de ce qui est au bout ; `None` : il n'y a rien.
    pub vise: Option<(NomDistant, Etat)>,
}

/// Lit où mène le lien `lieu`, sans rien lire de ce qui est au bout.
pub fn suivre_un_lien(lieu: LieuDistant, jeton: Jeton, retour: Retour<Result<Bout, Panne>>) {
    let reponse = Reponse::ou(retour, Err(Panne::Interne));
    let hote = lieu.hote.clone();
    let _ = regarder_pour(&hote, Usage::Apercu, move |session| {
        let trouve = en_insistant(
            session,
            &jeton,
            || true,
            |lointain| {
                let ecrit = noms::montrer(&lointain.cible(&lieu.chemin, &jeton)?);
                let etat = match lointain.etat_suivi(&lieu.chemin, &jeton) {
                    Ok(etat) => etat,
                    Err(Panne::Introuvable | Panne::LienSansFin) => {
                        return Ok(Bout { ecrit, vise: None });
                    }
                    Err(panne) => return Err(panne),
                };
                let reel = lointain.chemin_reel(&lieu.chemin, &jeton)?;
                // La racine n'a pas de nom : celui du lien.
                let nom = reel.nom().or_else(|| lieu.chemin.nom());
                let vise = Some((nom.ok_or(Panne::Interne)?, etat));
                Ok(Bout { ecrit, vise })
            },
        );
        reponse.rendre(trouve);
    });
}

/// Fait venir `lieu`, qu'on a vu dans cet `etat`, dans `cache`, sous ce `nom` ; `du_texte` : voir [`Cache::faire_venir`].
pub fn faire_venir(
    cache: Cache,
    lieu: LieuDistant,
    etat: Etat,
    nom: String,
    du_texte: bool,
    jeton: Jeton,
    retour: Retour<Result<Arc<Venu>, Rate>>,
) {
    let reponse = Reponse::ou(retour, Err(Rate::LaBas(Panne::Interne)));
    let hote = lieu.hote.clone();
    let _ = regarder_pour(&hote, Usage::Apercu, move |session| {
        let debut = Instant::now();
        // Sans joindre personne.
        if let Some(venu) = cache.deja(&lieu, &etat) {
            return reponse.rendre(Ok(venu));
        }
        let rendu = lire(session, &cache, &lieu, &etat, &nom, du_texte, &jeton);
        journal::debug(format_args!(
            "aperçu : {} octets chez {}, {}, en {} ms",
            etat.taille,
            lieu.hote.genre(),
            match &rendu {
                Ok(_) => "venus",
                Err(Rate::LaBas(Panne::Arretee)) => "arrêtés",
                Err(_) => "pas venus",
            },
            debut.elapsed().as_millis()
        ));
        reponse.rendre(rendu);
    });
}

fn lire(
    session: &mut Session,
    cache: &Cache,
    lieu: &LieuDistant,
    etat: &Etat,
    nom: &str,
    du_texte: bool,
    jeton: &Jeton,
) -> Result<Arc<Venu>, Rate> {
    let places = Arc::clone(session.places());
    let Some(_place) = places.apercu(jeton) else {
        return Err(Rate::LaBas(Panne::Arretee));
    };
    // Ce qui rate sur ce PC ne dit rien de la session.
    let ici = RefCell::new(None);
    let la_bas = en_insistant(
        session,
        jeton,
        || true,
        |lointain| match cache.faire_venir(lointain, lieu, etat, nom, du_texte, jeton) {
            Err(Rate::LaBas(panne)) => Err(panne),
            rendu => {
                ici.replace(Some(rendu));
                Ok(())
            }
        },
    );
    la_bas.map_err(Rate::LaBas)?;
    let rendu = ici.into_inner();
    rendu.unwrap_or(Err(Rate::LaBas(Panne::Interne)))
}
