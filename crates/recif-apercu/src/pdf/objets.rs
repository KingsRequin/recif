//! La syntaxe des objets d'un PDF, réduite à ce que sa fiche demande (`fiche.rs`), et ses textes.

/// Les objets imbriqués.
const PROFONDEUR: usize = 16;

/// Un objet du format, réduit à ce qui sert ici.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Objet {
    Nombre(u64),
    Nom(Vec<u8>),
    Texte(Vec<u8>),
    Reference(u32),
    Tableau(Vec<Objet>),
    Dictionnaire(Vec<(Vec<u8>, Objet)>),
    Autre,
}

impl Objet {
    pub(super) fn valeur(&self, cle: &str) -> Option<&Objet> {
        match self {
            Objet::Dictionnaire(paires) => paires
                .iter()
                .find(|(nom, _)| nom == cle.as_bytes())
                .map(|(_, valeur)| valeur),
            _ => None,
        }
    }

    pub(super) fn nombre(&self, cle: &str) -> Option<u64> {
        match self.valeur(cle)? {
            &Objet::Nombre(n) => Some(n),
            _ => None,
        }
    }

    /// Les nombres du tableau `cle`.
    pub(super) fn nombres(&self, cle: &str) -> Option<Vec<u64>> {
        let Objet::Tableau(elements) = self.valeur(cle)? else {
            return None;
        };
        elements
            .iter()
            .map(|e| match e {
                &Objet::Nombre(n) => Some(n),
                _ => None,
            })
            .collect()
    }
}

pub(super) fn est_blanc(octet: u8) -> bool {
    matches!(octet, 0 | b'\t' | b'\n' | 0x0C | b'\r' | b' ')
}

fn est_delimiteur(octet: u8) -> bool {
    est_blanc(octet) || b"()<>[]{}/%".contains(&octet)
}

/// La lecture des objets d'un morceau de fichier.
pub(super) struct Analyse<'a> {
    octets: &'a [u8],
    pub(super) i: usize,
}

impl<'a> Analyse<'a> {
    pub(super) fn new(octets: &'a [u8]) -> Self {
        Self { octets, i: 0 }
    }

    pub(super) fn reste(&self) -> &'a [u8] {
        &self.octets[self.i..]
    }

    pub(super) fn passer_les_blancs(&mut self) {
        while let Some(&octet) = self.octets.get(self.i) {
            if octet == b'%' {
                let ligne = self.reste().iter().position(|o| matches!(o, b'\r' | b'\n'));
                self.i += ligne.unwrap_or(self.reste().len());
            } else if est_blanc(octet) {
                self.i += 1;
            } else {
                return;
            }
        }
    }

    /// Un mot : jusqu'au prochain blanc ou délimiteur.
    fn mot(&mut self) -> &'a [u8] {
        let reste = self.reste();
        let long = reste.iter().position(|&o| est_delimiteur(o));
        let mot = &reste[..long.unwrap_or(reste.len())];
        self.i += mot.len();
        mot
    }

    pub(super) fn entier(&mut self) -> Option<u64> {
        self.passer_les_blancs();
        std::str::from_utf8(self.mot()).ok()?.parse().ok()
    }

    /// « 12 0 obj », celui de l'objet `numero` s'il est donné.
    pub(super) fn entete(&mut self, numero: Option<u32>) -> Option<()> {
        let lu = self.entier()?;
        self.entier()?;
        self.passer_les_blancs();
        (self.mot() == b"obj" && numero.is_none_or(|n| u64::from(n) == lu)).then_some(())
    }

    pub(super) fn objet(&mut self, profondeur: usize) -> Option<Objet> {
        if profondeur > PROFONDEUR {
            return None;
        }
        self.passer_les_blancs();
        match self.reste() {
            [b'<', b'<', ..] => {
                self.i += 2;
                let mut paires = Vec::new();
                loop {
                    self.passer_les_blancs();
                    if self.reste().starts_with(b">>") {
                        self.i += 2;
                        return Some(Objet::Dictionnaire(paires));
                    }
                    let Objet::Nom(cle) = self.objet(profondeur + 1)? else {
                        return None;
                    };
                    paires.push((cle, self.objet(profondeur + 1)?));
                }
            }
            [b'[', ..] => {
                self.i += 1;
                let mut elements = Vec::new();
                loop {
                    self.passer_les_blancs();
                    if self.reste().starts_with(b"]") {
                        self.i += 1;
                        return Some(Objet::Tableau(elements));
                    }
                    elements.push(self.objet(profondeur + 1)?);
                }
            }
            [b'/', ..] => {
                self.i += 1;
                Some(Objet::Nom(self.mot().to_vec()))
            }
            [b'(', ..] => self.texte(),
            [b'<', ..] => self.hexadecimal(),
            _ => self.nombre_ou_mot(),
        }
    }

    fn nombre_ou_mot(&mut self) -> Option<Objet> {
        let mot = self.mot();
        if mot.is_empty() {
            return None;
        }
        let Some(nombre) = std::str::from_utf8(mot).ok().and_then(|m| m.parse().ok()) else {
            return Some(Objet::Autre);
        };
        // « 12 0 R » : un objet ailleurs.
        let apres = self.i;
        let genre = self.entier();
        self.passer_les_blancs();
        if genre.is_some() && self.mot() == b"R" {
            return u32::try_from(nombre).ok().map(Objet::Reference);
        }
        self.i = apres;
        Some(Objet::Nombre(nombre))
    }

    /// Un texte entre parenthèses, qui peut en contenir d'autres par paires.
    fn texte(&mut self) -> Option<Objet> {
        let mut texte = Vec::new();
        let mut ouvertes = 0;
        loop {
            let octet = *self.octets.get(self.i)?;
            self.i += 1;
            match octet {
                b'(' => {
                    ouvertes += 1;
                    if ouvertes == 1 {
                        continue;
                    }
                }
                b')' => {
                    ouvertes -= 1;
                    if ouvertes == 0 {
                        return Some(Objet::Texte(texte));
                    }
                }
                b'\\' => {
                    texte.extend(self.echappement()?);
                    continue;
                }
                _ => {}
            }
            texte.push(octet);
        }
    }

    /// Ce que vaut ce qui suit une barre oblique inverse ; rien pour une fin de ligne.
    fn echappement(&mut self) -> Option<Option<u8>> {
        let octet = *self.octets.get(self.i)?;
        self.i += 1;
        Some(match octet {
            b'n' => Some(b'\n'),
            b'r' => Some(b'\r'),
            b't' => Some(b'\t'),
            b'b' => Some(0x08),
            b'f' => Some(0x0C),
            b'\r' => {
                self.i += usize::from(self.reste().starts_with(b"\n"));
                None
            }
            b'\n' => None,
            b'0'..=b'7' => {
                let mut valeur = u32::from(octet - b'0');
                for _ in 0..2 {
                    let Some(&chiffre @ b'0'..=b'7') = self.octets.get(self.i) else {
                        break;
                    };
                    valeur = valeur * 8 + u32::from(chiffre - b'0');
                    self.i += 1;
                }
                Some(valeur as u8)
            }
            autre => Some(autre),
        })
    }

    fn hexadecimal(&mut self) -> Option<Objet> {
        let long = self.reste().iter().position(|&o| o == b'>')?;
        let mut chiffres = Vec::new();
        for &octet in &self.reste()[1..long] {
            if !est_blanc(octet) {
                chiffres.push(char::from(octet).to_digit(16)? as u8);
            }
        }
        self.i += long + 1;
        let octet = |paire: &[u8]| paire[0] << 4 | paire.get(1).copied().unwrap_or(0);
        Some(Objet::Texte(chiffres.chunks(2).map(octet).collect()))
    }
}

/// Les signes 0x80 à 0x9E du codage propre au format ; les autres sont ceux de Latin-1, sauf l'euro.
const SIGNES: &str = "•†‡…—–ƒ⁄‹›−‰„“”‘’‚™ﬁﬂŁŒŠŸŽıłœšž";

/// Un texte du format : UTF-16 ou UTF-8 s'il le dit, sinon son codage propre.
pub(super) fn en_texte(octets: &[u8]) -> String {
    let utf16 = |reste: &[u8], unite: fn([u8; 2]) -> u16| {
        let unites: Vec<u16> = reste.as_chunks().0.iter().map(|&u| unite(u)).collect();
        String::from_utf16_lossy(&unites)
    };
    match octets {
        [0xFE, 0xFF, reste @ ..] => utf16(reste, u16::from_be_bytes),
        [0xFF, 0xFE, reste @ ..] => utf16(reste, u16::from_le_bytes),
        [0xEF, 0xBB, 0xBF, reste @ ..] => String::from_utf8_lossy(reste).into_owned(),
        _ => octets
            .iter()
            .map(|&octet| match octet {
                0x80..=0x9E => SIGNES.chars().nth(usize::from(octet - 0x80)).unwrap_or('�'),
                0xA0 => '€',
                autre => char::from(autre),
            })
            .collect(),
    }
}
