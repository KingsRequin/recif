//! Les copies sur le disque : `<racine>\<numéro>\<nom>`, et la fiche de chacune à côté, `<racine>\<numéro>.json`. Une copie dont on
//! ne sait pas tout, ou qui porte un travail que l'hôte n'a pas, ne s'efface jamais d'ici.
//!
//! Tout y touche au disque : jamais sur le fil de l'interface, sauf [`Copies::du_fil`] et les chemins.

use std::collections::{BTreeSet, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use recif_apercu::office::vient_d_internet;
use recif_core::citation::citer;
use recif_core::distant::copie::Fiche;
#[cfg(test)]
use recif_core::distant::ouvrable::Association;
use recif_core::distant::ouvrable::{Ouvrable, Refus, genre_ouvrable, refus};
use recif_core::distant::{LieuDistant, Original};
use recif_core::extraction::{est_un_nom, est_un_provisoire};
use recif_core::raccourcis::Commande;
use recif_core::stockage::{ecrire_json, lire_octets};
use recif_sys::copie_ouverte::{
    Etat, FIGEE, dossier_prive, effacer_si_c_est, examiner, maintenant, marquer,
};

use crate::exterieur;
use crate::incidents::signaler;
use crate::raccourcis;
use crate::vie::nom::{dossier_des_copies, nom_de_l_instance};

/// Inchangée, une copie s'efface si rien ne l'a rouverte depuis ce temps : le Bloc-notes et VS Code rouvrent leurs onglets d'une session
/// de Windows à l'autre.
const DELAI: i64 = 7 * 86_400;
/// Sa fiche reste encore ce temps.
const FICHE_GARDEE: i64 = 30 * 86_400;
/// Au-delà, le shell reçoit le nom court du fichier, dont le type peut être un autre que celui qui a été jugé.
const CHEMIN_MAX: usize = 259;

/// Où sont les copies de cette instance.
#[derive(Clone)]
pub struct Copies {
    racine: PathBuf,
}

/// Les dossiers que ce Récif a réservés depuis son lancement.
static RESERVES: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);

fn reserves() -> MutexGuard<'static, HashSet<PathBuf>> {
    RESERVES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Quand se fait le ménage.
#[derive(Clone, Copy)]
pub struct Moment {
    /// L'ouverture de la session de Windows, si on la connaît.
    pub session: Option<i64>,
    pub maintenant: i64,
}

/// Ce que le ménage laisse.
#[derive(Default)]
pub struct Reste {
    /// Les copies à suivre, dans l'ordre de leurs numéros ; celles qu'il a effacées en sont, au cas où un éditeur les réécrirait.
    pub suivies: Vec<(u64, Fiche)>,
    /// Les dossiers où il reste des fichiers dont Récif ne sait pas quoi faire.
    pub inconnus: Vec<PathBuf>,
}

impl Copies {
    /// Récif se ferme et se rouvre.
    #[cfg(test)]
    pub fn oublier_ce_recif(&self) {
        reserves().retain(|dossier| !dossier.starts_with(&self.racine));
    }

    /// `%LOCALAPPDATA%\Recif\ailleurs` ; une instance d'essai a le sien. `None` : Windows ne dit pas où.
    pub fn du_fil() -> Option<Self> {
        let local = exterieur::avec(|e| e.variable("LOCALAPPDATA")).filter(|l| !l.is_empty())?;
        let nom = dossier_des_copies(&nom_de_l_instance());
        let racine = Path::new(&local).join("Recif").join(nom);
        Some(Self { racine })
    }

    /// Celles de ce dossier.
    pub fn dans(racine: PathBuf) -> Self {
        Self { racine }
    }

    pub fn racine(&self) -> &Path {
        &self.racine
    }

    pub fn dossier(&self, numero: u64) -> PathBuf {
        self.racine.join(numero.to_string())
    }

    pub fn copie(&self, numero: u64, fiche: &Fiche) -> PathBuf {
        self.dossier(numero).join(&fiche.nom)
    }

    fn fiche(&self, numero: u64) -> PathBuf {
        self.racine.join(format!("{numero}.json"))
    }

    pub fn noter(&self, numero: u64, fiche: &Fiche) -> io::Result<()> {
        ecrire_json(&self.fiche(numero), fiche)
    }

    /// Un dossier neuf pour la copie de `lieu`, dont la fiche dit qu'elle est en route.
    pub fn reserver(&self, lieu: LieuDistant, nom: String) -> io::Result<(u64, Fiche)> {
        dossier_prive(&self.racine)?;
        let ouverte = maintenant();
        let mut numero = u64::try_from(ouverte).unwrap_or_default();
        loop {
            // Une fiche seule est celle d'une copie dont le dossier a disparu : sa place reste prise.
            match self.fiche(numero).try_exists()? {
                true => {}
                false => {
                    // Le ménage, qui se fait peut-être en ce moment, voit le dossier : il ne le juge qu'une fois la réserve notée.
                    let mut reserves = reserves();
                    match fs::create_dir(self.dossier(numero)) {
                        Ok(()) => {
                            reserves.insert(self.dossier(numero));
                            break;
                        }
                        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                        Err(e) => return Err(e),
                    }
                }
            }
            numero += 1;
        }
        let fiche = Fiche::en_route(lieu, nom, ouverte);
        if let Err(e) = self.noter(numero, &fiche) {
            let _ = fs::remove_dir(self.dossier(numero));
            return Err(e);
        }
        Ok((numero, fiche))
    }

    /// La copie est là, entière : juge son nom, tel qu'il est vraiment sur le disque, la marque, et complète sa fiche. L'erreur dit
    /// pourquoi elle ne s'ouvre pas, et ce que propose [`conseil`] ; rien n'en reste alors.
    pub fn accueillir(
        &self,
        numero: u64,
        fiche: &Fiche,
        copie: &Path,
        vu: &Original,
        conseil: &str,
    ) -> Result<Fiche, String> {
        let nom = copie.file_name().unwrap_or_default();
        let mut fiche = fiche.clone();
        fiche.nom = nom.to_string_lossy().into_owned();
        let accueil = (|| {
            let genre = juger(copie, conseil)?;
            let rate = |e: io::Error| format!("{} ne s'est pas ouvert : {e}", citer(&fiche.nom));
            marquer(copie).map_err(rate)?;
            exiger_la_marque(copie, genre)?;
            let Etat::Lue(empreinte) = examiner(copie).map_err(rate)? else {
                return Err(rate(io::Error::other("un autre programme tient sa copie")));
            };
            fiche.suivre(vu, Some(empreinte));
            self.noter(numero, &fiche)
                .map_err(|e| format!("{} ne s'est pas ouvert : {e}", citer(&fiche.nom)))?;
            Ok(())
        })();
        if let Err(raison) = accueil {
            self.effacer(numero, &fiche);
            return Err(raison);
        }
        Ok(fiche)
    }

    /// L'utilisateur la rouvre : la juge encore, ce PC a pu changer entre-temps, et note qu'un éditeur la montre.
    pub fn rouvrir(&self, numero: u64, fiche: &Fiche, conseil: &str) -> Result<Fiche, String> {
        let copie = self.copie(numero, fiche);
        let genre = juger(&copie, conseil)?;
        if genre == Ouvrable::AncienOffice && !vient_d_internet(&copie) {
            // Son éditeur l'a enregistrée sans elle. Si elle ne revient pas, la copie ne s'ouvre pas.
            let _ = marquer(&copie);
        }
        exiger_la_marque(&copie, genre)?;
        let mut fiche = fiche.clone();
        fiche.ouverte = maintenant();
        if let Err(e) = self.noter(numero, &fiche) {
            signaler(format_args!(
                "La fiche d'une copie rouverte ne s'est pas écrite : {e}"
            ));
        }
        Ok(fiche)
    }

    /// Efface la copie, puis son dossier, puis sa fiche, chacun seulement si le précédent est parti : un fichier que
    /// l'utilisateur, ou son éditeur, a mis à côté reste.
    pub fn effacer(&self, numero: u64, fiche: &Fiche) {
        let parti = |fait: io::Result<()>| match fait {
            Err(e) => e.kind() == io::ErrorKind::NotFound,
            Ok(()) => true,
        };
        if parti(fs::remove_file(self.copie(numero, fiche)))
            && parti(fs::remove_dir(self.dossier(numero)))
        {
            let _ = fs::remove_file(self.fiche(numero));
        }
    }

    /// Le ménage du lancement. S'effacent : une copie restée en route, et une copie inchangée que rien n'a rouverte depuis [`DELAI`] ni
    /// depuis l'ouverture de la session de Windows. Dans le doute, tout reste.
    ///
    /// Celles que ce Récif a déjà réservées ne le regardent pas.
    pub fn faire_le_menage(&self, moment: Moment) -> Reste {
        let mut reste = Reste::default();
        let Ok(elements) = fs::read_dir(&self.racine) else {
            return reste;
        };
        for numero in numeros(elements) {
            if reserves().contains(&self.dossier(numero)) {
                continue;
            }
            let fiche = self.fiche_lue(numero);
            match fiche {
                Some(fiche) => reste
                    .suivies
                    .extend(self.trier(numero, fiche, moment).map(|f| (numero, f))),
                None => {
                    signaler("La fiche d'une copie ouverte ne se lit pas : la copie reste");
                    // Vide, il n'y a rien à perdre.
                    let _ = fs::remove_dir(self.dossier(numero));
                }
            }
            if self.a_de_l_inconnu(numero, reste.suivies.last()) {
                reste.inconnus.push(self.dossier(numero));
            }
        }
        reste
    }

    /// Celle de ce numéro ; `None` si elle ne se lit pas.
    fn fiche_lue(&self, numero: u64) -> Option<Fiche> {
        let lue = lire_octets(&self.fiche(numero)).ok().flatten();
        let fiche = lue.and_then(|lue| Fiche::lire(&lue));
        // Retouchée à la main, elle ne désigne rien hors de son dossier.
        fiche.filter(|f| est_un_nom(OsStr::new(&f.nom)))
    }

    /// `None` : il n'en reste rien.
    fn trier(&self, numero: u64, mut fiche: Fiche, moment: Moment) -> Option<Fiche> {
        if fiche.lu.is_none() {
            // Le Récif qui la copiait n'est plus là, et rien ne l'a ouverte.
            self.effacer(numero, &fiche);
            return None;
        }
        let maintenant = moment.maintenant;
        match examiner(&self.copie(numero, &fiche)) {
            Ok(Etat::Absente) => {
                self.effacer_le_dossier(numero);
                let effacee = *fiche.effacee.get_or_insert(maintenant);
                if maintenant - effacee > FICHE_GARDEE && !self.dossier(numero).exists() {
                    let _ = fs::remove_file(self.fiche(numero));
                    return None;
                }
            }
            Ok(Etat::Lue(vue)) => {
                let delaissee = maintenant - fiche.ouverte > DELAI
                    && moment.session.is_some_and(|s| fiche.ouverte < s);
                let copie = self.copie(numero, &fiche);
                // Entre l'examen et l'effacement, un éditeur a pu l'enregistrer.
                let effacee = delaissee
                    && !fiche.est_modifiee(&vue)
                    && effacer_si_c_est(&copie, &vue.contenu).unwrap_or(false);
                if !effacee {
                    fiche.effacee = None;
                    return Some(fiche);
                }
                self.effacer_le_dossier(numero);
                fiche.effacee = Some(maintenant);
            }
            Ok(Etat::Tenue) | Err(_) => return Some(fiche),
        }
        if let Err(e) = self.noter(numero, &fiche) {
            signaler(format_args!(
                "La fiche d'une copie effacée ne s'est pas écrite : {e}"
            ));
        }
        Some(fiche)
    }

    /// La copie n'y est plus : le dossier s'efface s'il ne porte plus rien, ou seulement le verrou d'un Word qui a planté. Celui d'un Word
    /// ouvert ne s'efface pas.
    fn effacer_le_dossier(&self, numero: u64) {
        let dossier = self.dossier(numero);
        let restes: Vec<_> = fs::read_dir(&dossier).into_iter().flatten().collect();
        if (restes.iter()).all(|reste| reste.as_ref().is_ok_and(|r| est_un_verrou(&r.file_name())))
        {
            for verrou in restes.into_iter().flatten() {
                let _ = fs::remove_file(verrou.path());
            }
        }
        let _ = fs::remove_dir(dossier);
    }

    /// Vrai si le dossier porte autre chose que la copie que Récif suit : un éditeur ou l'utilisateur l'y a mis, ou une coupure l'y a
    /// laissé pendant un enregistrement. « ~$notes.docx » dit seulement que Word la montre, et un provisoire, que Récif s'est arrêté en
    /// la copiant.
    fn a_de_l_inconnu(&self, numero: u64, suivie: Option<&(u64, Fiche)>) -> bool {
        let suivie = suivie.filter(|(n, _)| *n == numero).map(|(_, f)| &*f.nom);
        match fs::read_dir(self.dossier(numero)) {
            Ok(dedans) => dedans.flatten().any(|element| {
                let nom = element.file_name();
                Some(&*nom) != suivie.map(OsStr::new)
                    && !est_un_verrou(&nom)
                    && !est_un_provisoire(&nom)
            }),
            Err(e) => e.kind() != io::ErrorKind::NotFound,
        }
    }

    /// Récif quitte ce PC, et rien d'autre ne court : efface tout ce qui ne porte aucun travail que l'hôte n'a pas, sans délai. Rend
    /// combien de copies restent, avec leur fiche : changées, encore tenues par un programme, ou inconnues.
    pub fn tout_retirer(&self) -> usize {
        let Ok(elements) = fs::read_dir(&self.racine) else {
            return 0;
        };
        let numeros = numeros(elements).into_iter();
        let restent = numeros.filter(|&numero| !self.retirer(numero)).count();
        let _ = fs::remove_dir(&self.racine);
        restent
    }

    /// Vrai s'il ne reste rien de cette copie, fiche comprise.
    fn retirer(&self, numero: u64) -> bool {
        if let Some(fiche) = self.fiche_lue(numero) {
            let copie = self.copie(numero, &fiche);
            // Entre l'examen et l'effacement, un éditeur a pu l'enregistrer.
            if let Ok(Etat::Lue(vue)) = examiner(&copie)
                && !fiche.est_modifiee(&vue)
            {
                let _ = effacer_si_c_est(&copie, &vue.contenu);
            }
            if fiche.lu.is_none() {
                self.effacer_les_provisoires(numero);
            }
        }
        self.effacer_le_dossier(numero);
        !self.dossier(numero).exists() && {
            let _ = fs::remove_file(self.fiche(numero));
            !self.fiche(numero).exists()
        }
    }

    /// Ce que Récif, arrêté en pleine copie, écrivait : rien n'en a été ouvert.
    fn effacer_les_provisoires(&self, numero: u64) {
        let dedans = fs::read_dir(self.dossier(numero)).into_iter().flatten();
        for element in dedans.flatten() {
            if est_un_provisoire(&element.file_name()) {
                let _ = match element.file_type() {
                    Ok(genre) if genre.is_dir() => fs::remove_dir_all(element.path()),
                    _ => fs::remove_file(element.path()),
                };
            }
        }
    }

    /// La place qu'elles prennent sur ce PC.
    pub fn octets(&self, suivies: &[(u64, Fiche)]) -> u64 {
        let tailles = (suivies.iter())
            .filter_map(|(numero, fiche)| fs::metadata(self.copie(*numero, fiche)).ok());
        tailles.map(|vue| vue.len()).sum()
    }
}

/// Les numéros de ces `elements` de la racine, dossiers et fiches. Efface en route les instantanés oubliés.
fn numeros(elements: fs::ReadDir) -> BTreeSet<u64> {
    let mut numeros = BTreeSet::new();
    for element in elements.flatten() {
        let chemin = element.path();
        let extension = chemin.extension();
        if extension.is_none() || extension == Some(OsStr::new("json")) {
            let numero = chemin.file_stem().and_then(OsStr::to_str);
            numeros.extend(numero.and_then(|n| n.parse::<u64>().ok()));
        } else if extension == Some(OsStr::new(FIGEE))
            && !reserves().contains(&chemin.with_extension(""))
        {
            // Le PC s'est éteint pendant un renvoi : la copie, elle, est toujours là.
            let _ = fs::remove_file(chemin);
        }
    }
    numeros
}

/// Celui qu'Office pose à côté de ce qu'il montre : « ~$notes.docx ».
fn est_un_verrou(nom: &OsStr) -> bool {
    nom.to_string_lossy().starts_with("~$")
}

/// L'erreur dit pourquoi `copie` ne s'ouvre pas : son type, d'après son vrai nom, ou ce que ce PC lancerait. Elle finit par
/// `conseil`.
fn juger(copie: &Path, conseil: &str) -> Result<Ouvrable, String> {
    let nom = copie.file_name().unwrap_or_default();
    let dit = nom.to_string_lossy();
    let genre =
        (nom.to_str().and_then(genre_ouvrable)).ok_or_else(|| refus_du_type(&dit, conseil))?;
    if let Some(refus) = refus(genre, &association(nom)) {
        let pourquoi = match refus {
            Refus::Execute => "sur ce PC, il irait à un programme qui peut l'exécuter",
            Refus::SansEditeur => "aucun éditeur connu ne lui est associé sur ce PC",
        };
        return Err(format!(
            "{} ne s'ouvre pas d'ici : {pourquoi}. {conseil}",
            citer(&dit)
        ));
    }
    if copie.as_os_str().encode_wide().count() > CHEMIN_MAX {
        return Err(format!(
            "{} ne s'ouvre pas d'ici : son nom est trop long. {conseil}",
            citer(&dit)
        ));
    }
    Ok(genre)
}

/// Un ancien document d'Office ne s'ouvre que si Windows sait qu'il vient d'ailleurs : cette marque retient ses macros.
fn exiger_la_marque(copie: &Path, genre: Ouvrable) -> Result<(), String> {
    if genre != Ouvrable::AncienOffice || vient_d_internet(copie) {
        return Ok(());
    }
    let nom = copie.file_name().unwrap_or_default().to_string_lossy();
    Err(format!(
        "{} ne s'ouvre pas d'ici : Windows n'a pas noté d'où il vient, et ses macros pourraient se lancer.",
        citer(&nom)
    ))
}

#[cfg(not(test))]
use recif_sys::copie_ouverte::association;

/// Celles qu'aucun essai ne va chercher dans le registre de ce PC.
#[cfg(test)]
fn association(nom: &OsStr) -> Association {
    let commande = match Path::new(nom).extension().and_then(OsStr::to_str) {
        Some("py" | "md") => Some(r#""C:\Outils\Code.exe" "%1""#),
        Some("ps1") => Some(r#""C:\Windows\powershell.exe" "%1""#),
        Some("csv") => Some(r#""C:\Outils\AutoHotkeyUX.exe" "launcher.ahk" "%1" %*"#),
        _ => None,
    };
    Association {
        dangereux: false,
        commande: commande.map(str::to_owned),
    }
}

/// Ce que propose un refus. À demander sur le fil de l'interface, qui seul sait la touche en cours.
pub fn conseil() -> String {
    let geste = raccourcis::avec("Rapporte-le d'abord sur le PC", Commande::CopierEnFace);
    format!("{geste}.")
}

pub fn refus_du_type(nom: &str, conseil: &str) -> String {
    format!(
        "{} ne s'ouvre pas d'ici : son type n'est pas connu comme sans danger. {conseil}",
        citer(nom)
    )
}
