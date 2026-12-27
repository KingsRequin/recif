//! Le texte d'un bloc de Markdown, réécrit dans la forme que `StyledText` de Slint sait lire :
//! emphases, code en ligne, liens, retours à la ligne, et rien d'autre. Ce qui n'était pas du
//! balisage dans le fichier est échappé, pour ne pas le devenir.

/// Au-delà, le texte d'un bloc finit par « … » : un paragraphe se met en page d'un seul tenant.
pub(super) const OCTETS_MAX_DU_BLOC: usize = 8000;

/// Le caractère que `StyledText` réserve à ses propres remplacements.
const RESERVE: char = '\u{E541}';

/// Le blanc entre ce qui est écrit et la suite. Il ne s'écrit qu'avec elle : ni une fin de bloc ni
/// la fin d'une emphase n'en gardent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Blanc {
    Aucun,
    Espace,
    Retours(usize),
}

/// Une emphase ou un lien ouvert, écrit avec le premier mot qu'il contient : vide, il ne laisse
/// rien.
#[derive(Debug)]
struct Ouverture {
    genre: Marque,
    ecrite: bool,
}

#[derive(Debug)]
enum Marque {
    Emphase(&'static str),
    /// Une emphase dans un lien : `StyledText` donnerait l'adresse à elle seule.
    Muette,
    Lien(String),
}

/// Le texte en cours d'un bloc.
#[derive(Debug)]
pub(super) struct Ecriture {
    texte: String,
    /// Sans balisage ni échappement, pour une cellule de tableau.
    brute: bool,
    blanc: Blanc,
    ouvertes: Vec<Ouverture>,
    pleine: bool,
    /// Il y manque de ce qui a été écrit.
    coupee: bool,
}

impl Ecriture {
    pub(super) fn balisee() -> Self {
        Self::new(false)
    }

    pub(super) fn brute() -> Self {
        Self::new(true)
    }

    fn new(brute: bool) -> Self {
        Self {
            texte: String::new(),
            brute,
            blanc: Blanc::Aucun,
            ouvertes: Vec::new(),
            pleine: false,
            coupee: false,
        }
    }

    /// Vrai s'il y manque de ce qui a été écrit.
    pub(super) fn est_coupee(&self) -> bool {
        self.coupee
    }

    /// Le texte du bloc, ou `None` s'il ne montre rien.
    pub(super) fn finir(self) -> Option<String> {
        (!self.texte.is_empty()).then_some(self.texte)
    }

    /// Du texte, tel qu'il se lit.
    pub(super) fn texte(&mut self, texte: &str) {
        for c in texte.chars() {
            if self.deborde() {
                return;
            }
            if c.is_whitespace() || c.is_control() || c == RESERVE {
                self.espace();
                continue;
            }
            self.avant_un_mot();
            let actif = est_actif(c) || (self.en_tete_de_ligne() && ouvre_un_bloc(c));
            if !self.brute && actif {
                self.texte.push('\\');
            }
            self.texte.push(c);
        }
        // Un « ! » avant un lien en ferait une image.
        if !self.brute && self.blanc == Blanc::Aucun && self.texte.ends_with('!') {
            self.texte.insert(self.texte.len() - 1, '\\');
        }
    }

    /// Une espace, sauf en tête de ligne ou après une autre.
    pub(super) fn espace(&mut self) {
        if self.blanc == Blanc::Aucun {
            self.blanc = Blanc::Espace;
        }
    }

    /// Un vrai retour à la ligne.
    pub(super) fn retour(&mut self) {
        self.blanc = match self.blanc {
            _ if self.brute => Blanc::Espace,
            Blanc::Retours(n) => Blanc::Retours(n + 1),
            Blanc::Aucun | Blanc::Espace => Blanc::Retours(1),
        };
    }

    /// Écrit le blanc et les ouvertures qui attendaient un mot : le blanc d'abord, une emphase
    /// n'en veut pas après sa marque.
    fn avant_un_mot(&mut self) {
        let blanc = std::mem::replace(&mut self.blanc, Blanc::Aucun);
        if !self.texte.is_empty() {
            match blanc {
                Blanc::Aucun => {}
                Blanc::Espace => self.texte.push(' '),
                Blanc::Retours(n) => {
                    let place = OCTETS_MAX_DU_BLOC.saturating_sub(self.texte.len());
                    self.texte.push_str(&"\\\n".repeat(n.min(place / 2)));
                }
            }
        }
        for ouverte in self.ouvertes.iter_mut().filter(|o| !o.ecrite) {
            ouverte.ecrite = true;
            self.texte.push_str(match ouverte.genre {
                Marque::Emphase(marque) => marque,
                Marque::Muette => "",
                Marque::Lien(_) => "[",
            });
        }
    }

    /// Ouvre une emphase (`*`, `**`, `~~`).
    pub(super) fn ouvrir_une_emphase(&mut self, marque: &'static str) {
        let dans_un_lien = self
            .ouvertes
            .iter()
            .any(|o| matches!(o.genre, Marque::Lien(_)));
        self.ouvrir(if dans_un_lien {
            Marque::Muette
        } else {
            Marque::Emphase(marque)
        });
    }

    pub(super) fn ouvrir_un_lien(&mut self, adresse: String) {
        self.ouvrir(Marque::Lien(adresse));
    }

    fn ouvrir(&mut self, genre: Marque) {
        if !self.brute {
            self.ouvertes.push(Ouverture {
                genre,
                ecrite: false,
            });
        }
    }

    /// Ferme la dernière emphase ouverte, ou le dernier lien.
    pub(super) fn fermer(&mut self) {
        let Some(Ouverture {
            genre,
            ecrite: true,
        }) = self.ouvertes.pop()
        else {
            return;
        };
        match genre {
            Marque::Emphase(marque) => self.texte.push_str(marque),
            Marque::Muette => {}
            Marque::Lien(adresse) => {
                self.texte.push_str("](<");
                for c in adresse.chars().filter(|c| !c.is_control() && *c != RESERVE) {
                    if matches!(c, '\\' | '<' | '>' | '&') {
                        self.texte.push('\\');
                    }
                    self.texte.push(c);
                }
                self.texte.push_str(">)");
            }
        }
    }

    /// Du code en ligne.
    pub(super) fn code(&mut self, code: &str) {
        if self.brute {
            return self.texte(code);
        }
        if self.deborde() {
            return;
        }
        self.avant_un_mot();
        let place = OCTETS_MAX_DU_BLOC.saturating_sub(self.texte.len());
        self.coupee |= code.chars().nth(place).is_some();
        let code: String = code
            .chars()
            .map(|c| {
                if c.is_control() || c == RESERVE {
                    ' '
                } else {
                    c
                }
            })
            .take(place)
            .collect();
        // Une suite d'accents graves plus longue que toutes celles du code.
        let plus_longue = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
        let bord = "`".repeat(plus_longue + 1);
        let marge = if code.starts_with(['`', ' ']) || code.ends_with(['`', ' ']) {
            " "
        } else {
            ""
        };
        for morceau in [&bord, marge, &code, marge, &bord] {
            self.texte.push_str(morceau);
        }
    }

    /// Vrai une fois la place épuisée ; « … » s'y écrit une fois.
    fn deborde(&mut self) -> bool {
        if !self.pleine && self.texte.len() >= OCTETS_MAX_DU_BLOC {
            self.pleine = true;
            self.coupee = true;
            self.texte.push('…');
        }
        self.pleine
    }

    /// Vrai si rien ne précède sur la ligne, sauf un numéro (« 12 » avant « . »).
    fn en_tete_de_ligne(&self) -> bool {
        let ligne = self.texte.rsplit('\n').next().unwrap_or_default();
        ligne.len() <= 9 && ligne.bytes().all(|o| o.is_ascii_digit())
    }
}

/// Un caractère qui balise partout dans un texte.
fn est_actif(c: char) -> bool {
    matches!(
        c,
        '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '&' | '~'
    )
}

/// Un caractère qui ouvre un bloc en tête de ligne : titre, liste, règle.
fn ouvre_un_bloc(c: char) -> bool {
    matches!(c, '#' | '+' | '-' | '=' | '.' | ')')
}
