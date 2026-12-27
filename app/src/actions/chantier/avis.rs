//! Ce que le chantier dit de ses opérations : le libellé de leur ligne et l'avis de leur fin.

pub(super) mod distant;
pub(super) mod la_bas;

use std::path::{Path, PathBuf};

use recif_core::annulation::{Faite, Inverse, libelle};
use recif_core::chemin::memes_composants;
use recif_core::citation::citer;
use recif_core::distant::DemandeDistante;
use recif_core::format::{accorder, elements};
use recif_sys::operations::{Bilan, Demande};

use super::archives::dire;
use super::{GenreOperation, Nature, avis_des_disparus};
use crate::navigation::nom_du_dossier;

/// Pourquoi une suppression qui attendait ne se fait pas (R685).
pub(super) const PAS_TOUT_FAIT: &str =
    "Suppression abandonnée : l'opération d'avant n'a pas tout fait.";
pub(super) const DU_NOUVEAU: &str =
    "Suppression abandonnée : l'opération d'avant y a mis d'autres éléments.";
/// De même pour un envoi vers un hôte distant, qui y effacerait les anciens fichiers.
pub(super) const ENVOI_PAS_TOUT_FAIT: &str = "Rien n'a été copié : l'opération d'avant n'a pas tout fait, et cet envoi devait effacer des fichiers là-bas.";
pub(super) const ENVOI_DU_NOUVEAU: &str = "Rien n'a été copié : l'opération d'avant a changé là-bas les fichiers que cet envoi devait remplacer.";
pub(super) const PLUS_LA_MEME: &str =
    "Suppression abandonnée : un élément a changé ou disparu entre-temps.";

/// Pourquoi une autre opération qui attendait ne se fait pas.
pub(super) const NOM_REPRIS: &str =
    "Un autre élément a pris ce nom entre-temps : rien n'a été fait.";
pub(super) const ANCIEN_A_VERIFIER: &str =
    "Rien n'a été fait : vérifie d'abord là-bas le fichier que l'envoi d'avant remplaçait.";
pub(super) const TOUT_Y_EST: &str = "Rien n'a été copié : tout est déjà dans ce dossier.";

impl Nature {
    /// Le participe de « N éléments n'ont pas pu être … ».
    fn participe(&self, n: usize) -> String {
        let racine = match self {
            Nature::Corbeille => return "mis à la corbeille".to_owned(),
            Nature::Transfert {
                deplacement: false, ..
            } => "copié",
            Nature::Transfert {
                deplacement: true, ..
            } => "déplacé",
            Nature::Suppression { .. } => "supprimé",
            Nature::Renommage => "renommé",
            Nature::Creation => "créé",
            Nature::Restauration => "restauré",
            Nature::Archive {
                extraction: false, ..
            } => "compressé",
            Nature::Archive {
                extraction: true, ..
            } => "extrait",
            Nature::Inverse { .. } => "annulé",
        };
        format!("{racine}{}", accorder(n as u64, "", "s"))
    }
}

pub(super) fn nom_de(chemin: &Path) -> String {
    let nom = chemin.file_name();
    nom.map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// Ce que la ligne d'une opération en cours en dit : « Copie de 3 éléments ».
pub(super) fn libelle_en_cours(nature: &Nature, demande: &Demande) -> String {
    match (nature, demande) {
        (Nature::Inverse { a_annuler, .. }, _) => {
            format!("Annulation {}", libelle(&a_annuler.faite).apres_de())
        }
        (_, Demande::Copier { sources, .. }) => format!("Copie de {}", elements(sources.len())),
        (_, Demande::Deplacer { sources, .. }) => {
            format!("Déplacement de {}", elements(sources.len()))
        }
        (_, Demande::Corbeille { cibles }) => {
            format!("Mise à la corbeille de {}", elements(cibles.len()))
        }
        (_, Demande::Supprimer { cibles }) => format!("Suppression de {}", elements(cibles.len())),
        (_, Demande::Renommer { chemin, .. }) => format!("Renommage de {}", citer(&nom_de(chemin))),
        (_, Demande::RenommerEnLot { paires }) => {
            format!("Renommage de {}", elements(paires.len()))
        }
        (_, Demande::Compresser { sources, .. }) => {
            format!("Compression de {}", elements(sources.len()))
        }
        (_, Demande::Extraire { archive, .. }) => {
            format!("Extraction de {}", citer(&nom_de(archive)))
        }
        (_, Demande::Creer { nom: cree, .. }) => {
            format!("Création de {}", citer(&cree.to_string_lossy()))
        }
        (_, Demande::Distante(demande)) => {
            let geste = match demande {
                DemandeDistante::Rapporter { .. } | DemandeDistante::Envoyer { .. } => "Copie",
                DemandeDistante::Creer { nom, .. } => {
                    return format!("Création de {}", citer(&nom.affiche()));
                }
                DemandeDistante::Renommer { nom, .. } => {
                    return format!("Renommage de {}", citer(&nom.affiche()));
                }
                DemandeDistante::Deplacer { .. } => "Déplacement",
                DemandeDistante::Supprimer { .. } => "Suppression",
            };
            format!("{geste} de {}", elements(demande.nombre()))
        }
        (_, Demande::Inverse(Inverse::Restaurer(jetes))) => {
            format!("Restauration de {}", elements(jetes.len()))
        }
        (_, Demande::Inverse(_)) => "Annulation".to_owned(),
    }
}

/// L'avis de la fin d'un envoi vers `dossier`, selon le dossier où il se lit.
#[derive(Clone, Debug, PartialEq)]
pub struct AvisDArrivee {
    dossier: PathBuf,
    ici: String,
    ailleurs: String,
}

impl AvisDArrivee {
    pub(super) fn de(
        nature: &Nature,
        genre: GenreOperation,
        fin: &Fin,
        dossier: PathBuf,
    ) -> Option<Self> {
        let nom = nom_du_dossier(&dossier);
        Some(Self {
            ici: avis_de_fin(nature, genre, fin, None)?,
            ailleurs: avis_de_fin(nature, genre, fin, Some(&nom))?,
            dossier,
        })
    }

    pub fn dossier(&self) -> &Path {
        &self.dossier
    }

    /// Lu dans `dossier` : « 1 élément copié ici. » là où il est arrivé, « 1 élément copié dans
    /// « Photos ». » ailleurs.
    pub fn lu_dans(self, dossier: Option<&Path>) -> String {
        if dossier.is_some_and(|dossier| memes_composants(&self.dossier, dossier)) {
            self.ici
        } else {
            self.ailleurs
        }
    }
}

/// La fin d'une opération, telle que son avis la dit.
#[derive(Clone, Copy)]
pub(super) struct Fin<'a> {
    pub bilan: &'a Bilan,
    /// Combien d'éléments déplacés sont entièrement partis d'où ils étaient (`Faite::partis`).
    pub partis: usize,
    /// Cet inverse, qui n'a encore rien ramené, ne se retentera pas (`Retour::Abandon`).
    pub abandonne: bool,
    /// Ctrl+Z la défera, ou reprendra le reste de cet inverse : sinon, l'avis ne le promet pas (R1369).
    pub ctrl_z: bool,
    /// Elle a attendu son tour derrière une autre (`Operation::a_patiente`).
    pub a_patiente: bool,
    /// Combien d'éléments ont quitté sa demande avant son départ (`Operation::disparus`), ou n'existaient plus au geste.
    pub disparus: usize,
    /// Les archives de son geste qui ont raté jusqu'ici, elle comprise, et celles d'avant où il manque quelque chose.
    pub a_redire: Option<&'a str>,
}

/// Ce que dit un inverse qui ne se retentera pas.
pub(super) const ANNULATION_ABANDONNEE: &str = "Cette annulation est abandonnée.";

/// L'avis de la fin d'une opération : arrêtée, en échec (la première erreur), ou réussie ; et
/// toujours ce que Windows a effacé pour de bon. `None` quand il n'y a rien à dire (un
/// renommage ou une création réussis se voient). `ailleurs` : le dossier où un envoi est arrivé, si
/// l'avis se lit dans un autre.
pub(super) fn avis_de_fin(
    nature: &Nature,
    genre: GenreOperation,
    fin: &Fin,
    ailleurs: Option<&str>,
) -> Option<String> {
    let bilan = fin.bilan;
    let mut phrases = Vec::new();
    if let (Nature::Transfert { .. }, Some(distant)) = (nature, &bilan.distant) {
        phrases.push(distant::dire(bilan, distant, ailleurs));
    } else if bilan.annulee {
        phrases.push(arret(nature, genre, fin));
    } else if let Some(phrase) = sources_reprises(nature, fin) {
        phrases.push(phrase);
        phrases.extend(deja_la(nature, bilan.deja_la, ailleurs));
    } else if matches!(nature, Nature::Archive { .. }) && !bilan.erreurs.is_empty() {
        // `echecs` la nomme.
    } else if let Some(phrase) = lot_retenu(nature, bilan) {
        phrases.push(phrase);
    } else if let Some(premiere) = bilan.erreurs.first() {
        let n = bilan.erreurs.len();
        phrases.push(format!(
            "{} {} pas pu être {} : {premiere}",
            elements(n),
            accorder(n as u64, "n'a", "n'ont"),
            nature.participe(n)
        ));
        phrases.extend(deja_la(nature, bilan.deja_la, ailleurs));
    } else {
        phrases.extend(reussite(nature, fin, ailleurs));
        if bilan.tus > 0 {
            phrases.push("Récif n'a pas pu tout vérifier.".to_owned());
        }
    }
    phrases.extend(restes_modifies(&bilan.modifies));
    if fin.abandonne {
        phrases.push(ANNULATION_ABANDONNEE.to_owned());
    }
    phrases.extend(liens_delaisses(
        bilan.liens_non_copies,
        ["n'a pas été copié", "n'ont pas été copiés"],
    ));
    phrases.extend(liens_delaisses(
        bilan.liens_perdus,
        ["a été perdu", "ont été perdus"],
    ));
    phrases.extend(anciens_perdus(&bilan.perdus));
    phrases.extend(noms_provisoires(nature, &bilan.provisoires));
    let effaces = bilan.effaces.len();
    // D'une copie d'ailleurs, ce sont les anciens : `distant` les dit.
    if effaces > 0 && bilan.distant.is_none() {
        phrases.push(format!(
            "{} définitivement : Windows ne pouvait pas {} mettre à la corbeille.",
            elements_participe(effaces, "supprimé"),
            accorder(effaces as u64, "le", "les")
        ));
    }
    phrases.extend(fin.a_redire.map(str::to_owned));
    phrases.extend(avis_des_disparus(fin.disparus));
    (!phrases.is_empty()).then(|| phrases.join(" "))
}

/// « 3 liens vers d'autres dossiers n'ont pas été copiés. »
fn liens_delaisses(n: usize, [un, plusieurs]: [&str; 2]) -> Option<String> {
    match n {
        0 => None,
        1 => Some(format!("1 lien vers un autre dossier {un}.")),
        _ => Some(format!("{n} liens vers d'autres dossiers {plusieurs}.")),
    }
}

/// Un renommage en lot que ses refus ont retenu tout entier : le nombre de refus ferait croire que les autres sont faits.
fn lot_retenu(nature: &Nature, bilan: &Bilan) -> Option<String> {
    let retenu = matches!(nature, Nature::Renommage) && !bilan.avance && bilan.restes.len() > 1;
    let premiere = bilan.erreurs.first().filter(|_| retenu)?;
    Some(format!("Rien n'a été renommé : {premiere}"))
}

/// Une opération arrêtée. Une restauration ou un effacement disent combien sont faits, et combien restent.
fn arret(nature: &Nature, genre: GenreOperation, fin: &Fin) -> String {
    let restes = fin.bilan.restes.len();
    match nature {
        Nature::Restauration => {
            let restaures = match fin.partis {
                0 => "rien n'a été restauré".to_owned(),
                partis => elements_participe(partis, "restauré"),
            };
            format!("Restauration arrêtée : {restaures}, {restes} encore à la corbeille.")
        }
        Nature::Suppression { .. } if !fin.bilan.avance => {
            "Suppression arrêtée : rien n'a été supprimé.".to_owned()
        }
        Nature::Suppression { nombre } => {
            let partis = elements_participe(nombre.saturating_sub(restes), "supprimé");
            format!("Suppression arrêtée : {partis} définitivement, {restes} encore là.")
        }
        Nature::Renommage => "Renommage arrêté.".to_owned(),
        Nature::Archive { extraction, .. } => match extraction {
            true => "Extraction arrêtée.",
            false => "Compression arrêtée.",
        }
        .to_owned(),
        _ => match genre {
            GenreOperation::Copie => "Copie arrêtée.",
            GenreOperation::Deplacement => "Déplacement arrêté.",
            GenreOperation::Suppression => "Suppression arrêtée.",
        }
        .to_owned(),
    }
}

/// Ce qu'un Ctrl+Z laisse en place : le jeter ferait perdre ce que l'utilisateur y a fait.
fn restes_modifies(modifies: &[PathBuf]) -> Option<String> {
    match modifies {
        [] => None,
        [seul] => Some(format!(
            "{} a changé depuis : il reste là.",
            citer(&nom_de(seul))
        )),
        plusieurs => Some(format!(
            "{} ont changé depuis : ils restent là.",
            elements(plusieurs.len())
        )),
    }
}

/// Les fichiers qu'un « Remplacer » arrêté ou raté a fait disparaître : il ne reste ni l'ancien, ni le
/// nouveau.
fn anciens_perdus(perdus: &[PathBuf]) -> Option<String> {
    match perdus {
        [] => None,
        [ancien] => Some(format!(
            "L'ancien {}, en cours de remplacement, n'est plus là.",
            citer(&nom_de(ancien))
        )),
        plusieurs => Some(format!(
            "{} anciens fichiers, en cours de remplacement, ne sont plus là.",
            plusieurs.len()
        )),
    }
}

/// Les éléments qu'un renommage en lot a dû laisser entre leurs deux noms : sans leur nom d'aujourd'hui,
/// l'utilisateur ne les retrouverait pas. Défait, chacun est dit sous le nom que Ctrl+Z voulait lui rendre.
fn noms_provisoires(nature: &Nature, provisoires: &[(PathBuf, PathBuf)]) -> Option<String> {
    let faites = match nature {
        Nature::Inverse { a_annuler, .. } => match &a_annuler.faite {
            Faite::RenommageEnLot { paires } => &paires[..],
            _ => &[],
        },
        _ => &[],
    };
    let connu = |pris: &Path| {
        let faite = faites
            .iter()
            .find(|(_, apres)| memes_composants(apres, pris));
        faite.map_or(pris, |(avant, _)| avant).to_owned()
    };
    let cites = provisoires.iter().take(CITES);
    let cites: Vec<_> = cites
        .map(|(pris, ici)| (connu(pris), ici.clone()))
        .collect();
    let autres = ["a aussi un nom provisoire", "ont aussi un nom provisoire"];
    noms_changes(&cites, provisoires.len(), "s'appelle maintenant", autres)
        .map(|phrase| format!("{phrase}."))
}

/// Au-delà, les éléments se comptent.
pub(super) const CITES: usize = 3;

/// « a » `verbe` « b », pour les premières `paires` d'un total de `nombre` ; `autres` : ce que font les suivants, un
/// ou plusieurs.
pub fn noms_changes(
    paires: &[(PathBuf, PathBuf)],
    nombre: usize,
    verbe: &str,
    autres: [&str; 2],
) -> Option<String> {
    let dire = |(origine, ici): &(PathBuf, PathBuf)| {
        let [origine, ici] = [origine, ici].map(|chemin| citer(&nom_de(chemin)));
        format!("{origine} {verbe} {ici}")
    };
    let cites: Vec<String> = paires.iter().take(CITES).map(dire).collect();
    let suite = match nombre - cites.len() {
        0 => String::new(),
        1 => format!(", et 1 autre {}", autres[0]),
        n => format!(", et {n} autres {}", autres[1]),
    };
    (!cites.is_empty()).then(|| format!("{}{suite}", cites.join(", ")))
}

/// L'échec d'un dépôt dont des sources n'existaient plus : une source qui n'attend pas les a reprises.
/// Choisi dans le menu du bouton droit, elle l'a fait au retour du glisser, avant le choix (R217) ; le
/// glisser du bouton gauche, lui, copie pendant qu'elles existent, sauf s'il a dû attendre son tour (R934).
/// Rien n'est perdu.
fn sources_reprises(nature: &Nature, fin: &Fin) -> Option<String> {
    let Nature::Transfert {
        colles: None,
        apres_le_glisse,
        d_ailleurs,
        ..
    } = nature
    else {
        return None;
    };
    let (quand, comment) = if *apres_le_glisse {
        (
            "à la fin du glisser",
            "Refaites le glisser du bouton gauche.",
        )
    } else if *d_ailleurs && fin.a_patiente {
        ("pendant l'attente", "Refaites le glisser.")
    } else {
        return None;
    };
    let n = fin.bilan.disparues.len();
    (n > 0).then(|| {
        format!(
            "{} {} pas pu être {} : la source {}a repris {quand}. {comment}",
            elements(n),
            accorder(n as u64, "n'a", "n'ont"),
            nature.participe(n),
            accorder(n as u64, "l'", "les "),
        )
    })
}

/// « ici », ou « dans « Photos » » lu ailleurs.
fn ou(ailleurs: Option<&str>) -> String {
    ailleurs.map_or_else(|| "ici".to_owned(), |nom| format!("dans {}", citer(nom)))
}

/// Ce que dit un envoi en échec des `n` éléments qui étaient déjà dans le dossier visé.
fn deja_la(nature: &Nature, n: usize, ailleurs: Option<&str>) -> Option<String> {
    (n > 0 && matches!(nature, Nature::Transfert { .. })).then(|| {
        let etaient = accorder(n as u64, "était", "étaient");
        format!("{} {etaient} déjà {}.", elements(n), ou(ailleurs))
    })
}

/// L'avis d'une opération réussie, s'il y a quelque chose à en dire.
fn reussite(nature: &Nature, fin: &Fin, ailleurs: Option<&str>) -> Option<String> {
    let &Fin {
        bilan,
        partis,
        abandonne,
        ctrl_z,
        ..
    } = fin;
    let ou = ou(ailleurs);
    match (nature, &bilan.faite) {
        (Nature::Transfert { .. }, Some(Faite::Copie { copies })) => Some(format!(
            "{} {ou}.",
            elements_participe(copies.len(), "copié")
        )),
        // Ce qui n'est pas entièrement parti a été ignoré dans une boîte de Windows : une erreur ou un
        // arrêt se dit autrement.
        (
            Nature::Transfert { .. },
            Some(Faite::Deplacement { paires } | Faite::Restauration { paires }),
        ) => {
            let en_partie = paires.len() - partis;
            let deplaces = |n| elements_participe(n, "déplacé");
            let deja_la = match (bilan.deja_la, ailleurs) {
                (0, _) => String::new(),
                (n, None) => format!(", {n} déjà ici"),
                (n, Some(_)) => {
                    format!(", {n} y {} déjà", accorder(n as u64, "était", "étaient"))
                }
            };
            Some(match (partis, en_partie) {
                (_, 0) => format!("{} {ou}{deja_la}.", deplaces(partis)),
                (0, _) if !bilan.avance => "Rien n'a été déplacé.".to_owned(),
                (0, _) => format!("{} en partie {ou}{deja_la}.", deplaces(en_partie)),
                _ => format!("{} {ou}, {en_partie} en partie{deja_la}.", deplaces(partis)),
            })
        }
        (Nature::Transfert { .. }, None)
            if bilan.deja_la > 0
                && bilan.crees.is_empty()
                && (bilan.sautes, bilan.tus) == (0, 0) =>
        {
            Some(format!("Ces éléments sont déjà {ou}."))
        }
        (Nature::Corbeille, Some(Faite::Corbeille { elements: mis })) => {
            let annuler = if ctrl_z { " Ctrl+Z pour annuler." } else { "" };
            Some(format!(
                "{} mis à la corbeille.{annuler}",
                elements(mis.len())
            ))
        }
        (Nature::Corbeille, None) if bilan.sautes > 0 && bilan.effaces.is_empty() => {
            Some("Rien n'a été mis à la corbeille.".to_owned())
        }
        // Une place occupée où l'utilisateur a choisi « Ignorer » : l'élément reste à la corbeille.
        (Nature::Restauration, _) => {
            let annuler = if ctrl_z { " Ctrl+Z pour annuler." } else { "" };
            Some(match (partis, bilan.restes.len()) {
                (0, _) => "Rien n'a été restauré.".to_owned(),
                (_, 0) => format!("{}.{annuler}", elements_participe(partis, "restauré")),
                (_, restes) => format!(
                    "{}, {restes} encore à la corbeille.{annuler}",
                    elements_participe(partis, "restauré")
                ),
            })
        }
        // Ce qui a été ignoré dans une boîte de Windows, ou dont elle n'a rien dit, est peut-être resté : le
        // disque l'a dit.
        (Nature::Suppression { nombre }, _) => {
            let restes = bilan.restes.len();
            let partis = elements_participe(nombre.saturating_sub(restes), "supprimé");
            Some(match restes {
                0 => format!("{partis} définitivement."),
                _ if restes < *nombre => format!("{partis} définitivement, {restes} encore là."),
                _ if bilan.avance => {
                    format!("Suppression incomplète : {} encore là.", elements(restes))
                }
                _ => "Rien n'a été supprimé.".to_owned(),
            })
        }
        (Nature::Archive { extraction, .. }, _) => bilan
            .archive
            .as_ref()
            .map(|archive| dire(*extraction, archive, ailleurs)),
        (Nature::Inverse { .. }, _) if !bilan.modifies.is_empty() && !bilan.avance => None,
        (Nature::Inverse { .. }, _) if abandonne => Some("Rien n'a été annulé.".to_owned()),
        (Nature::Inverse { .. }, _)
            if !(bilan.restes.is_empty() && bilan.provisoires.is_empty()) =>
        {
            let reprise = if ctrl_z {
                " : Ctrl+Z reprend le reste"
            } else {
                ""
            };
            Some(format!("Tout n'est pas annulé{reprise}."))
        }
        (Nature::Inverse { a_annuler, .. }, _) => {
            Some(format!("Annulé : {}.", libelle(&a_annuler.faite).defini()))
        }
        _ => None,
    }
}

/// « 1 élément copié », « 3 éléments copiés » (le participe s'accorde).
pub(super) fn elements_participe(n: usize, participe: &str) -> String {
    format!("{} {participe}{}", elements(n), accorder(n as u64, "", "s"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_liens_delaisses_se_disent() {
        let dit = |liens_non_copies, liens_perdus| {
            let bilan = Bilan {
                liens_non_copies,
                liens_perdus,
                ..Bilan::default()
            };
            let fin = Fin {
                bilan: &bilan,
                partis: 0,
                abandonne: false,
                ctrl_z: false,
                a_patiente: false,
                disparus: 0,
                a_redire: None,
            };
            avis_de_fin(&Nature::Creation, GenreOperation::Copie, &fin, None).unwrap_or_default()
        };
        assert_eq!(dit(0, 0), "");
        assert_eq!(dit(1, 0), "1 lien vers un autre dossier n'a pas été copié.");
        assert_eq!(
            dit(3, 0),
            "3 liens vers d'autres dossiers n'ont pas été copiés."
        );
        assert_eq!(dit(0, 1), "1 lien vers un autre dossier a été perdu.");
        assert_eq!(dit(0, 2), "2 liens vers d'autres dossiers ont été perdus.");
    }
}
