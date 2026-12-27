//! Le format des fichiers de Steam (KeyValues, `.vdf` et `.acf`) : des paires `clé valeur`, où la valeur est un
//! texte ou un bloc `{ … }` d'autres paires. Un texte est entre guillemets, avec ses échappements, ou nu ; `//`
//! ouvre un commentaire, et une condition `[$WIN32]` s'ignore.

use std::mem;

/// Plus d'imbrications que cela : ce n'est pas un fichier de Steam, qui en a moins de dix.
const PROFONDEUR_MAX: usize = 32;

/// Des paires, dans l'ordre du fichier ; une clé peut revenir.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Bloc(Vec<(String, Valeur)>);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Valeur {
    Texte(String),
    Bloc(Bloc),
}

impl Bloc {
    /// La valeur de la première clé de ce nom ; la casse ne compte pas, comme pour Steam.
    fn valeur(&self, cle: &str) -> Option<&Valeur> {
        let mut paires = self.0.iter();
        let (_, valeur) = paires.find(|(nom, _)| nom.eq_ignore_ascii_case(cle))?;
        Some(valeur)
    }

    /// Le premier bloc de ce nom, sorti de celui-ci.
    pub(super) fn prendre(self, cle: &str) -> Option<Bloc> {
        self.0.into_iter().find_map(|(nom, valeur)| match valeur {
            Valeur::Bloc(bloc) if nom.eq_ignore_ascii_case(cle) => Some(bloc),
            _ => None,
        })
    }

    pub(super) fn texte(&self, cle: &str) -> Option<&str> {
        match self.valeur(cle)? {
            Valeur::Texte(texte) => Some(texte),
            Valeur::Bloc(_) => None,
        }
    }

    pub(super) fn paires(&self) -> &[(String, Valeur)] {
        &self.0
    }
}

/// Le bloc du fichier entier ; `None` s'il est mal formé (guillemet ou accolade sans son pareil).
///
/// Les blocs ouverts sont dans une liste, pas dans des appels imbriqués : un fichier hostile ne déborde pas la pile.
pub(super) fn analyser(texte: &str) -> Option<Bloc> {
    let mut lecteur = Lecteur { reste: texte };
    let mut courant = Bloc::default();
    // La clé de chaque bloc ouvert, et le bloc qui le contient.
    let mut ouverts: Vec<(String, Bloc)> = Vec::new();
    let mut cle = None;
    while let Some(lexeme) = lecteur.suivant()? {
        match lexeme {
            Lexeme::Texte(texte) => match cle.take() {
                None => cle = Some(texte),
                Some(cle) => courant.0.push((cle, Valeur::Texte(texte))),
            },
            Lexeme::Ouvre => {
                if ouverts.len() == PROFONDEUR_MAX {
                    return None;
                }
                ouverts.push((cle.take()?, mem::take(&mut courant)));
            }
            Lexeme::Ferme => {
                if cle.is_some() {
                    return None;
                }
                let (cle, parent) = ouverts.pop()?;
                let bloc = mem::replace(&mut courant, parent);
                courant.0.push((cle, Valeur::Bloc(bloc)));
            }
        }
    }
    (cle.is_none() && ouverts.is_empty()).then_some(courant)
}

enum Lexeme {
    Texte(String),
    Ouvre,
    Ferme,
}

struct Lecteur<'a> {
    reste: &'a str,
}

impl Lecteur<'_> {
    /// Le lexème suivant, `Some(None)` à la fin du fichier ; `None` s'il est coupé en plein milieu.
    fn suivant(&mut self) -> Option<Option<Lexeme>> {
        loop {
            self.reste = self.reste.trim_start();
            let mut suite = self.reste.chars();
            let premier = suite.next();
            let lexeme = match premier {
                None => return Some(None),
                Some('{') => Lexeme::Ouvre,
                Some('}') => Lexeme::Ferme,
                Some('"') => {
                    self.reste = suite.as_str();
                    return self.entre_guillemets().map(Some);
                }
                Some(_) if self.reste.starts_with("//") => {
                    let fin = self.reste.find('\n').unwrap_or(self.reste.len());
                    self.reste = &self.reste[fin..];
                    continue;
                }
                Some(_) if self.reste.starts_with("[$") || self.reste.starts_with("[!") => {
                    self.reste = &self.reste[self.reste.find(']')? + 1..];
                    continue;
                }
                Some(_) => return Some(Some(self.mot_nu())),
            };
            self.reste = suite.as_str();
            return Some(Some(lexeme));
        }
    }

    /// Le texte jusqu'au guillemet qui ferme ; celui qui ouvre est déjà passé.
    fn entre_guillemets(&mut self) -> Option<Lexeme> {
        let mut texte = String::new();
        let mut suite = self.reste.chars();
        loop {
            match suite.next()? {
                '"' => break,
                '\\' => texte.push(match suite.next()? {
                    'n' => '\n',
                    't' => '\t',
                    autre => autre,
                }),
                autre => texte.push(autre),
            }
        }
        self.reste = suite.as_str();
        Some(Lexeme::Texte(texte))
    }

    fn mot_nu(&mut self) -> Lexeme {
        let fin = (self.reste).find(|c: char| c.is_whitespace() || matches!(c, '{' | '}' | '"'));
        let (mot, reste) = self.reste.split_at(fin.unwrap_or(self.reste.len()));
        self.reste = reste;
        Lexeme::Texte(mot.to_owned())
    }
}

#[cfg(test)]
mod tests;
