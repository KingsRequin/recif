//! Ranger les fiches au clavier : une flèche les déplace d'un rang, ou d'une rangée.

/// Le sens d'une flèche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pas {
    Avant,
    Apres,
    RangeeAvant,
    RangeeApres,
}

impl Pas {
    /// Devant quel rang de la liste les fiches `choisies` (leurs rangs, du premier au dernier) passent
    /// ensemble ; `total` : à la fin. `None` : elles y sont déjà, ou il n'y a pas de rangée de ce côté.
    pub fn vers(self, choisies: &[usize], total: usize, colonnes: usize) -> Option<usize> {
        let (&premiere, &derniere) = (choisies.first()?, choisies.last()?);
        let colonnes = colonnes.max(1);
        let vers = match self {
            Self::Avant => premiere.saturating_sub(1),
            Self::Apres => derniere + 2,
            Self::RangeeAvant => premiere.checked_sub(colonnes)?,
            Self::RangeeApres => {
                let rangee = |rang: usize| rang / colonnes;
                if rangee(derniere) == rangee(total.checked_sub(1)?) {
                    return None;
                }
                derniere + colonnes + 1
            }
        };
        let vers = vers.min(total);
        let ensemble = derniere - premiere + 1 == choisies.len();
        let deja = ensemble && (premiere..=derniere + 1).contains(&vers);
        (!deja).then_some(vers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L'ordre de sept fiches, « abcdefg », après ce pas des fiches `choisies`, sur trois colonnes.
    fn apres(pas: Pas, choisies: &str) -> Option<String> {
        let rangs: Vec<usize> = (choisies.bytes()).map(|c| usize::from(c - b'a')).collect();
        let vers = pas.vers(&rangs, 7, 3)?;
        let reste = |de: usize, a: usize| {
            let lettres = ('a'..='g').skip(de).take(a - de);
            lettres
                .filter(|c| !choisies.contains(*c))
                .collect::<String>()
        };
        Some(reste(0, vers) + choisies + &reste(vers, 7))
    }

    #[test]
    fn une_fiche_avance_d_un_rang_ou_d_une_rangee() {
        let cas = [
            (Pas::Avant, "a", None),
            (Pas::Avant, "c", Some("acbdefg")),
            (Pas::Apres, "c", Some("abdcefg")),
            (Pas::Apres, "g", None),
            (Pas::RangeeAvant, "c", None),
            (Pas::RangeeAvant, "e", Some("aebcdfg")),
            (Pas::RangeeApres, "a", Some("bcdaefg")),
            // Une rangée plus courte : à la fin.
            (Pas::RangeeApres, "f", Some("abcdegf")),
            (Pas::RangeeApres, "g", None),
        ];
        for (pas, choisie, attendu) in cas {
            assert_eq!(apres(pas, choisie).as_deref(), attendu, "{pas:?} {choisie}");
        }
    }

    #[test]
    fn plusieurs_fiches_se_regroupent_et_avancent_ensemble() {
        let cas = [
            (Pas::Avant, "cd", Some("acdbefg")),
            (Pas::Avant, "ab", None),
            (Pas::Avant, "ac", Some("acbdefg")),
            (Pas::Apres, "ce", Some("abdfceg")),
            (Pas::Apres, "eg", Some("abcdfeg")),
            (Pas::RangeeApres, "bc", Some("adefbcg")),
            (Pas::RangeeAvant, "df", Some("dfabceg")),
        ];
        for (pas, choisies, attendu) in cas {
            assert_eq!(
                apres(pas, choisies).as_deref(),
                attendu,
                "{pas:?} {choisies}"
            );
        }
        assert_eq!(Pas::Avant.vers(&[], 7, 3), None);
        assert_eq!(Pas::RangeeApres.vers(&[0], 7, 0), Some(2));
    }
}
