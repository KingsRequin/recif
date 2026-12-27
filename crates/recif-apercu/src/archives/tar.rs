//! Un tar, nu ou compressé : il n'a pas de sommaire, ses en-têtes se suivent entre les fichiers.
//! Les en-têtes se lisent ici un à un plutôt que par `tar::Archive`, qui garderait en mémoire un
//! nom long de la taille qu'il annonce.

use std::io::{self, BufRead, BufReader, Read};
use std::time::SystemTime;

use flate2::bufread::GzDecoder;
use lzma_rust2::XzReader;
use recif_core::apercu::Jeton;
use ruzstd::decoding::errors::{FrameDecoderError, ReadFrameHeaderError};
use ruzstd::decoding::{BlockDecodingStrategy, FrameDecoder};
use tar::{EntryType, Header, PaxExtensions};

use super::dates::du_unix;
use super::extraire::{Arret, Entete, Genre, Puits, copier, jeter};
use super::flux::{Borne, Flux};
use super::noms::{Page, decoder};
use super::{ENTREES_MAX, EchecDExtraction, ListeArchive, MEMOIRE_MAX_KIO, Recolte};
use crate::Echec;
use crate::source::Source;

const BLOC: usize = 512;
/// Un nom long ou des attributs PAX, au plus.
const EXTENSION_MAX: u64 = 1 << 20;

/// Ce qui compresse un tar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Compression {
    Aucune,
    Gz,
    Xz,
    Zst,
}

impl Compression {
    fn format(self) -> &'static str {
        match self {
            Self::Aucune => "TAR",
            Self::Gz => "TAR.GZ",
            Self::Xz => "TAR.XZ",
            Self::Zst => "TAR.ZST",
        }
    }

    /// Le tar de `source`, qui décompresse `octets_max` octets au plus. `memoire_kio` ne borne que le xz : la fenêtre d'un gz tient
    /// dans 32 Kio, et celle d'un zst a la borne du paquet, 128 Mio, qui ne se règle pas ([`Trames`]).
    pub(super) fn ouvrir(
        self,
        source: Source,
        octets_max: u64,
        memoire_kio: u32,
        jeton: &Jeton,
    ) -> Box<dyn Flux> {
        let flux: Box<dyn Read> = match self {
            Self::Aucune => return Box::new(source),
            Self::Gz => Box::new(Membres::new(source)),
            Self::Xz => Box::new(XzReader::new_mem_limit(source, true, memoire_kio)),
            Self::Zst => Box::new(Trames::new(source)),
        };
        Box::new(Borne::new(flux, octets_max, jeton.clone()))
    }
}

pub(super) fn lister(
    source: Source,
    compression: Compression,
    octets_max: u64,
    jeton: &Jeton,
) -> Result<ListeArchive, Echec> {
    suivre(
        compression.ouvrir(source, octets_max, MEMOIRE_MAX_KIO, jeton),
        compression.format(),
    )
}

/// Pousse le contenu de `flux` dans `puits`.
pub(super) fn extraire(flux: impl Flux, puits: &mut dyn Puits) -> Result<(), EchecDExtraction> {
    let mut entetes = Entetes::new(flux);
    while let Some(mut entree) = entetes.suivante(&mut |octets| puits.jeter(octets))? {
        if entree.a_trous {
            return Err(EchecDExtraction::Methode("fichiers à trous".to_owned()));
        }
        puits.entree(&Entete {
            genre: entree.genre(),
            nom: entree.nom,
            modifie: entree.modifie,
        })?;
        if entree.taille.is_none() || entree.est_dossier {
            continue;
        }
        let mut contenu = Contenu {
            entetes: &mut entetes,
            reste: entree.rangee,
        };
        copier(&mut contenu, puits)?;
    }
    if !entetes.fin_vue {
        puits.fin_incertaine();
    }
    // Après la fin du tar : du remplissage, puis la somme du flux compressé, vérifiée à son bout.
    match jeter(&mut entetes.flux, puits) {
        // Tout ce que le tar annonçait est là ; ce qui devait suivre, peut-être pas.
        Err(Arret::Lecture(e)) if e.kind() == io::ErrorKind::UnexpectedEof => {
            puits.fin_incertaine();
        }
        lue => lue?,
    }
    Ok(())
}

/// Suit les en-têtes de `flux` jusqu'à la fin, ou jusqu'à [`ENTREES_MAX`] entrées.
fn suivre(flux: impl Flux, format: &'static str) -> Result<ListeArchive, Echec> {
    let mut entetes = Entetes::new(flux);
    let mut recolte = Recolte::default();
    loop {
        let entree = match entetes.suivante(&mut |_| Ok(())) {
            Ok(Some(entree)) => entree,
            Ok(None) => return Ok(recolte.finir(format, true)),
            Err(Arret::Lecture(e)) if e.kind() == io::ErrorKind::OutOfMemory => {
                return recolte.interrompre(format, Echec::TropGros);
            }
            Err(_) => return recolte.interrompre(format, Echec::Illisible),
        };
        if recolte.total >= ENTREES_MAX as u64 {
            return Ok(recolte.finir(format, false));
        }
        recolte.ajouter(&entree.nom, entree.est_dossier, entree.taille);
    }
}

struct EnTete {
    nom: String,
    est_dossier: bool,
    /// Pour un lien dur, le fichier dont il a le contenu.
    copie_de: Option<String>,
    /// La taille une fois extrait ; `None` pour ce qui n'est pas un fichier.
    taille: Option<u64>,
    /// Ce qui est rangé dans l'archive.
    rangee: u64,
    /// Seules ses parties pleines sont rangées.
    a_trous: bool,
    modifie: Option<SystemTime>,
}

impl EnTete {
    fn genre(&mut self) -> Genre {
        if self.est_dossier {
            Genre::Dossier
        } else if self.taille.is_some() {
            Genre::Fichier
        } else if let Some(de) = self.copie_de.take() {
            Genre::Copie { de }
        } else {
            Genre::Lien
        }
    }
}

/// Le contenu de l'entrée rendue en dernier. Coupé, il échoue au lieu de finir.
struct Contenu<'a, F> {
    entetes: &'a mut Entetes<F>,
    reste: u64,
}

impl<F: Flux> Read for Contenu<'_, F> {
    fn read(&mut self, sortie: &mut [u8]) -> io::Result<usize> {
        let place = (sortie.len()).min(usize::try_from(self.reste).unwrap_or(usize::MAX));
        if place == 0 {
            return Ok(0);
        }
        let lus = self.entetes.flux.read(&mut sortie[..place])?;
        if lus == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.reste -= lus as u64;
        self.entetes.a_passer -= lus as u64;
        Ok(lus)
    }
}

/// Les noms trop longs pour un en-tête, dans les blocs qui le précèdent.
#[derive(Default)]
struct NomsLongs {
    nom: Option<Vec<u8>>,
    cible: Option<Vec<u8>>,
}

struct Entetes<F> {
    flux: F,
    /// Le contenu de l'entrée rendue en dernier, sauté avant de lire la suivante : une entrée se
    /// montre même quand son contenu est coupé.
    a_passer: u64,
    /// La marque de fin, un bloc de zéros, est lue.
    fin_vue: bool,
}

/// Ce qui reçoit le nombre d'octets lus pour rien.
type Jeter<'a> = dyn FnMut(u64) -> Result<(), EchecDExtraction> + 'a;

impl<F: Flux> Entetes<F> {
    fn new(flux: F) -> Self {
        Self {
            flux,
            a_passer: 0,
            fin_vue: false,
        }
    }

    /// L'en-tête suivant ; ce qui se lit avant lui, et lui-même, passe par `jeter`.
    fn suivante(&mut self, jeter: &mut Jeter<'_>) -> Result<Option<EnTete>, Arret> {
        let mut longs = NomsLongs::default();
        let mut pax = Vec::new();
        loop {
            self.passer(jeter)?;
            let Some(bloc) = self.bloc()? else {
                return Ok(None);
            };
            jeter(BLOC as u64).map_err(Arret::Puits)?;
            // Un bloc de zéros finit l'archive.
            if bloc == [0; BLOC] {
                self.fin_vue = true;
                return Ok(None);
            }
            let entete = Header::from_byte_slice(&bloc);
            if !somme_juste(entete)? {
                return Err(Arret::Lecture(io::ErrorKind::InvalidData.into()));
            }
            let genre = entete.entry_type();
            let taille = entete.entry_size()?;
            match genre {
                EntryType::GNULongName => longs.nom = Some(self.extension(taille, jeter)?),
                EntryType::GNULongLink => longs.cible = Some(self.extension(taille, jeter)?),
                EntryType::XHeader => pax = self.extension(taille, jeter)?,
                // Des attributs communs, le nom d'un volume : pas une entrée.
                EntryType::XGlobalHeader => self.a_passer = blocs(taille),
                _ if genre.as_byte() == b'V' => self.a_passer = blocs(taille),
                _ => return Ok(Some(self.entree(entete, taille, longs, &pax, jeter)?)),
            }
        }
    }

    /// Saute le contenu de la dernière entrée, par morceaux : un flux compressé le décompresse.
    fn passer(&mut self, jeter: &mut Jeter<'_>) -> Result<(), Arret> {
        const MORCEAU: u64 = 1 << 20;
        while self.a_passer > 0 {
            let morceau = self.a_passer.min(MORCEAU);
            self.flux.avancer(morceau)?;
            self.a_passer -= morceau;
            jeter(morceau).map_err(Arret::Puits)?;
        }
        Ok(())
    }

    /// L'entrée de `entete`, d'après ses extensions.
    fn entree(
        &mut self,
        entete: &Header,
        taille: u64,
        longs: NomsLongs,
        pax: &[u8],
        jeter: &mut Jeter<'_>,
    ) -> Result<EnTete, Arret> {
        // Le dernier attribut du même nom l'emporte.
        let attribut = |cle: &[u8]| {
            let lus = PaxExtensions::new(pax).flatten();
            lus.filter(|a| a.key_bytes() == cle)
                .last()
                .map(|a| a.value_bytes())
        };
        let nombre = |cle: &[u8]| str::from_utf8(attribut(cle)?).ok()?.parse::<u64>().ok();

        // Ce qui est rangé dans l'archive ; un fichier à trous est plus grand une fois extrait.
        let rangee = nombre(b"size").unwrap_or(taille);
        let mut extraite = nombre(b"GNU.sparse.realsize")
            .or_else(|| nombre(b"GNU.sparse.size"))
            .unwrap_or(rangee);
        if let Some(gnu) = entete
            .as_gnu()
            .filter(|_| entete.entry_type().is_gnu_sparse())
        {
            extraite = gnu.real_size()?;
            // La suite de la carte des trous, un bloc à la fois, avant le contenu.
            let mut suite = gnu.is_extended();
            while suite {
                let bloc = self.bloc()?;
                let bloc = bloc.ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))?;
                jeter(BLOC as u64).map_err(Arret::Puits)?;
                suite = bloc[504] != 0;
            }
        }
        self.a_passer = blocs(rangee);
        let a_trous = entete.entry_type().is_gnu_sparse()
            || PaxExtensions::new(pax)
                .flatten()
                .any(|a| a.key_bytes().starts_with(b"GNU.sparse."));
        // Une date de PAX a une fraction.
        let secondes = attribut(b"mtime")
            .and_then(|date| str::from_utf8(date).ok()?.split('.').next()?.parse().ok())
            .or_else(|| entete.mtime().ok());

        let nom = match attribut(b"GNU.sparse.name").or_else(|| attribut(b"path")) {
            Some(nom) => nom.to_vec(),
            None => longs
                .nom
                .unwrap_or_else(|| entete.path_bytes().into_owned()),
        };
        let jusqu_au_zero = |nom: &[u8]| nom.split(|&o| o == 0).next().unwrap_or_default().to_vec();
        let nom = jusqu_au_zero(&nom);
        let genre = entete.entry_type();
        let copie_de = genre.is_hard_link().then(|| {
            let cible = attribut(b"linkpath").map(<[u8]>::to_vec).or(longs.cible);
            let cible = cible.or_else(|| entete.link_name_bytes().map(|c| c.into_owned()));
            decoder(&jusqu_au_zero(&cible.unwrap_or_default()), Page::Ansi)
        });
        let fichier = genre.is_file() || genre.is_contiguous() || genre.is_gnu_sparse();
        Ok(EnTete {
            nom: decoder(&nom, Page::Ansi),
            copie_de,
            // De vieux programmes ne marquent un dossier que par son nom.
            est_dossier: genre.is_dir() || fichier && nom.ends_with(b"/"),
            taille: fichier.then_some(extraite),
            rangee,
            a_trous,
            modifie: secondes.and_then(du_unix),
        })
    }

    /// Le bloc suivant, ou `None` à la fin du flux.
    fn bloc(&mut self) -> io::Result<Option<[u8; BLOC]>> {
        let mut bloc = [0; BLOC];
        let mut lus = 0;
        while lus < BLOC {
            match self.flux.read(&mut bloc[lus..])? {
                0 if lus == 0 => return Ok(None),
                0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                n => lus += n,
            }
        }
        Ok(Some(bloc))
    }

    /// Le contenu d'une extension de `taille` octets.
    fn extension(&mut self, taille: u64, jeter: &mut Jeter<'_>) -> Result<Vec<u8>, Arret> {
        if taille > EXTENSION_MAX {
            return Err(Arret::Lecture(io::ErrorKind::InvalidData.into()));
        }
        jeter(taille).map_err(Arret::Puits)?;
        let mut octets = vec![0; taille as usize];
        self.flux.read_exact(&mut octets)?;
        self.a_passer = blocs(taille) - taille;
        Ok(octets)
    }
}

/// `taille` arrondie à un nombre entier de blocs.
fn blocs(taille: u64) -> u64 {
    taille
        .checked_next_multiple_of(BLOC as u64)
        .unwrap_or(u64::MAX)
}

/// La signature d'un tar : la somme des octets de l'en-tête, sa propre place comptée en espaces.
/// De vieux programmes les comptaient signés.
fn somme_juste(entete: &Header) -> io::Result<bool> {
    let octets = entete.as_bytes().iter().enumerate();
    let octets = octets.map(|(i, &o)| if (148..156).contains(&i) { b' ' } else { o });
    let (positive, signee) = octets.fold((0_i64, 0_i64), |(p, s), o| {
        (p + i64::from(o), s + i64::from(o as i8))
    });
    let ecrite = i64::from(entete.cksum()?);
    Ok(ecrite == positive || ecrite == signee)
}

/// Un `.gz` entier : ses membres à la suite, et les zéros qui les suivent sautés, comme `gzip` (le remplissage d'une bande, d'une
/// copie par blocs).
struct Membres {
    /// `None` une fois le dernier membre lu.
    decodeur: Option<GzDecoder<BufReader<Source>>>,
    /// Le premier est lu.
    a_la_suite: bool,
}

impl Membres {
    fn new(source: Source) -> Self {
        Self {
            decodeur: Some(GzDecoder::new(BufReader::new(source))),
            a_la_suite: false,
        }
    }
}

impl Read for Membres {
    fn read(&mut self, sortie: &mut [u8]) -> io::Result<usize> {
        if sortie.is_empty() {
            return Ok(0);
        }
        while let Some(decodeur) = &mut self.decodeur {
            match decodeur.read(sortie) {
                Ok(0) => {}
                // Autre chose qu'un membre : du bruit, ou un membre dont le début est perdu.
                Err(e)
                    if self.a_la_suite
                        && decodeur.header().is_none()
                        && e.kind() == io::ErrorKind::InvalidInput =>
                {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                lus => return lus,
            }
            // Ce membre est fini.
            let suite = self.decodeur.take().map(GzDecoder::into_inner);
            if let Some(mut suite) = suite
                && sauter_les_zeros(&mut suite)?
            {
                self.a_la_suite = true;
                self.decodeur = Some(GzDecoder::new(suite));
            }
        }
        Ok(0)
    }
}

/// Vrai si autre chose suit les zéros.
fn sauter_les_zeros(source: &mut impl BufRead) -> io::Result<bool> {
    loop {
        let lus = source.fill_buf()?;
        if lus.is_empty() {
            return Ok(false);
        }
        let autre = lus.iter().position(|&o| o != 0);
        let zeros = autre.unwrap_or(lus.len());
        source.consume(zeros);
        if autre.is_some() {
            return Ok(true);
        }
    }
}

/// Un `.zst` entier : ses trames à la suite, celles à sauter sautées, là où le décodeur du paquet
/// s'arrête à la première. Une fenêtre de plus de 128 Mio (la borne du paquet) est refusée.
struct Trames {
    source: Source,
    decodeur: FrameDecoder,
    dans_une_trame: bool,
}

impl Trames {
    fn new(source: Source) -> Self {
        Self {
            source,
            decodeur: FrameDecoder::new(),
            dans_une_trame: false,
        }
    }

    /// Entre dans la trame suivante, ou saute celle qui n'a pas de contenu.
    fn entrer(&mut self) -> io::Result<()> {
        use FrameDecoderError::{ReadFrameHeaderError as EnTeteRefuse, WindowSizeTooBig};
        match self.decodeur.init(&mut self.source) {
            Ok(()) => self.dans_une_trame = true,
            Err(EnTeteRefuse(ReadFrameHeaderError::SkipFrame { length, .. })) => {
                self.source.avancer(length.into())?;
            }
            Err(WindowSizeTooBig { .. }) => return Err(io::ErrorKind::OutOfMemory.into()),
            Err(e) => return Err(io::Error::other(e)),
        }
        Ok(())
    }
}

impl Read for Trames {
    fn read(&mut self, sortie: &mut [u8]) -> io::Result<usize> {
        loop {
            if !self.dans_une_trame {
                if self.source.a_la_fin() {
                    return Ok(0);
                }
                self.entrer()?;
            } else if self.decodeur.can_collect() > 0 {
                return self.decodeur.read(sortie);
            } else if self.decodeur.is_finished() {
                // Le paquet ne compare pas la somme de la trame : elle est juste une fois tout lu.
                let ecrite = self.decodeur.get_checksum_from_data();
                if ecrite.is_some() && ecrite != self.decodeur.get_calculated_checksum() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                self.dans_une_trame = false;
            } else {
                self.decodeur
                    .decode_blocks(&mut self.source, BlockDecodingStrategy::UptoBlocks(1))
                    .map_err(io::Error::other)?;
            }
        }
    }
}
