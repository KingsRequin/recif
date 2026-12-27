//! Ce qu'Everything 1.4 répond, pour la part de sa syntaxe que Récif écrit, tel que relevé sur le vrai
//! (R1020 à R1023) : les essais y lancent les requêtes au lieu de les relire.

use std::iter::Peekable;
use std::str::Chars;

use unicode_normalization::UnicodeNormalization;

use crate::entree::attr;

pub struct Element {
    /// Son chemin entier, sans « \ » à la fin.
    pub chemin: String,
    pub est_dossier: bool,
    pub attributs: u32,
}

impl Element {
    pub fn nom(&self) -> &str {
        self.chemin.rsplit('\\').next().unwrap()
    }
}

/// Everything rend-il `element` à cette requête ? Une requête mal écrite fait échouer l'essai.
pub fn repond(requete: &str, element: &Element) -> bool {
    let mut lecteur = Lecteur {
        reste: requete.chars().peekable(),
        element,
    };
    let vrai = lecteur.tous();
    assert_eq!(lecteur.reste.next(), None, "reste de {requete}");
    vrai
}

struct Lecteur<'a> {
    reste: Peekable<Chars<'a>>,
    element: &'a Element,
}

impl Lecteur<'_> {
    /// `a b` : l'un et l'autre.
    fn tous(&mut self) -> bool {
        let mut vrai = self.un_des();
        while self.reste.next_if_eq(&' ').is_some() {
            vrai &= self.un_des();
        }
        vrai
    }

    /// `a|b` : l'un ou l'autre. Il lie plus fort que l'espace : `a|b c` veut `c`.
    fn un_des(&mut self) -> bool {
        let mut vrai = self.terme();
        while self.reste.next_if_eq(&'|').is_some() {
            vrai |= self.terme();
        }
        vrai
    }

    fn terme(&mut self) -> bool {
        match self.reste.peek() {
            Some('!') => {
                self.reste.next();
                !self.terme()
            }
            Some('<') => {
                self.reste.next();
                let vrai = self.tous();
                assert_eq!(self.reste.next(), Some('>'));
                vrai
            }
            _ => self.fonction(),
        }
    }

    fn jusqu_a(&mut self, fin: &[char]) -> String {
        let mut texte = String::new();
        while let Some(c) = self.reste.next_if(|c| !fin.contains(c)) {
            texte.push(c);
        }
        texte
    }

    fn fonction(&mut self) -> bool {
        let fonction = self.jusqu_a(&['"', ':', ' ', '|', '>']);
        if self.reste.next_if_eq(&':').is_none() {
            assert_eq!(fonction, "", "un mot hors des guillemets");
            return self.texte("");
        }
        let element = self.element;
        match fonction.as_str() {
            "folder" => element.est_dossier,
            "ext" => {
                let extensions = self.jusqu_a(&[' ', '|', '>']);
                let mut extensions = extensions.split(';');
                !element.est_dossier
                    && element
                        .nom()
                        .rsplit_once('.')
                        .is_some_and(|(_, e)| extensions.any(|voulue| voulue == e.to_lowercase()))
            }
            "attrib" => self.jusqu_a(&[' ', '|', '>']).chars().all(|c| {
                let bit = match c {
                    'h' => attr::CACHE,
                    's' => attr::SYSTEME,
                    _ => panic!("attribut {c}"),
                };
                element.attributs & bit != 0
            }),
            "diacritics" | "wfn" => self.texte(&fonction),
            "path" => {
                assert_eq!(self.jusqu_a(&[':']), "diacritics");
                self.reste.next();
                self.texte("path:diacritics")
            }
            _ => panic!("fonction {fonction}"),
        }
    }

    /// Un texte entre guillemets : `*` et `?` y sont des jokers, qui valent pour tout le nom ; avec un
    /// « \ », il se compare au chemin.
    fn texte(&mut self, fonction: &str) -> bool {
        assert_eq!(self.reste.next(), Some('"'));
        let voulu = self.jusqu_a(&['"']);
        assert_eq!(self.reste.next(), Some('"'));
        assert_ne!(voulu, "", "un texte vide trouve tout");
        let sujet = if voulu.contains('\\') || fonction.starts_with("path") {
            &self.element.chemin
        } else {
            self.element.nom()
        };
        let accents = fonction.ends_with("diacritics");
        let (sujet, texte) = (replier(sujet, accents), replier(&voulu, accents));
        if fonction == "wfn" || voulu.contains(['*', '?']) {
            joker(&texte, &sujet)
        } else {
            joker(&[&['*'][..], &texte, &['*']].concat(), &sujet)
        }
    }
}

/// Sans casse ; sans accents non plus, sauf `accents`. Chaque caractère reste un caractère : « œ » se
/// replie en « o » (« cœur » trouve « cour »), « æ » en « a », et « ß » pas du tout.
fn replier(texte: &str, accents: bool) -> Vec<char> {
    let sans_accent = |c: char| match c {
        _ if accents => c,
        'ø' | 'Ø' | 'œ' | 'Œ' => 'o',
        'æ' | 'Æ' => 'a',
        'ł' | 'Ł' => 'l',
        'đ' | 'Đ' => 'd',
        // Les marques qui changent la lettre restent (le dakuten de « ガ »).
        _ if !c.is_alphabetic() || ('\u{3040}'..='\u{30FF}').contains(&c) => c,
        _ => c.nfd().next().unwrap(),
    };
    let minuscule = |c: char| c.to_lowercase().next().unwrap();
    texte.chars().map(sans_accent).map(minuscule).collect()
}

fn joker(motif: &[char], texte: &[char]) -> bool {
    match motif.split_first() {
        None => texte.is_empty(),
        Some(('*', suite)) => (0..=texte.len()).any(|n| joker(suite, &texte[n..])),
        Some((m, suite)) => texte
            .split_first()
            .is_some_and(|(t, reste)| (*m == '?' || m == t) && joker(suite, reste)),
    }
}
