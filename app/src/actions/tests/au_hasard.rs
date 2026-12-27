//! Des suites d'opérations tirées au sort (graine fixe) sur de vrais fichiers factices : un contenu ne
//! disparaît que par une suppression réussie, demandée sur lui, jamais avant la fin d'un envoi demandé
//! plus tôt, ni après son échec ; ou parce qu'un « Remplacer » voulu a mis un autre fichier à sa place. Et
//! aucune opération ne vise un autre élément que celui choisi au moment du geste, tant qu'il existe.
//!
//! Chaque opération est tenue par l'essai, qui choisit laquelle agit et quand : rien ne dépend de la
//! vitesse de la machine, et une graine rejoue toujours la même suite.

mod partie;

use partie::{FICHIERS, Partie};

use super::*;

/// Un xorshift : le tirage ne dépend que de la graine.
struct Hasard(u64);

impl Hasard {
    fn sous(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn un<'a, T>(&mut self, liste: &'a [T]) -> &'a T {
        &liste[self.sous(liste.len())]
    }
}

/// Ce que les tirages ont vraiment produit : sans cela, l'essai ne prouverait rien.
#[derive(Debug, Default)]
struct Compte {
    supprimes: usize,
    remplaces: usize,
    renommages_suivis: usize,
    deplacements_suivis: usize,
    arretees_en_attente: usize,
    abandons: usize,
    ctrl_z: usize,
    collages: usize,
    lectures_ratees: usize,
    echecs: usize,
    noms_repris: usize,
}

#[test]
fn aucun_contenu_ne_disparait_sans_avoir_ete_supprime() {
    let mut compte = Compte::default();
    for graine in 1..=40 {
        let mut p = Partie::neuve(graine, &mut compte);
        for _ in 0..35 {
            p.tirer();
        }
        p.tout_finir();
        let restent = p.contenus();
        for i in 0..FICHIERS {
            let contenu = format!("contenu {i}");
            assert!(
                restent.contains(&contenu) || p.partis.contains(&contenu),
                "{contenu} perdu\n{}",
                p.recit()
            );
        }
    }
    let Compte {
        supprimes,
        remplaces,
        renommages_suivis,
        deplacements_suivis,
        arretees_en_attente,
        abandons,
        ctrl_z,
        collages,
        lectures_ratees,
        echecs,
        noms_repris,
    } = compte;
    for (quoi, nombre) in [
        ("suppressions", supprimes),
        ("remplacements", remplaces),
        ("renommages suivis", renommages_suivis),
        ("déplacements suivis", deplacements_suivis),
        ("arrêts en attente", arretees_en_attente),
        ("suppressions abandonnées", abandons),
        ("Ctrl+Z", ctrl_z),
        ("collages", collages),
        ("lectures ratées", lectures_ratees),
        ("échecs par verrou", echecs),
        ("noms repris en route", noms_repris),
    ] {
        println!("{quoi} : {nombre}");
        assert!(nombre >= 10, "{quoi} : {nombre} seulement");
    }
}

/// Les chemins que le geste a donnés, tels que l'opération les a reçus à son départ.
fn vises_par(demande: &Demande) -> Vec<PathBuf> {
    match demande {
        Demande::Copier { sources, dossier } | Demande::Deplacer { sources, dossier } => {
            sources.iter().chain([dossier]).cloned().collect()
        }
        Demande::Corbeille { cibles } | Demande::Supprimer { cibles } => cibles.clone(),
        Demande::Renommer { chemin, .. } => vec![chemin.clone()],
        Demande::RenommerEnLot { paires } => {
            paires.iter().map(|(avant, _)| avant.clone()).collect()
        }
        Demande::Compresser { sources, .. } => sources.clone(),
        Demande::Extraire { archive, dossier } => vec![archive.clone(), dossier.clone()],
        Demande::Creer { .. } | Demande::Distante(_) | Demande::Inverse(_) => Vec::new(),
    }
}

/// Où `demande` met ses éléments.
fn arrivees_de(demande: &Demande) -> Vec<PathBuf> {
    match demande {
        Demande::Copier { sources, dossier } | Demande::Deplacer { sources, dossier } => (sources
            .iter())
        .map(|s| dossier.join(s.file_name().unwrap()))
        .collect(),
        Demande::Renommer { chemin, nom } => vec![chemin.with_file_name(nom)],
        Demande::Inverse(Inverse::Deplacer(paires)) => {
            paires.iter().map(|(_, vers)| vers.clone()).collect()
        }
        Demande::Inverse(Inverse::Restaurer(elements)) => {
            elements.iter().map(|e| e.origine.clone()).collect()
        }
        _ => Vec::new(),
    }
}
