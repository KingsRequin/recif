//! Le titre et l'auteur d'un PDF, lus dans son dictionnaire `Info` (R421) : Windows n'a pas de
//! gestionnaire de propriétés pour ce format, et `Windows.Data.Pdf` ne les donne pas.
//!
//! Seul le chemin qui y mène se lit : la fin du fichier, ses tables (en clair, ou compressées
//! depuis PDF 1.5), puis l'objet. Tout est borné, et le moindre doute rend une fiche vide ; un
//! document chiffré aussi, ses textes le sont.

use std::io::Read;

use flate2::read::ZlibDecoder;

use super::flux::Source;
use super::objets::{Analyse, Objet, en_texte, est_blanc};
use crate::programme::propre;

/// La fin du fichier, où se cherche « startxref ».
const FIN: u64 = 2048;
/// Un dictionnaire, ou un objet lu d'un coup.
const MORCEAU: usize = 16 << 10;
/// Un flux compressé (table ou paquet d'objets), sur le disque et ouvert.
const FLUX_AU_PLUS: usize = 8 << 20;
const OUVERT_AU_PLUS: u64 = 32 << 20;
/// Les tables qui se suivent (une par enregistrement du document).
const TABLES_AU_PLUS: usize = 64;
/// Les suites d'une table en clair, toutes tables comprises.
const SUITES_AU_PLUS: usize = 4096;

/// Le titre et l'auteur du PDF `source`.
pub(super) fn lire(source: &Source) -> (Option<String>, Option<String>) {
    chercher(source).unwrap_or_default()
}

/// Vrai si le PDF `source` se dit chiffré.
pub(super) fn est_chiffre(source: &Source) -> bool {
    Fichier::ouvrir(source).is_some_and(|fichier| fichier.chiffre)
}

fn chercher(source: &Source) -> Option<(Option<String>, Option<String>)> {
    let fichier = Fichier::ouvrir(source).filter(|fichier| !fichier.chiffre)?;
    let info = fichier.objet(fichier.info?)?;
    let texte = |cle: &str| {
        let texte = match info.valeur(cle)? {
            Objet::Texte(octets) => en_texte(octets),
            &Objet::Reference(numero) => match fichier.objet(numero)? {
                Objet::Texte(octets) => en_texte(&octets),
                _ => return None,
            },
            _ => return None,
        };
        propre(&texte)
    };
    Some((texte("Title"), texte("Author")))
}

/// Une table des objets : des lignes de 20 octets dans le fichier, ou un flux ouvert.
enum Table {
    Lignes {
        premier: u64,
        nombre: u64,
        place: u64,
    },
    Flux {
        largeurs: [usize; 3],
        /// Les suites d'objets : le premier, et combien.
        suites: Vec<(u64, u64)>,
        octets: Vec<u8>,
    },
}

/// Où est un objet : dans le fichier, ou dans un paquet d'objets, à ce rang.
enum Place {
    Fichier(u64),
    Paquet(u32, usize),
}

struct Fichier<'a> {
    source: &'a Source,
    /// La plus récente d'abord.
    tables: Vec<Table>,
    info: Option<u32>,
    chiffre: bool,
}

impl<'a> Fichier<'a> {
    fn ouvrir(source: &'a Source) -> Option<Self> {
        let mut fichier = Self {
            source,
            tables: Vec::new(),
            info: None,
            chiffre: false,
        };
        let fin = fichier.morceau(source.taille().saturating_sub(FIN), FIN as usize)?;
        let mot = b"startxref";
        let place = fin.windows(mot.len()).rposition(|m| m == mot)?;
        let mut suivantes = vec![Analyse::new(&fin[place + mot.len()..]).entier()?];
        let mut vues = Vec::new();
        while let Some(place) = suivantes.pop() {
            if vues.contains(&place) || vues.len() == TABLES_AU_PLUS {
                continue;
            }
            vues.push(place);
            let Some(fin) = fichier.lire_une_table(place) else {
                // Sans la plus récente, rien n'est sûr ; une ancienne ne retire rien à celles-ci.
                if vues.len() == 1 {
                    return None;
                }
                continue;
            };
            fichier.chiffre |= fin.valeur("Encrypt").is_some();
            if let (None, Some(&Objet::Reference(info))) = (fichier.info, fin.valeur("Info")) {
                fichier.info = Some(info);
            }
            suivantes.extend(fin.nombre("Prev"));
            // Un fichier lisible par les deux générations de lecteurs a aussi une table en flux.
            suivantes.extend(fin.nombre("XRefStm"));
        }
        Some(fichier)
    }

    /// `long` octets à `place`, moins à la fin du fichier.
    fn morceau(&self, place: u64, long: usize) -> Option<Vec<u8>> {
        let mut octets = vec![0; long];
        let lus = self.source.lire(place, &mut octets).ok()?;
        octets.truncate(lus);
        Some(octets)
    }

    /// Ajoute la table qui est à `place` ; rend le dictionnaire qui la termine.
    fn lire_une_table(&mut self, mut place: u64) -> Option<Objet> {
        let debut = self.morceau(place, 64)?;
        let blancs = debut.iter().take_while(|o| est_blanc(**o)).count();
        if !debut[blancs..].starts_with(b"xref") {
            let (dictionnaire, octets) = self.flux(place)?;
            let largeurs = dictionnaire.nombres("W")?;
            let largeurs: Vec<usize> = largeurs.iter().map(|&l| l as usize).collect();
            let largeurs: [usize; 3] = largeurs.try_into().ok()?;
            if largeurs.iter().any(|&l| l > 8) {
                return None;
            }
            let suites = match dictionnaire.nombres("Index") {
                Some(index) => index.as_chunks().0.iter().map(|&[a, b]| (a, b)).collect(),
                None => vec![(0, dictionnaire.nombre("Size")?)],
            };
            self.tables.push(Table::Flux {
                largeurs,
                suites,
                octets,
            });
            return Some(dictionnaire);
        }
        place += blancs as u64 + 4;
        // Chaque suite : « premier nombre », puis une ligne par objet.
        loop {
            let entete = self.morceau(place, 64)?;
            let mut analyse = Analyse::new(&entete);
            analyse.passer_les_blancs();
            if analyse.reste().starts_with(b"trailer") {
                let octets = self.morceau(place + analyse.i as u64 + 7, MORCEAU)?;
                return Analyse::new(&octets).objet(0);
            }
            if self.tables.len() == SUITES_AU_PLUS {
                return None;
            }
            let (premier, nombre) = (analyse.entier()?, analyse.entier()?);
            analyse.passer_les_blancs();
            let lignes = place + analyse.i as u64;
            self.tables.push(Table::Lignes {
                premier,
                nombre,
                place: lignes,
            });
            place = lignes.checked_add(nombre.checked_mul(20)?)?;
        }
    }

    fn place(&self, numero: u32) -> Option<Place> {
        let numero = u64::from(numero);
        self.tables.iter().find_map(|table| match table {
            Table::Lignes {
                premier,
                nombre,
                place,
            } => {
                let rang = numero.checked_sub(*premier).filter(|r| r < nombre)?;
                let ligne = self.morceau(place + rang * 20, 20)?;
                let place = Analyse::new(&ligne).entier()?;
                (ligne.get(17) == Some(&b'n')).then_some(Place::Fichier(place))
            }
            Table::Flux {
                largeurs,
                suites,
                octets,
            } => {
                let mut avant = 0;
                let rang = suites.iter().find_map(|&(premier, nombre)| {
                    let rang = numero.checked_sub(premier).filter(|&r| r < nombre);
                    let rang = rang.map(|r| u64::saturating_add(avant, r));
                    avant = u64::saturating_add(avant, nombre);
                    rang
                })?;
                let long: usize = largeurs.iter().sum();
                let debut = usize::try_from(rang).ok()?.checked_mul(long)?;
                let mut ligne = octets.get(debut..debut.checked_add(long)?)?;
                let [genre, deux, trois] = largeurs.map(|largeur| {
                    let (champ, reste) = ligne.split_at(largeur);
                    ligne = reste;
                    champ.iter().fold(0_u64, |n, &o| n << 8 | u64::from(o))
                });
                // Sans genre écrit, un objet du fichier.
                match if largeurs[0] == 0 { 1 } else { genre } {
                    1 => Some(Place::Fichier(deux)),
                    2 => Some(Place::Paquet(deux as u32, trois as usize)),
                    _ => None,
                }
            }
        })
    }

    /// L'objet `numero`, posé dans le fichier à `place`.
    fn objet_a(&self, place: u64, numero: u32) -> Option<Objet> {
        let octets = self.morceau(place, MORCEAU)?;
        let mut analyse = Analyse::new(&octets);
        analyse.entete(Some(numero))?;
        analyse.objet(0)
    }

    fn objet(&self, numero: u32) -> Option<Objet> {
        match self.place(numero)? {
            Place::Fichier(place) => self.objet_a(place, numero),
            Place::Paquet(paquet, rang) => {
                // Un paquet n'est jamais dans un autre.
                let Place::Fichier(place) = self.place(paquet)? else {
                    return None;
                };
                let (dictionnaire, octets) = self.flux(place)?;
                let mut index = Analyse::new(&octets);
                for _ in 0..rang.checked_mul(2)? {
                    index.entier()?;
                }
                if index.entier()? != u64::from(numero) {
                    return None;
                }
                let debut = dictionnaire.nombre("First")?.checked_add(index.entier()?)?;
                Analyse::new(octets.get(usize::try_from(debut).ok()?..)?).objet(0)
            }
        }
    }

    /// La longueur d'un flux : dans son dictionnaire, ou un nombre à part, posé dans le fichier.
    fn longueur(&self, dictionnaire: &Objet) -> Option<u64> {
        let longueur = match dictionnaire.valeur("Length")? {
            // Jamais dans un paquet : il a lui-même une longueur.
            &Objet::Reference(numero) => match self.place(numero)? {
                Place::Fichier(place) => self.objet_a(place, numero)?,
                Place::Paquet(..) => return None,
            },
            directe => directe.clone(),
        };
        match longueur {
            Objet::Nombre(longueur) => Some(longueur),
            _ => None,
        }
    }

    /// Le flux qui est à `place` : son dictionnaire et ses octets, ouverts.
    fn flux(&self, place: u64) -> Option<(Objet, Vec<u8>)> {
        let octets = self.morceau(place, MORCEAU)?;
        let mut analyse = Analyse::new(&octets);
        analyse.entete(None)?;
        let dictionnaire = analyse.objet(0)?;
        analyse.passer_les_blancs();
        let apres = analyse.reste().strip_prefix(b"stream")?;
        let fin_de_ligne = match apres {
            [b'\r', b'\n', ..] => 2,
            [b'\n', ..] => 1,
            _ => return None,
        };
        let debut = place + (octets.len() - apres.len() + fin_de_ligne) as u64;
        let long = usize::try_from(self.longueur(&dictionnaire)?).ok()?;
        if long > FLUX_AU_PLUS {
            return None;
        }
        let brut = self.morceau(debut, long)?;
        let ouvert = match dictionnaire.valeur("Filter") {
            None => brut,
            Some(filtre) if est_flate(filtre) => {
                let mut ouvert = Vec::new();
                ZlibDecoder::new(&*brut)
                    .take(OUVERT_AU_PLUS)
                    .read_to_end(&mut ouvert)
                    .ok()?;
                ouvert
            }
            Some(_) => return None,
        };
        let parametres = match dictionnaire.valeur("DecodeParms") {
            Some(Objet::Tableau(t)) => t.first(),
            autre => autre,
        };
        let ouvert = match parametres.and_then(|p| Some((p, p.nombre("Predictor")?))) {
            Some((p, 10..)) => sans_prediction(&ouvert, p.nombre("Columns").unwrap_or(1))?,
            Some((_, 2..)) => return None,
            _ => ouvert,
        };
        Some((dictionnaire, ouvert))
    }
}

fn est_flate(filtre: &Objet) -> bool {
    match filtre {
        Objet::Nom(nom) => nom == b"FlateDecode",
        Objet::Tableau(filtres) => matches!(&filtres[..], [seul] if est_flate(seul)),
        _ => false,
    }
}

/// Défait la prédiction de PNG de lignes de `colonnes` octets, chacune après son filtre ; les
/// tables n'emploient que « rien », « gauche » et « dessus ».
fn sans_prediction(octets: &[u8], colonnes: u64) -> Option<Vec<u8>> {
    let colonnes = usize::try_from(colonnes).ok().filter(|&c| c > 0)?;
    let mut sortie: Vec<u8> = Vec::with_capacity(octets.len());
    for ligne in octets.chunks_exact(colonnes.checked_add(1)?) {
        let debut = sortie.len();
        for (i, &octet) in ligne[1..].iter().enumerate() {
            let ajout = match ligne[0] {
                0 => 0,
                1 if i > 0 => sortie[debut + i - 1],
                2 if debut > 0 => sortie[debut + i - colonnes],
                1 | 2 => 0,
                _ => return None,
            };
            sortie.push(octet.wrapping_add(ajout));
        }
    }
    Some(sortie)
}
