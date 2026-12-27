//! Un PC inventé dans un dossier temporaire : chaque sous-dossier (`c`, `d`…) y est un disque, qu'un essai peut
//! rendre muet, et le registre est une table.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use recif_core::chemin::sans_prefixe_etendu;
use recif_core::magasins::releve::Releve;
use tempfile::TempDir;

use super::super::fichiers::{Element, Fichiers, FichiersDeWindows};
use super::super::registre::{Partie, Registre};
use super::super::voies::{Suivant, Voies, disques};
use super::super::{Lieux, Resultat, commencer};
use crate::essais::nom_long;

/// Contre un blocage seulement.
pub(super) const GARDE_FOU: Duration = Duration::from_secs(30);

pub(super) const DESINSTALLER: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

/// Un code pour [`Banc::refuser`] : la lecture panique.
pub(super) const PANIQUE: i32 = -1;

#[derive(Default)]
struct FauxRegistre {
    cles: BTreeMap<(String, String), BTreeMap<String, String>>,
    /// Les clés que Windows refuse d'ouvrir.
    refusees: HashSet<(String, String)>,
}

impl FauxRegistre {
    /// La place de cette clé, si Windows l'ouvre.
    fn ouvrir(&self, partie: Partie, cle: &str) -> io::Result<(String, String)> {
        let place = (format!("{partie:?}"), cle.to_lowercase());
        if self.refusees.contains(&place) {
            return Err(io::Error::from_raw_os_error(5));
        }
        Ok(place)
    }
}

impl Registre for FauxRegistre {
    fn texte(&self, partie: Partie, cle: &str, nom: &str) -> io::Result<Option<String>> {
        let valeurs = self.cles.get(&self.ouvrir(partie, cle)?);
        Ok(valeurs.and_then(|valeurs| valeurs.get(nom).cloned()))
    }

    fn sous_cles(&self, partie: Partie, cle: &str) -> io::Result<Vec<String>> {
        let (partie, cle) = self.ouvrir(partie, cle)?;
        let debut = format!("{cle}\\");
        let cles = self.cles.keys().filter(|(p, _)| *p == partie);
        let noms = cles.filter_map(|(_, cle)| cle.strip_prefix(&debut));
        let noms = noms.filter(|nom| !nom.contains('\\'));
        Ok(noms.map(str::to_owned).collect())
    }
}

/// Les fichiers du dossier temporaire, lus pour de bon ; ceux d'un disque muet attendent son réveil.
struct FauxDisques {
    /// Telle que l'essai l'écrit, et sous son nom long, que rend Windows.
    racines: [String; 2],
    /// Des fichiers qui sont des liens, et leur cible : en créer de vrais demande un droit à part.
    liens: Mutex<HashMap<String, PathBuf>>,
    /// Ce que Windows refuse de lire, et son code.
    refus: Mutex<HashMap<String, i32>>,
    muets: Mutex<HashSet<String>>,
    reveil: Condvar,
    /// Chaque lecture d'un disque muet que Windows retient ou a retenue.
    retenues: Mutex<Vec<PathBuf>>,
}

/// Steam écrit ses chemins en minuscules.
fn sans_casse(chemin: &Path) -> String {
    let texte = chemin.to_str().unwrap().to_lowercase();
    texte.trim_end_matches('\\').to_owned()
}

impl FauxDisques {
    /// Une lecture de ce chemin, dont Windows suit tous les liens : bloque si l'un d'eux mène à un disque muet.
    fn passer(&self, chemin: &Path) -> io::Result<()> {
        let lie = self.liens.lock().unwrap().get(&sans_casse(chemin)).cloned();
        let reel = lie.or_else(|| {
            let reel = fs::canonicalize(chemin).ok()?;
            sans_prefixe_etendu(&reel)
        });
        self.attendre(chemin);
        self.attendre(&reel.unwrap_or_else(|| chemin.to_path_buf()));
        let refus = self.refus.lock().unwrap().get(&sans_casse(chemin)).copied();
        assert_ne!(refus, Some(PANIQUE), "voulue par l'essai");
        refus.map_or(Ok(()), |code| Err(io::Error::from_raw_os_error(code)))
    }

    /// Attend que le disque de ce chemin réponde.
    fn attendre(&self, chemin: &Path) {
        let disque = self.disque(chemin).into_string().unwrap();
        let mut muets = self.muets.lock().unwrap();
        if muets.contains(&disque) {
            self.retenues.lock().unwrap().push(chemin.to_path_buf());
            self.reveil.notify_all();
        }
        while muets.contains(&disque) {
            muets = self.reveil.wait(muets).unwrap();
        }
    }

    /// Attend que ce disque muet retienne une lecture : abandonné plus tôt, son fil finirait sans l'avoir commencée.
    fn attendre_une_retenue(&self, disque: &OsString) {
        let aucune = |_: &mut HashSet<String>| {
            let retenues = self.retenues.lock().unwrap();
            !retenues.iter().any(|chemin| self.disque(chemin) == *disque)
        };
        let muets = self.muets.lock().unwrap();
        let attente = self.reveil.wait_timeout_while(muets, GARDE_FOU, aucune);
        assert!(
            !attente.unwrap().1.timed_out(),
            "rien ne se lit sur ce disque"
        );
    }
}

impl Fichiers for FauxDisques {
    fn disque(&self, chemin: &Path) -> OsString {
        let chemin = sans_casse(chemin);
        let mut racines = self.racines.iter();
        let dedans = racines.find_map(|racine| chemin.strip_prefix(racine.as_str()));
        let premier = dedans.and_then(|dedans| dedans.trim_start_matches('\\').split('\\').next());
        premier.unwrap_or("ailleurs").into()
    }

    fn lien(&self, chemin: &Path) -> Option<PathBuf> {
        self.attendre(chemin);
        let lie = self.liens.lock().unwrap().get(&sans_casse(chemin)).cloned();
        lie.or_else(|| FichiersDeWindows.lien(chemin))
    }

    fn lire(&self, chemin: &Path, max: usize) -> io::Result<Vec<u8>> {
        self.passer(chemin)?;
        FichiersDeWindows.lire(chemin, max)
    }

    fn lister(&self, dossier: &Path) -> io::Result<Vec<Element>> {
        self.passer(dossier)?;
        let mut elements = FichiersDeWindows.lister(dossier)?;
        let liens = self.liens.lock().unwrap();
        for element in &mut elements {
            element.est_lien |= liens.contains_key(&sans_casse(&dossier.join(&element.nom)));
        }
        Ok(elements)
    }

    fn est_un_dossier(&self, chemin: &Path) -> io::Result<bool> {
        self.passer(chemin)?;
        FichiersDeWindows.est_un_dossier(chemin)
    }

    fn est_local(&self, racine: &Path) -> bool {
        self.attendre(racine);
        !racine.ends_with("reseau")
    }
}

pub(super) struct Banc {
    tmp: TempDir,
    registre: FauxRegistre,
    disques: Arc<FauxDisques>,
    pub(super) voies: Arc<Voies>,
    /// Les recherches n'ont plus le temps de rien revoir.
    pub(super) temps_passe: bool,
}

impl Banc {
    pub(super) fn nouveau() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let disques = FauxDisques {
            racines: [tmp.path(), &nom_long(tmp.path())].map(sans_casse),
            liens: Mutex::default(),
            refus: Mutex::default(),
            muets: Mutex::default(),
            reveil: Condvar::new(),
            retenues: Mutex::default(),
        };
        Self {
            tmp,
            registre: FauxRegistre::default(),
            disques: Arc::new(disques),
            voies: Arc::default(),
            temps_passe: false,
        }
    }

    /// Le chemin entier de `d/Jeux/Phare`.
    pub(super) fn chemin(&self, relatif: &str) -> PathBuf {
        self.tmp.path().join(relatif.replace('/', "\\"))
    }

    pub(super) fn texte(&self, relatif: &str) -> String {
        self.chemin(relatif).to_str().unwrap().to_owned()
    }

    pub(super) fn dossier(&self, relatif: &str) {
        fs::create_dir_all(self.chemin(relatif)).unwrap();
    }

    pub(super) fn fichier(&self, relatif: &str, contenu: impl AsRef<[u8]>) {
        let chemin = self.chemin(relatif);
        fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        fs::write(chemin, contenu).unwrap();
    }

    pub(super) fn cle(&mut self, partie: Partie, cle: &str, valeurs: &[(&str, &str)]) {
        let valeurs = valeurs.iter().map(|&(nom, v)| (nom.into(), v.into()));
        let place = (format!("{partie:?}"), cle.to_lowercase());
        self.registre.cles.insert(place, valeurs.collect());
    }

    /// Windows refuse d'ouvrir cette clé.
    pub(super) fn refuser_la_cle(&mut self, partie: Partie, cle: &str) {
        let place = (format!("{partie:?}"), cle.to_lowercase());
        self.registre.refusees.insert(place);
    }

    /// Steam sur `c`, et ses bibliothèques sur ces disques.
    pub(super) fn steam(&mut self, bibliotheques: &[&str]) {
        let steam = self.texte("c/Steam").replace('\\', "/").to_lowercase();
        self.cle(
            Partie::Utilisateur,
            r"Software\Valve\Steam",
            &[("SteamPath", &steam)],
        );
        let blocs = bibliotheques.iter().enumerate().map(|(rang, disque)| {
            let chemin = self.texte(&format!("{disque}/Steam")).replace('\\', r"\\");
            format!("\"{rang}\" {{ \"path\" \"{chemin}\" }}\n")
        });
        let texte = format!("\"libraryfolders\" {{ {} }}", blocs.collect::<String>());
        self.fichier("c/Steam/steamapps/libraryfolders.vdf", texte);
    }

    /// Le manifeste d'un jeu de Steam, sans son dossier.
    pub(super) fn manifeste(&self, disque: &str, id: &str, dossier: &str) {
        let texte = format!(
            "\"AppState\" {{ \"appid\" \"{id}\" \"name\" \"Jeu {id}\" \"StateFlags\" \"4\" \
             \"installdir\" \"{dossier}\" }}"
        );
        self.fichier(
            &format!("{disque}/Steam/steamapps/appmanifest_{id}.acf"),
            texte,
        );
    }

    /// Un jeu de Steam et son dossier.
    pub(super) fn jeu_de_steam(&self, disque: &str, id: &str, dossier: &str) {
        self.manifeste(disque, id, dossier);
        self.dossier(&format!("{disque}/Steam/steamapps/common/{dossier}"));
    }

    pub(super) fn epic(&self, nom: &str, dossier: &str) {
        let manifeste = serde_json::json!({
            "DisplayName": nom,
            "InstallLocation": self.texte(dossier),
            "LaunchExecutable": "bin/jeu.exe",
            "CatalogNamespace": "espace",
            "CatalogItemId": "article",
            "AppName": nom.replace(' ', ""),
        });
        let nom = format!("c/ProgramData/Epic/EpicGamesLauncher/Data/Manifests/{nom}.item");
        self.fichier(&nom, manifeste.to_string());
    }

    /// La description d'un jeu de Xbox.
    pub(super) fn description_xbox(nom: &str) -> String {
        format!(
            "<Game><Identity Name=\"Studio.{nom}\" Publisher=\"CN=Studio\"/>\
             <ExecutableList><Executable Name=\"jeu.exe\" Id=\"Jeu\"/></ExecutableList>\
             <ShellVisuals DefaultDisplayName=\"{nom}\"/></Game>"
        )
    }

    pub(super) fn ubisoft(&mut self, id: &str, nom: &str, dossier: &str) {
        let place = self.texte(dossier);
        self.cle(
            Partie::Machine32,
            &format!(r"SOFTWARE\Ubisoft\Launcher\Installs\{id}"),
            &[("InstallDir", &place)],
        );
        self.cle(
            Partie::Machine32,
            &format!(r"{DESINSTALLER}\Uplay Install {id}"),
            &[("DisplayName", nom)],
        );
    }

    /// Le fichier `lien`, qui existe, mène à `cible`.
    pub(super) fn lier(&self, lien: &str, cible: &str) {
        let lien = sans_casse(&self.chemin(lien));
        let mut liens = self.disques.liens.lock().unwrap();
        liens.insert(lien, self.chemin(cible));
    }

    /// Windows refuse de lire ce chemin, avec ce code.
    pub(super) fn refuser(&self, relatif: &str, code: i32) {
        let chemin = sans_casse(&self.chemin(relatif));
        self.disques.refus.lock().unwrap().insert(chemin, code);
    }

    pub(super) fn faire_taire(&self, disque: &str) {
        self.disques.muets.lock().unwrap().insert(disque.into());
    }

    /// Tous les disques répondent de nouveau ; attend la fin des fils qu'ils retenaient.
    pub(super) fn reveiller(&self) {
        self.lacher();
        let debut = Instant::now();
        while self.voies.nombre() > 0 {
            assert!(debut.elapsed() < GARDE_FOU, "un fil ne finit pas");
            std::thread::yield_now();
        }
    }

    pub(super) fn lacher(&self) {
        self.disques.muets.lock().unwrap().clear();
        self.disques.reveil.notify_all();
    }

    pub(super) fn retenues(&self) -> usize {
        self.disques.retenues.lock().unwrap().len()
    }

    /// Une première recherche.
    pub(super) fn chercher(&self) -> Resultat {
        self.chercher_apres(&Releve::default(), |_| {})
    }

    /// Une recherche : chaque délai passe dès que seuls des disques muets n'ont pas répondu.
    pub(super) fn chercher_apres(
        &self,
        avant: &Releve,
        mut premier: impl FnMut(Resultat),
    ) -> Resultat {
        let lieux = Lieux {
            communs: Some(self.chemin("c/ProgramData")),
            racines: ["c", "d", "z", "reseau"].map(|d| self.chemin(d)).into(),
        };
        let fichiers = Arc::clone(&self.disques);
        let mut montre = false;
        commencer(&self.registre, fichiers, &lieux, &self.voies, avant).finir(
            &mut |faits, en_cours| {
                let muets = self.disques.muets.lock().unwrap().clone();
                let attendus = disques(en_cours);
                let muet = |disque: &&OsString| muets.contains(disque.to_str().unwrap());
                if attendus.iter().all(muet) {
                    for disque in attendus {
                        self.disques.attendre_une_retenue(disque);
                    }
                    if mem::replace(&mut montre, true) {
                        return Suivant::Abandon;
                    }
                    return Suivant::Tarde;
                }
                Suivant::Fait(faits.recv_timeout(GARDE_FOU).expect("un disque répond"))
            },
            &|| !self.temps_passe,
            &mut premier,
        )
    }
}

impl Drop for Banc {
    fn drop(&mut self) {
        self.lacher();
    }
}
