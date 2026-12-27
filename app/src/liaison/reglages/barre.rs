//! La rubrique « Barre latérale » : les favoris, les pages, et les serveurs et le téléphone qu'elle montre (R2814). Un
//! favori se désigne par son chemin tel que les réglages l'écrivent, et par son rang parmi ses doubles, une page par son
//! identité, un serveur par son alias.

use recif_core::citation::citer;
use recif_core::famille::picto_du_favori;
use recif_core::pages::{Couleur, IdPage, Pages};
use recif_core::reglages::{Changement, FavoriVise, GesteDeFavori};
use recif_distant::Serveur;
use recif_sys::coquille::{AChoisir, Boite};
use recif_ui::{GesteDeReglage, LigneDeReglage, SorteDeLigne};
use slint::{ModelRc, SharedString};

use super::lignes::{chemin, gestes, ligne, propos, titre};
use super::{Acte, Suite};
use crate::ailleurs::adresse::TELEPHONE;
use crate::barre_laterale::ailleurs::{LE_TELEPHONE, autres_noms, noms_caches, signe_de_l_hote};
use crate::barre_laterale::favoris::{FavoriMontre, couleur_montree};
use crate::exterieur::{self, Programme};
use crate::liaison::Liaison;
use crate::liaison::actions::possibles::est_muette;
use crate::liaison::menus::favoris::{DEJA_LE_DERNIER, DEJA_LE_PREMIER, epingler};
use crate::reglages::cibles::retirer;
use crate::{pages, reglages};

const FAVORIS: &str = "titre.favoris";
const PAGES: &str = "titre.pages";
const HOTES: &str = "titre.hotes";
/// La ligne qui remet le dernier favori retiré.
pub(super) const RETIRE: &str = "retire";
const UN_FAVORI: &str = "favori.";
/// Entre le chemin et le rang d'un double : aucun chemin n'a ce signe.
const PARMI: char = '|';
const UNE_PAGE: &str = "page.";
const UN_HOTE: &str = "hote.";

const PAGES_TENUES: &str =
    "Un autre programme tient le fichier des pages : elles ne se changent pas encore.";

/// Ceux d'un favori : au bout de la liste, « Monter » ou « Descendre » reste à sa place, éteint.
fn gestes_d_un_favori(premier: bool, dernier: bool) -> ModelRc<GesteDeReglage> {
    let geste = |libelle: &str, picto: &str, refus: Option<&str>| GesteDeReglage {
        libelle: libelle.into(),
        picto: picto.into(),
        refus: refus.unwrap_or_default().into(),
    };
    let tous = [
        geste("Renommer", "pencil", None),
        geste("Monter", "arrow-up", premier.then_some(DEJA_LE_PREMIER)),
        geste(
            "Descendre",
            "arrow-down",
            dernier.then_some(DEJA_LE_DERNIER),
        ),
        geste("Retirer", "x", None),
    ];
    tous.as_slice().into()
}

pub(super) fn cle_de(vise: &FavoriVise) -> SharedString {
    let chemin = &vise.chemin;
    match vise.parmi {
        None => format!("{UN_FAVORI}{chemin}").into(),
        Some(rang) => format!("{UN_FAVORI}{chemin}{PARMI}{rang}").into(),
    }
}

/// Le favori que désigne cette clé ; `None` pour toute autre ligne.
pub(super) fn favori_de(cle: &str) -> Option<FavoriVise> {
    let ecrit = cle.strip_prefix(UN_FAVORI)?;
    let double = ecrit.rsplit_once(PARMI);
    let double = double.and_then(|(chemin, rang)| Some((chemin, rang.parse().ok()?)));
    Some(match double {
        Some((chemin, rang)) => FavoriVise {
            chemin: chemin.to_owned(),
            parmi: Some(rang),
        },
        None => ecrit.into(),
    })
}

/// La clé du favori de ce rang.
pub(super) fn cle_du_rang(rang: usize) -> Option<SharedString> {
    reglages::avec(|r| Some(cle_de(&FavoriVise::de(&r.favoris, rang)?)))
}

/// Met parmi les favoris, là où il était, la ligne de celui qu'on vient de retirer.
pub(super) fn offrir_de_remettre(lignes: &mut Vec<LigneDeReglage>, nom: &str, place: usize) {
    let titre = lignes.iter().position(|ligne| ligne.cle == FAVORIS);
    let libelle = format!("{} n'est plus dans les favoris", citer(nom));
    let ligne = LigneDeReglage {
        gestes: gestes(&[("Remettre", "")]),
        ..ligne(SorteDeLigne::Chemin, RETIRE, "", libelle)
    };
    let rang = titre.map_or(0, |titre| titre + 1 + place);
    lignes.insert(rang.min(lignes.len()), ligne);
}

pub(super) fn lignes(liaison: &Liaison) -> Vec<LigneDeReglage> {
    let mut lignes = Vec::new();
    des_favoris(&mut lignes);
    des_pages(&mut lignes);
    des_hotes(liaison, &mut lignes);
    lignes
}

fn des_favoris(lignes: &mut Vec<LigneDeReglage>) {
    lignes.push(LigneDeReglage {
        detail: "Renommer change le nom montré ici, jamais celui du dossier.".into(),
        gestes: gestes(&[("Ajouter un dossier…", "")]),
        ..titre(FAVORIS, "Favoris")
    });
    // D'après les réglages : la barre ne se refait qu'après un geste.
    let variable = |nom: &str| exterieur::avec(|e| e.variable(nom));
    let montres = reglages::avec(|r| FavoriMontre::tous(&r.favoris, &variable));
    if montres.is_empty() {
        lignes.push(propos(
            "propos.favoris",
            "Aucun favori. Le clic droit sur un dossier en épingle un aussi.",
        ));
    }
    let couleurs = |pages: Option<&Pages>| -> Vec<Option<Couleur>> {
        reglages::avec(|r| {
            let favoris = r.favoris.iter().zip(&montres);
            let couleurs = favoris.map(|(f, montre)| couleur_montree(f, montre, r, pages));
            couleurs.collect()
        })
    };
    let couleurs = pages::avec(|pages| couleurs(Some(pages))).unwrap_or_else(|_| couleurs(None));
    reglages::avec(|r| {
        let favoris = r.favoris.iter().zip(&montres).zip(couleurs).enumerate();
        lignes.extend(
            favoris.map(|(rang, ((favori, montre), couleur))| LigneDeReglage {
                couleur: couleur.map_or("", Couleur::nom).into(),
                chemin: chemin(&montre.chemin),
                gestes: gestes_d_un_favori(rang == 0, rang + 1 == montres.len()),
                ..ligne(
                    SorteDeLigne::Element,
                    &cle_de(&montre.vise),
                    picto_du_favori(&favori.picto),
                    favori.nom.as_str(),
                )
            }),
        );
    });
}

fn des_pages(lignes: &mut Vec<LigneDeReglage>) {
    let lues = pages::avec(|pages| {
        let vues = pages.toutes().iter().map(|page| LigneDeReglage {
            couleur: page.couleur.nom().into(),
            gestes: gestes(&[("Modifier…", "pencil")]),
            ..ligne(
                SorteDeLigne::Element,
                &format!("{UNE_PAGE}{}", page.id.texte()),
                page.picto.nom(),
                page.nom.as_str(),
            )
        });
        vues.collect::<Vec<_>>()
    });
    let titre = titre(PAGES, "Pages");
    match lues {
        Ok(vues) => {
            lignes.push(LigneDeReglage {
                gestes: gestes(&[("Nouvelle page…", "")]),
                ..titre
            });
            lignes.extend(vues);
        }
        Err(_) => lignes.extend([titre, propos("propos.pages", PAGES_TENUES)]),
    }
}

fn des_hotes(liaison: &Liaison, lignes: &mut Vec<LigneDeReglage>) {
    let hotes = liaison.barre.hotes();
    let titre = LigneDeReglage {
        detail: "Un serveur caché quitte la barre. Son adresse tapée marche toujours.".into(),
        ..titre(HOTES, "Serveurs et téléphone")
    };
    let Some(connus) = hotes.connus() else {
        return lignes.push(titre);
    };
    lignes.push(match hotes.fichier() {
        Some(_) => LigneDeReglage {
            gestes: gestes(&[("Ouvrir le fichier des serveurs", "")]),
            ..titre
        },
        None => titre,
    });
    let hote = |cle: &str, picto: &str, nom: &str, montre: bool| LigneDeReglage {
        etat: if montre { "Montré" } else { "Caché" }.into(),
        allume: montre,
        change: !montre,
        ..ligne(
            SorteDeLigne::Bascule,
            &format!("{UN_HOTE}{cle}"),
            picto,
            nom,
        )
    };
    reglages::avec(|r| {
        let montre = !r.hotes_caches.contains(LE_TELEPHONE);
        let telephone = signe_de_l_hote(None).picto;
        // Sans rien pour le joindre, il ne se montre nulle part ; caché, il doit pouvoir se remontrer.
        if hotes.telephone() || !montre {
            lignes.push(hote(LE_TELEPHONE, &telephone, TELEPHONE, montre));
        }
        lignes.extend(connus.iter().map(|serveur| {
            let montre = noms_caches(serveur, &r.hotes_caches).is_empty();
            let alias = serveur.alias.texte();
            LigneDeReglage {
                detail: autres_noms(serveur).into(),
                ..hote(alias, "server", alias, montre)
            }
        }));
        // Cachés, puis renommés ou ôtés du fichier : rien d'autre ne permettrait de les oublier.
        let connu = |nom: &str| {
            let siens =
                |s: &Serveur| s.alias.texte() == nom || s.autres.iter().any(|a| a.texte() == nom);
            nom == LE_TELEPHONE || connus.iter().any(siens)
        };
        let partis = r.hotes_caches.iter().filter(|nom| !connu(nom));
        lignes.extend(partis.map(|nom| LigneDeReglage {
            detail: "Il n'est plus dans ton fichier des serveurs.".into(),
            ..hote(nom, "server", nom, false)
        }));
    });
    if !hotes.telephone() {
        lignes.push(propos(
            "propos.telephone",
            "Un téléphone Android se montre une fois Android Studio installé, ou par la commande « winget install Google.PlatformTools ».",
        ));
    }
    let phrase = match hotes.fichier() {
        None => {
            "Récif montre les serveurs du fichier .ssh\\config de ton dossier personnel, qui n'existe pas."
        }
        Some(_) if connus.is_empty() => "Ton fichier des serveurs n'en nomme aucun.",
        Some(_) => return,
    };
    lignes.push(propos("propos.serveurs", phrase));
}

pub(super) fn agir(liaison: &mut Liaison, cle: &str, acte: Acte) -> Suite {
    match (cle, acte) {
        (FAVORIS, Acte::Faire(_)) => liaison.choisir_un_favori(),
        (PAGES, Acte::Faire(_)) => liaison.creer_une_page(Vec::new()),
        (HOTES, Acte::Faire(_)) => {
            if let Some(fichier) = liaison.barre.hotes().fichier() {
                liaison.lancer_programme(Programme::OuvrirTexte(fichier.to_owned()));
            }
        }
        (cle, acte) => {
            if let (Some(vise), Acte::Faire(geste)) = (favori_de(cle), acte) {
                return au_favori(vise, geste);
            } else if let (Some(id), Acte::Faire(_)) = (cle.strip_prefix(UNE_PAGE), acte) {
                if let Some(id) = page_de(id) {
                    liaison.modifier_la_page(id);
                }
            } else if let Some(hote) = cle.strip_prefix(UN_HOTE) {
                basculer(liaison, hote);
            }
        }
    }
    Suite::Rien
}

fn page_de(texte: &str) -> Option<IdPage> {
    let trouver = |pages: &Pages| {
        let page = pages.toutes().iter().find(|page| page.id.texte() == texte);
        page.map(|page| page.id.clone())
    };
    pages::avec(trouver).ok().flatten()
}

fn au_favori(vise: FavoriVise, geste: usize) -> Suite {
    let Some(rang) = reglages::avec(|r| vise.rang(&r.favoris)) else {
        return Suite::Rien;
    };
    let places = match geste {
        0 => return Suite::Nommer(reglages::avec(|r| r.favoris[rang].nom.clone())),
        1 => -1,
        2 => 1,
        _ => {
            let Some(retire) = retirer(vise) else {
                return Suite::Rien;
            };
            // Le suivant ; à défaut, celui d'avant ; sans plus aucun, de quoi le remettre.
            let voisin = cle_du_rang(rang).or_else(|| cle_du_rang(rang.checked_sub(1)?));
            return Suite::Retire(retire, voisin.unwrap_or_else(|| RETIRE.into()));
        }
    };
    let avancer = GesteDeFavori::Avancer(vise, places);
    reglages::changer(Changement::Favoris(avancer));
    // Un double a pu passer devant l'autre : la clé dit son nouveau rang.
    let cle = cle_du_rang(rang.saturating_add_signed(places));
    cle.map_or(Suite::Rien, Suite::Viser)
}

/// Le nom écrit pour ce favori ; vide, il garde le sien.
pub(super) fn nommer(cle: &str, nom: &str) {
    if let Some(vise) = favori_de(cle) {
        let geste = GesteDeFavori::Nommer(vise, nom.to_owned());
        reglages::changer(Changement::Favoris(geste));
    }
}

/// Cache cet hôte, ou le remontre : un serveur, sous tous ses noms.
fn basculer(liaison: &Liaison, hote: &str) {
    let connus = liaison.barre.hotes().connus().unwrap_or_default();
    let serveur = connus.iter().find(|s: &&Serveur| s.alias.texte() == hote);
    let caches = reglages::avec(|r| match serveur {
        Some(serveur) => noms_caches(serveur, &r.hotes_caches),
        None => (r.hotes_caches.get(hote).cloned().into_iter()).collect(),
    });
    if caches.is_empty() {
        reglages::changer(Changement::Hote(hote.to_owned(), true));
    } else {
        let remontrer = caches.into_iter().map(|nom| Changement::Hote(nom, false));
        reglages::changer_ensemble(remontrer);
    }
}

impl Liaison {
    /// « Ajouter un dossier… » : la boîte de Windows, puis le favori au bout de la liste.
    fn choisir_un_favori(&mut self) {
        let panneau = self.nav.panneau();
        let depart = panneau.dossier().filter(|_| !est_muette(Some(panneau)));
        let boite = Boite {
            quoi: AChoisir::Dossier,
            titre: "Choisir un dossier à épingler".into(),
            depart: depart.map(ToOwned::to_owned),
        };
        self.choisir_dans(boite, |liaison, dossier| {
            if !epingler(&dossier) {
                liaison.dire("Récif ne sait pas écrire le nom de ce dossier.".to_owned());
            }
        });
    }
}
