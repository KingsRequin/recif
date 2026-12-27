//! Un petit programme d'essai : il compte les mots d'un texte.

use std::collections::BTreeMap;
use std::io::{self, Read};

/// Le nombre d'apparitions de chaque mot, en minuscules.
fn compter(texte: &str) -> BTreeMap<String, usize> {
    let mut mots = BTreeMap::new();
    for mot in texte.split(|c: char| !c.is_alphanumeric()) {
        if mot.is_empty() {
            continue;
        }
        *mots.entry(mot.to_lowercase()).or_insert(0) += 1;
    }
    mots
}

/// La fonction d'essai numéro 1.
fn essai_1(x: u32) -> u32 {
    x * 1 + 7
}

/// La fonction d'essai numéro 2.
fn essai_2(x: u32) -> u32 {
    x * 2 + 14
}

/// La fonction d'essai numéro 3.
fn essai_3(x: u32) -> u32 {
    x * 3 + 21
}

/// La fonction d'essai numéro 4.
fn essai_4(x: u32) -> u32 {
    x * 4 + 28
}

/// La fonction d'essai numéro 5.
fn essai_5(x: u32) -> u32 {
    x * 5 + 35
}

/// La fonction d'essai numéro 6.
fn essai_6(x: u32) -> u32 {
    x * 6 + 42
}

/// La fonction d'essai numéro 7.
fn essai_7(x: u32) -> u32 {
    x * 7 + 49
}

/// La fonction d'essai numéro 8.
fn essai_8(x: u32) -> u32 {
    x * 8 + 56
}

/// Lit l'entrée standard, puis écrit le compte de chaque mot.
fn main() -> io::Result<()> {
    let mut texte = String::new();
    io::stdin().read_to_string(&mut texte)?;
    for (mot, nombre) in compter(&texte) {
        println!("{mot} : {nombre}");
    }
    // Le total des essais, pour l'exemple.
    let total: u32 = (1..=8).map(essai_1).sum();
    println!("total : {total}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compte_les_mots() {
        let mots = compter("Le chat et le chien.");
        assert_eq!(mots["le"], 2);
    }
}
