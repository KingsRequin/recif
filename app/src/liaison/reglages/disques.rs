//! La rubrique « Disques » : le nom et la couleur de chacun (R2812). D'origine, aucun n'a de rôle : c'est Windows qui le
//! nomme (R3020). « Sans rôle » lui rend ce nom et garde la couleur choisie ; « d'origine » rend les deux.

use std::collections::BTreeSet;

use recif_core::disque::{couleur_de_la_famille, famille_du_disque, nom_du_disque};
use recif_core::pages::Couleur;
use recif_core::reglages::{Changement, Reglages};
use recif_sys::disques::Disque;
use recif_ui::{LigneDeReglage, SorteDeLigne, ValeurDeReglage};
use slint::ModelRc;

use super::lignes::{gestes, ligne, propos};
use super::{Acte, Suite};
use crate::liaison::Liaison;
use crate::reglages;

const PREFIXE: &str = "disque.";

const PROPOS: &str = "Ces noms et ces couleurs ne se voient que dans Récif : Windows garde le nom du disque. « Automatique » prend la couleur qui va avec le nom.";

const GESTES: [(&str, &str); 2] = [("Renommer", "pencil"), ("Sans rôle", "eraser")];

/// Le disque de cette ligne.
fn lettre_de(cle: &str) -> Option<char> {
    cle.strip_prefix(PREFIXE)?.chars().next()
}

/// « Automatique », puis les couleurs des pages.
fn couleurs() -> ModelRc<ValeurDeReglage> {
    let automatique = ValeurDeReglage {
        libelle: "Automatique".into(),
        ..ValeurDeReglage::default()
    };
    let choix = Couleur::TOUS.iter().map(|couleur| ValeurDeReglage {
        libelle: couleur.libelle().into(),
        couleur: couleur.nom().into(),
    });
    let valeurs: Vec<_> = std::iter::once(automatique).chain(choix).collect();
    valeurs.as_slice().into()
}

fn nom(reglages: &Reglages, lettre: char, present: Option<&Disque>) -> String {
    match (present, reglages.role_du_disque(lettre)) {
        (Some(d), role) => nom_du_disque(role, &d.nom, d.genre),
        (None, Some(role)) => role.to_owned(),
        (None, None) => "Disque".to_owned(),
    }
}

/// Les disques présents, et ceux que les réglages changent sans qu'ils soient là, par lettre.
pub(super) fn lignes(presents: &[Disque]) -> Vec<LigneDeReglage> {
    let couleurs = couleurs();
    reglages::avec(|r| {
        let regles = r.roles_disques.keys().chain(r.couleurs_disques.keys());
        let mut lettres: BTreeSet<char> = regles.copied().collect();
        lettres.extend(presents.iter().map(|d| d.lettre));
        let lignes = lettres.into_iter().map(|lettre| {
            let present = presents.iter().find(|d| d.lettre == lettre);
            let role = r.role_du_disque(lettre);
            let choisie = r.couleur_du_disque(lettre);
            let famille = famille_du_disque(role.unwrap_or_default(), choisie);
            let detail = match (present, role) {
                (None, _) => "Pas branché",
                (Some(d), _) if !d.joignable => "Ne répond pas",
                _ => "",
            };
            let rang = choisie.and_then(|c| Couleur::TOUS.iter().position(|t| *t == c));
            LigneDeReglage {
                couleur: couleur_de_la_famille(famille)
                    .map_or("", Couleur::nom)
                    .into(),
                detail: detail.into(),
                absent: present.is_none(),
                valeurs: couleurs.clone(),
                choisie: rang.map_or(0, |rang| rang as i32 + 1),
                gestes: gestes(&GESTES[..1 + usize::from(role.is_some())]),
                change: role.is_some() || choisie.is_some(),
                ..ligne(
                    SorteDeLigne::Element,
                    &format!("{PREFIXE}{lettre}"),
                    "hard-drive",
                    format!("{} ({lettre}:)", nom(r, lettre, present)),
                )
            }
        });
        std::iter::once(propos("propos", PROPOS))
            .chain(lignes)
            .collect()
    })
}

pub(super) fn agir(liaison: &mut Liaison, cle: &str, acte: Acte) -> Suite {
    let Some(lettre) = lettre_de(cle) else {
        return Suite::Rien;
    };
    match acte {
        Acte::Faire(0) => {
            let presents = liaison.barre.disques();
            let present = presents.iter().find(|d| d.lettre == lettre);
            return Suite::Nommer(reglages::avec(|r| nom(r, lettre, present)));
        }
        Acte::Faire(_) => reglages::changer(Changement::Role(lettre, None)),
        Acte::Prendre(0) => reglages::changer(Changement::CouleurDuDisque(lettre, None)),
        Acte::Prendre(rang) => {
            if let Some(couleur) = Couleur::TOUS.get(rang - 1) {
                reglages::changer(Changement::CouleurDuDisque(lettre, Some(*couleur)));
            }
        }
        Acte::Remettre => reglages::changer_ensemble([
            Changement::Role(lettre, None),
            Changement::CouleurDuDisque(lettre, None),
        ]),
        Acte::Choisir => {}
    }
    Suite::Rien
}

/// Le nom écrit devient son rôle. Vide, ou celui qui se montrait déjà, il ne change rien.
pub(super) fn nommer(liaison: &Liaison, cle: &str, voulu: &str) {
    let Some(lettre) = lettre_de(cle) else {
        return;
    };
    let presents = liaison.barre.disques();
    let present = presents.iter().find(|d| d.lettre == lettre);
    if voulu.is_empty() || reglages::avec(|r| nom(r, lettre, present)) == voulu {
        return;
    }
    reglages::changer(Changement::Role(lettre, Some(voulu.to_owned())));
}
