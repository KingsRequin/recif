//! La conduite d'une recherche : ce que chaque lecture fait demander ensuite. Tout se tient sur un seul fil, celui de
//! l'appelant ; seules les lectures sont sur ceux des disques. Une lecture ne porte que sur le chemin demandé : ce
//! qu'elle y trouve peut être un lien vers un autre disque, et se demande à son tour.

mod descriptions;
mod steam;

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use recif_core::magasins::releve::{Inconnu, Jaquette, JeuTrouve, Releve, Trouvaille};
use recif_core::magasins::{Jeu, Magasin, Presence, Raison, TAILLE_MAX, epic, gog, ubisoft};

use super::declares::Declares;
use super::fichiers::Fichiers;
use super::jaquettes::Image;
use super::voies::{Evenement, Lecteurs, Voies, dit_absent};
use super::{Attendre, Cause, Ecart, Lieux, Resultat};

/// Ce qui se perd quand une lecture ne répond pas.
#[derive(Clone)]
pub(super) struct Perte {
    magasin: Magasin,
    /// `None` si le jeu est connu : seule sa présence ou sa jaquette manque.
    inconnu: Option<Inconnu>,
}

pub(super) struct Recherche {
    lecteurs: Lecteurs<Recherche, Perte>,
    /// Le relevé que celui-ci va suivre.
    avant: Releve,
    jeux: Vec<Trouve>,
    /// Les dossiers des jeux d'avant que rien n'a redits, et qui ne sont plus là.
    partis: Vec<PathBuf>,
    inconnus: Vec<Inconnu>,
    ecarts: Vec<Ecart>,
    /// Le dossier de Steam, une fois trouvé.
    steam: Option<PathBuf>,
    /// Les images choisies dans Steam, par jeu.
    choisies: HashMap<String, Image>,
    /// Les dossiers de ces images qui n'ont rien dit, ou ne se lisent pas.
    choix_pas_sus: HashSet<PathBuf>,
}

/// Un jeu que son magasin déclare.
struct Trouve {
    jeu: Jeu,
    /// Si son dossier est là, une fois que son disque l'a dit.
    present: Option<bool>,
    images: steam::Images,
}

impl Recherche {
    pub(super) fn nouvelle(voies: Arc<Voies>, fichiers: Arc<dyn Fichiers>, avant: Releve) -> Self {
        Self {
            lecteurs: Lecteurs::nouveaux(voies, fichiers),
            avant,
            jeux: Vec::new(),
            partis: Vec::new(),
            inconnus: Vec::new(),
            ecarts: Vec::new(),
            steam: None,
            choisies: HashMap::new(),
            choix_pas_sus: HashSet::new(),
        }
    }

    pub(super) fn commencer(&mut self, declares: Declares, lieux: &Lieux) {
        for &(magasin, code) in &declares.refus {
            self.perdre(Perte::tous(magasin), Cause::Windows(code));
        }
        let candidats = declares.steam.iter();
        let candidats = candidats.map(|texte| recif_core::magasins::steam::dossier(texte));
        let candidats = candidats.filter_map(|dossier| self.garder(Magasin::Steam, dossier));
        let candidats = candidats.collect();
        self.chercher_steam(candidats);
        if let Some(communs) = &lieux.communs {
            let manifestes = communs.join(r"Epic\EpicGamesLauncher\Data\Manifests");
            let perte = Perte::tous(Magasin::Epic);
            self.lot(manifestes, perte, |nom| nom.ends_with(".item"), epic::jeu);
        }
        for racine in &lieux.racines {
            self.disque_de_xbox(racine.clone());
        }
        for declare in &declares.gog {
            let jeu = gog::jeu(declare.entree(), declares.galaxy.as_deref());
            self.recevoir(Magasin::Gog, jeu);
        }
        for declare in declares.ea {
            self.jeu_d_ea(declare);
        }
        for declare in &declares.ubisoft {
            self.recevoir(Magasin::Ubisoft, ubisoft::jeu(declare.entree()));
        }
    }

    /// Attend les disques. Si l'un d'eux tarde, `premier` reçoit d'abord ce que les autres ont dit : ce qui manque y
    /// est inconnu ou pas su. Sans le temps de rien revoir (`peut_revoir`), les jeux retenus le restent.
    pub(super) fn finir(
        mut self,
        attendre: Attendre<'_>,
        peut_revoir: &dyn Fn() -> bool,
        premier: &mut dyn FnMut(Resultat),
    ) -> Resultat {
        self.suivre(attendre, premier);
        if peut_revoir() {
            self.revoir_les_retenus();
            self.suivre(attendre, premier);
        }
        self.resultat()
    }

    /// Revoit le dossier des jeux que rien n'a pu redire.
    fn revoir_les_retenus(&mut self) {
        for jeu in self.avant.a_revoir(&self.resultat().trouvaille) {
            let dossier = jeu.dossier.clone();
            self.demander(
                jeu.dossier,
                Perte::aucune(jeu.source),
                |fichiers, dossier| fichiers.est_un_dossier(dossier),
                move |recherche, lu, perte| {
                    if recherche.lu(lu, perte) == Some(false) {
                        recherche.partis.push(dossier);
                    }
                },
            );
        }
    }

    fn suivre(&mut self, attendre: Attendre<'_>, premier: &mut dyn FnMut(Resultat)) {
        while let Some(evenement) = self.lecteurs.prochain(attendre) {
            match evenement {
                Evenement::Lu(suite) => suite(self),
                Evenement::Muet(perte) => self.perdre(perte, Cause::Muet),
                Evenement::Panique(perte) => self.perdre(perte, Cause::Panique),
                Evenement::Tarde => premier(self.resultat()),
            }
        }
    }

    /// Ce qu'on sait à cet instant. Ce qui est encore demandé y est inconnu, sans être un écart.
    fn resultat(&self) -> Resultat {
        let mut inconnus = self.inconnus.clone();
        let en_cours = self.lecteurs.pertes_en_cours();
        for inconnu in en_cours.filter_map(|perte| perte.inconnu.as_ref()) {
            if !inconnus.contains(inconnu) {
                inconnus.push(inconnu.clone());
            }
        }
        let mut trouvaille = Trouvaille {
            inconnus,
            absents: self.partis.clone(),
            ..Trouvaille::default()
        };
        for trouve in &self.jeux {
            let jeu = trouve.jeu.clone();
            let presence = match trouve.present {
                Some(true) => Presence::Presente,
                Some(false) => {
                    trouvaille.absents.push(jeu.dossier);
                    continue;
                }
                None => Presence::PasSue,
            };
            let jaquette = match jeu.source {
                Magasin::Steam => self.jaquette_de_steam(&jeu, &trouve.images),
                _ => Jaquette::Connue(None),
            };
            trouvaille.jeux.push(JeuTrouve {
                jeu,
                presence,
                jaquette,
            });
        }
        let partages = trouvaille.magasins_aux_dossiers_partages().into_iter();
        let partages = partages.map(|magasin| Ecart {
            magasin,
            cause: Cause::Raison(Raison::MemeDossier),
        });
        let ecarts = self.ecarts.iter().copied().chain(partages).collect();
        Resultat { trouvaille, ecarts }
    }

    /// Fait lire `chemin` par `lire` sur le fil de son disque, puis en donne le résultat à `suite`, sur celui-ci,
    /// avec ce qui se perd s'il est mauvais.
    fn demander<T: Send + 'static>(
        &mut self,
        chemin: PathBuf,
        perte: Perte,
        lire: impl FnOnce(&dyn Fichiers, &Path) -> T + Send + 'static,
        suite: impl FnOnce(&mut Self, T, Perte) + Send + 'static,
    ) {
        let gardee = perte.clone();
        self.lecteurs.demander(chemin, perte, |fichiers, chemin| {
            let lu = lire(fichiers, chemin);
            Box::new(move |recherche| suite(recherche, lu, gardee))
        });
    }

    fn perdre(&mut self, perte: Perte, cause: Cause) {
        let magasin = perte.magasin;
        let ecart = Ecart { magasin, cause };
        // Un disque muet perd toutes ses lectures : le dire une fois suffit.
        if cause != Cause::Muet || !self.ecarts.contains(&ecart) {
            self.ecarts.push(ecart);
        }
        if let Some(inconnu) = perte.inconnu
            && !self.inconnus.contains(&inconnu)
        {
            self.inconnus.push(inconnu);
        }
    }

    /// Ce qui a été lu, `T::default()` s'il n'y avait rien ; `None` si Windows a refusé.
    fn lu<T: Default>(&mut self, lu: io::Result<T>, perte: Perte) -> Option<T> {
        match lu {
            Ok(lu) => Some(lu),
            Err(erreur) if dit_absent(&erreur) => Some(T::default()),
            Err(erreur) => {
                self.perdre(perte, Cause::de(&erreur));
                None
            }
        }
    }

    /// Cette valeur, si le magasin l'a bien écrite.
    fn garder<T>(&mut self, magasin: Magasin, lu: Result<T, Raison>) -> Option<T> {
        match lu {
            Ok(valeur) => return Some(valeur),
            // Rien d'anormal : ce ne sont pas des jeux à montrer.
            Err(Raison::Outil | Raison::Contenu | Raison::PasInstalle) => {}
            Err(raison) => self.ecarter(magasin, raison),
        }
        None
    }

    fn ecarter(&mut self, magasin: Magasin, raison: Raison) {
        let cause = Cause::Raison(raison);
        self.ecarts.push(Ecart { magasin, cause });
    }

    /// Un jeu que son magasin déclare : reste à voir si son dossier est là, et à trouver sa jaquette.
    fn recevoir(&mut self, magasin: Magasin, jeu: Result<Jeu, Raison>) {
        let Some(jeu) = self.garder(magasin, jeu) else {
            return;
        };
        let rang = self.jeux.len();
        self.demander(
            jeu.dossier.clone(),
            Perte::aucune(magasin),
            |fichiers, dossier| fichiers.est_un_dossier(dossier),
            move |recherche, lu, perte| recherche.jeux[rang].present = recherche.lu(lu, perte),
        );
        self.jeux.push(Trouve {
            jeu,
            present: None,
            images: steam::Images::default(),
        });
        if magasin == Magasin::Steam {
            self.image_de_steam(rang);
        }
    }

    /// Les jeux des fichiers de `dossier` dont `garder` accepte le nom (en minuscules), un par fichier.
    fn lot(
        &mut self,
        dossier: PathBuf,
        perte: Perte,
        garder: impl Fn(&str) -> bool + Send + 'static,
        lire: impl Fn(&[u8]) -> Result<Jeu, Raison> + Send + Sync + 'static,
    ) {
        let lire = Arc::new(lire);
        let pour_les_liens = Arc::clone(&lire);
        self.demander(
            dossier.clone(),
            perte,
            move |fichiers, dossier| {
                let mut lus = Lot::default();
                for element in fichiers.lister(dossier)? {
                    let nom = element.nom.to_str().map(str::to_ascii_lowercase);
                    if element.est_dossier || !nom.is_some_and(|nom| garder(&nom)) {
                        continue;
                    }
                    if element.est_lien {
                        lus.liens.push(element.nom);
                    } else {
                        let chemin = dossier.join(&element.nom);
                        lus.jeux
                            .extend(decrire(fichiers, &chemin, TAILLE_MAX, &*lire));
                    }
                }
                Ok(lus)
            },
            move |recherche, lus, perte| {
                let lus = recherche.lu(lus, perte.clone()).unwrap_or_default();
                for lu in lus.jeux {
                    recherche.recevoir_lu(lu, perte.clone());
                }
                for lien in lus.liens {
                    let lire = Arc::clone(&pour_les_liens);
                    let lire = move |octets: &[u8]| lire(octets);
                    recherche.fichier(dossier.join(lien), perte.clone(), TAILLE_MAX, lire);
                }
            },
        );
    }

    /// Le jeu que décrit ce fichier d'au plus `max` octets, s'il existe.
    fn fichier(
        &mut self,
        fichier: PathBuf,
        perte: Perte,
        max: usize,
        lire: impl Fn(&[u8]) -> Result<Jeu, Raison> + Send + 'static,
    ) {
        self.demander(
            fichier,
            perte,
            move |fichiers, fichier| decrire(fichiers, fichier, max, lire),
            |recherche, lu, perte| {
                if let Some(lu) = lu {
                    recherche.recevoir_lu(lu, perte);
                }
            },
        );
    }

    fn recevoir_lu(&mut self, lu: Lu, perte: Perte) {
        match lu {
            Ok(jeu) => self.recevoir(perte.magasin, jeu),
            Err(cause) => self.perdre(perte, cause),
        }
    }
}

impl Perte {
    fn aucune(magasin: Magasin) -> Self {
        Self {
            magasin,
            inconnu: None,
        }
    }

    /// Les jeux de ce dossier.
    fn sous(magasin: Magasin, dossier: PathBuf) -> Self {
        let sous = Some(dossier);
        let inconnu = Some(Inconnu { magasin, sous });
        Self { magasin, inconnu }
    }

    /// Tous les jeux du magasin.
    fn tous(magasin: Magasin) -> Self {
        let sous = None;
        let inconnu = Some(Inconnu { magasin, sous });
        Self { magasin, inconnu }
    }
}

impl Cause {
    fn de(erreur: &io::Error) -> Self {
        Self::Windows(erreur.raw_os_error().unwrap_or_default())
    }
}

/// Ce qu'un fichier de magasin a donné ; en erreur si Windows ne l'a pas lu.
type Lu = Result<Result<Jeu, Raison>, Cause>;

/// Ce qu'un dossier de fichiers de magasin a donné.
#[derive(Default)]
struct Lot {
    jeux: Vec<Lu>,
    /// Les noms de ceux qui sont des liens : ils se lisent chez leur cible.
    liens: Vec<OsString>,
}

/// Le jeu que décrit ce fichier, lu et compris sur le fil de son disque ; `None` si le fichier n'est pas là.
fn decrire(
    fichiers: &dyn Fichiers,
    chemin: &Path,
    max: usize,
    lire: impl Fn(&[u8]) -> Result<Jeu, Raison>,
) -> Option<Lu> {
    let octets = lire_s_il_existe(fichiers, chemin, max).transpose()?;
    Some(match octets {
        Ok(octets) => Ok(lire(&octets)),
        Err(erreur) => Err(Cause::de(&erreur)),
    })
}

/// Le contenu de ce fichier ; `None` s'il n'est pas là.
fn lire_s_il_existe(
    fichiers: &dyn Fichiers,
    chemin: &Path,
    max: usize,
) -> io::Result<Option<Vec<u8>>> {
    match fichiers.lire(chemin, max) {
        Err(erreur) if dit_absent(&erreur) => Ok(None),
        lu => lu.map(Some),
    }
}
