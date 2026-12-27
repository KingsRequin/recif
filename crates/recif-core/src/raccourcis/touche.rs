//! Une touche avec ce qui la modifie : comment elle s'écrit, se lit, et si un raccourci peut la prendre.

use std::iter;

/// Une touche du clavier qui n'écrit rien, hors F1 à F24.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nommee {
    Suppr,
    Inser,
    PagePrec,
    PageSuiv,
    Espace,
    Entree,
    Echap,
    Tab,
    RetourArriere,
    Origine,
    Fin,
    Gauche,
    Droite,
    Haut,
    Bas,
    Menu,
}

impl Nommee {
    pub const TOUTES: [(Self, &'static str); 16] = [
        (Self::Suppr, "Suppr"),
        (Self::Inser, "Inser"),
        (Self::PagePrec, "Page préc."),
        (Self::PageSuiv, "Page suiv."),
        (Self::Espace, "Espace"),
        (Self::Entree, "Entrée"),
        (Self::Echap, "Échap"),
        (Self::Tab, "Tab"),
        (Self::RetourArriere, "Retour arrière"),
        (Self::Origine, "Origine"),
        (Self::Fin, "Fin"),
        (Self::Gauche, "←"),
        (Self::Droite, "→"),
        (Self::Haut, "↑"),
        (Self::Bas, "↓"),
        (Self::Menu, "Menu"),
    ];

    fn nom(self) -> &'static str {
        let nommee = Self::TOUTES.iter().find(|(touche, _)| *touche == self);
        nommee.map_or("", |(_, nom)| nom)
    }
}

/// La touche elle-même. Se construit par [`Code::du_signe`], sinon une majuscule ne serait pas sa minuscule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// En minuscule, celle de la disposition en cours.
    Lettre(char),
    /// La touche de ce chiffre, quoi qu'elle écrive : « é » est sur celle du 2 en AZERTY (R814).
    Chiffre(u8),
    Signe(char),
    /// De 1 à 24.
    F(u8),
    Nommee(Nommee),
}

/// Les signes qui s'écrivent en toutes lettres : « + » sépare déjà, et « , » se voit mal.
const SIGNES: [(char, &str); 2] = [(',', "virgule"), ('+', "plus")];

impl Code {
    /// Le code du caractère `c` ; `None` pour une espace ou un code de contrôle.
    pub fn du_signe(c: char) -> Option<Self> {
        if let Some(chiffre) = c.to_digit(10) {
            return u8::try_from(chiffre).ok().map(Self::Chiffre);
        }
        if c.is_control() || c.is_whitespace() || ('\u{e000}'..='\u{f8ff}').contains(&c) {
            return None;
        }
        let minuscule = seul(c.to_lowercase()).unwrap_or(c);
        // Une lettre qui n'a pas de majuscule à elle (« ß ») se garde telle quelle.
        let aller_retour = seul(minuscule.to_uppercase()).and_then(|m| seul(m.to_lowercase()));
        Some(if c.is_alphabetic() && aller_retour == Some(minuscule) {
            Self::Lettre(minuscule)
        } else {
            Self::Signe(c)
        })
    }

    fn lire(texte: &str) -> Option<Self> {
        if let Some(c) = seul(texte.chars()) {
            // Les flèches s'écrivent aussi d'un seul signe.
            return match Nommee::TOUTES.iter().find(|(_, nom)| *nom == texte) {
                Some((nommee, _)) => Some(Self::Nommee(*nommee)),
                None => Self::du_signe(c),
            };
        }
        let ecrit = simplifie(texte);
        let numero = ecrit.strip_prefix('f').unwrap_or_default();
        if !numero.is_empty() && numero.bytes().all(|c| c.is_ascii_digit()) {
            let numero = numero.parse().ok();
            return numero.filter(|n| (1..=24).contains(n)).map(Self::F);
        }
        let nommee = (Nommee::TOUTES.iter()).find(|(_, nom)| simplifie(nom) == ecrit);
        let signe = SIGNES.iter().find(|(_, nom)| *nom == ecrit);
        nommee
            .map(|(nommee, _)| Self::Nommee(*nommee))
            .or(signe.map(|(signe, _)| Self::Signe(*signe)))
    }

    fn texte(self) -> String {
        match self {
            Self::Lettre(c) => c.to_uppercase().to_string(),
            Self::Chiffre(chiffre) => chiffre.to_string(),
            Self::Signe(c) => match SIGNES.iter().find(|(signe, _)| *signe == c) {
                Some((_, nom)) => (*nom).to_owned(),
                None => c.to_string(),
            },
            Self::F(numero) => format!("F{numero}"),
            Self::Nommee(nommee) => nommee.nom().to_owned(),
        }
    }
}

/// Le seul de la suite.
fn seul(mut suite: impl Iterator<Item = char>) -> Option<char> {
    suite.next().filter(|_| suite.next().is_none())
}

/// Un nom tapé à la main se passe de casse, d'accents, d'espaces et de point : « page prec » est « Page préc. ».
fn simplifie(texte: &str) -> String {
    let minuscules = texte.chars().flat_map(char::to_lowercase);
    let gardes = minuscules.filter(|c| !c.is_whitespace() && *c != '.');
    gardes
        .map(|c| match c {
            'é' | 'è' => 'e',
            c => c,
        })
        .collect()
}

/// Pourquoi une touche ne peut pas servir de raccourci (R2820).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refus {
    /// Elle a déjà un sens dans la liste, les champs ou les menus.
    Fixe,
    /// Une lettre, un chiffre ou un signe, sans Ctrl ni Alt : il s'écrit.
    SansCtrlNiAlt,
    /// Ctrl et Alt ensemble : pour Windows, c'est AltGr.
    AltGr,
    /// Windows s'en sert.
    DeWindows,
    /// Aucune touche du clavier en cours ne l'écrit, ou seulement avec AltGr (R2869).
    PasSurCeClavier,
}

/// Une touche, et Ctrl, Maj et Alt tenues ou non.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Touche {
    pub ctrl: bool,
    pub maj: bool,
    pub alt: bool,
    pub code: Code,
}

impl Touche {
    /// « Ctrl+Maj+T » ; `None` si cela ne dit aucune touche.
    pub fn lire(texte: &str) -> Option<Self> {
        let (mut ctrl, mut maj, mut alt) = (false, false, false);
        let mut reste = texte.trim();
        // « Ctrl++ » : le dernier signe est la touche.
        while let Some((avant, apres)) = reste.split_once('+').filter(|(_, a)| !a.is_empty()) {
            let tenue = match &*simplifie(avant) {
                "ctrl" => &mut ctrl,
                "maj" => &mut maj,
                "alt" => &mut alt,
                _ => return None,
            };
            if std::mem::replace(tenue, true) {
                return None;
            }
            reste = apres.trim_start();
        }
        let code = Code::lire(reste)?;
        Some(Self {
            ctrl,
            maj,
            alt,
            code,
        })
    }

    /// Plusieurs, séparées par des virgules ; `None` si l'une ne dit aucune touche. Après un « + » qui n'est pas lui-même la
    /// touche, la virgule l'est : « Ctrl+,, F3 » et « Ctrl++, F3 » en disent deux.
    pub fn lire_toutes(texte: &str) -> Option<Vec<Self>> {
        let mut touches = Vec::new();
        let mut debut = 0;
        for (ici, _) in texte.match_indices(',') {
            let avant = texte[debut..ici].trim();
            match Self::lire(avant) {
                Some(touche) => {
                    touches.push(touche);
                    debut = ici + 1;
                }
                None if avant.ends_with('+') => {}
                None => return None,
            }
        }
        touches.push(Self::lire(&texte[debut..])?);
        Some(touches)
    }

    /// Ces touches, telles que [`Self::lire_toutes`] les relit.
    pub fn ecrire_toutes(touches: &[Self]) -> String {
        let textes: Vec<_> = touches.iter().map(Self::texte).collect();
        textes.join(", ")
    }

    /// Vrai si c'est `autre`, avec Maj en plus.
    pub fn varie(&self, autre: &Self) -> bool {
        self.maj
            && !autre.maj
            && Self {
                maj: false,
                ..*self
            } == *autre
    }

    pub fn texte(&self) -> String {
        let tenues = [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.maj, "Maj")];
        let tenues = tenues.into_iter().filter(|(tenue, _)| *tenue);
        let noms = tenues.map(|(_, nom)| nom.to_owned());
        let morceaux: Vec<String> = noms.chain(iter::once(self.code.texte())).collect();
        morceaux.join("+")
    }

    /// Vrai si un champ de texte s'en sert, en plus des touches fixes : elle y reste au texte.
    pub(super) fn edite_un_texte(&self) -> bool {
        match self.code {
            Code::Nommee(Nommee::Suppr) => !self.alt,
            // Rétablir ce qui vient d'être annulé.
            Code::Lettre('y') => self.ctrl && !self.maj && !self.alt,
            _ => false,
        }
    }

    pub(super) fn refus(&self) -> Option<Refus> {
        let Self { ctrl, maj, alt, .. } = *self;
        match self.code {
            Code::F(4) if alt => Some(Refus::DeWindows),
            Code::F(10) if maj && !ctrl && !alt => Some(Refus::DeWindows),
            Code::Nommee(Nommee::Espace) if alt => Some(Refus::DeWindows),
            Code::Nommee(Nommee::PagePrec | Nommee::PageSuiv) if !ctrl && !alt => Some(Refus::Fixe),
            Code::Nommee(Nommee::Suppr | Nommee::Inser | Nommee::PagePrec | Nommee::PageSuiv) => {
                None
            }
            Code::Nommee(_) => Some(Refus::Fixe),
            Code::Lettre('a' | 'c' | 'v' | 'x' | 'z') if ctrl && !maj && !alt => Some(Refus::Fixe),
            Code::Lettre(_) | Code::Chiffre(_) | Code::Signe(_) if !ctrl && !alt => {
                Some(Refus::SansCtrlNiAlt)
            }
            _ => None,
        }
        .or((ctrl && alt).then_some(Refus::AltGr))
    }
}
