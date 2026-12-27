//! L'état d'un onglet : le dossier montré, son historique, ses entrées, sa vue, son tri, sa
//! sélection, sa recherche et le renommage sur place (ce que le champ décide, sans Slint). La
//! lecture du dossier part sur un ouvrier, qui arme d'abord sa surveillance ; lots, surveillance et
//! changements reviennent par [`Panneau::recevoir`], qui jette ceux d'une génération passée.
//!
//! Les entrées montrées et la sélection vivent dans un [`Contenu`] partagé avec le modèle de la
//! liste : une seule copie, et chaque changement y laisse ses écarts.

mod a_plat;
mod affichage;
mod ailleurs;
mod attendus;
mod cibles;
mod cliche;
mod composition;
pub mod corbeille;
mod docker;
mod echos;
mod en_face;
mod en_place;
mod endroit;
pub mod lieu;
mod muet;
mod page;
pub mod recents;
mod recherche;
mod rectangle;
mod renommage;
mod resultats;
mod sommeil;
mod surveillance;
mod tailles;
mod tris;

use std::cell::{Ref, RefCell};
use std::ffi::OsString;
use std::mem;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use recif_core::chemin;
use recif_core::entree::Entree;
use recif_core::historique::{Historique, Lieu};
use recif_core::selection::Selection;
use recif_core::tri::{fusionner, trier};
use recif_core::vues::Affichage;
use recif_sys::liste::ErreurListe;

use crate::ailleurs::tenus;
use crate::caches;
use crate::contenu::Contenu;
use crate::jeux::Quand;
use crate::jour;
use crate::ouvriers::{
    DemandeLecture, Lecture, Retour, limite_a_plat, lire_dossier, nouvelle_generation,
};
use a_plat::APlat;
pub use ailleurs::{BoutonDAilleurs, affichage_d_ailleurs};
pub use cliche::Cliche;
use composition::Apport;
use corbeille::CorbeilleMontree;
#[cfg(test)]
pub use docker::parc_d_essai;
pub use docker::{IdDeLigne, LigneDeDocker, Pas, VuesDeDocker};
pub use echos::deja_suivis;
use en_place::EnPlace;
use endroit::Emplacement;
pub use endroit::GenreDEndroit;
use page::PageMontree;
pub use page::affichage_d_une_page;
use renommage::Renommage;
pub use renommage::Validation;
pub use resultats::{Etat, Resultats};
#[cfg(test)]
pub use sommeil::DECRITS;
use sommeil::Sommeil;
use surveillance::{Apres, Suivi};
use tailles::TaillesDuDossier;
pub use tailles::noter_une_operation;
pub use tris::TrisDesLieux;

/// L'état d'un onglet.
pub struct Panneau {
    emplacement: Emplacement,
    pub historique: Historique<Lieu>,
    /// La vue et le tri du dossier : ceux qu'il retenait quand il s'est ouvert, puis ce que
    /// l'utilisateur en fait ici (R807, R810). Ce qui se montre : [`Panneau::affichage`].
    du_dossier: Affichage,
    /// Ceux qu'il a pris à la corbeille et aux Récents.
    tris: TrisDesLieux,
    docker: VuesDeDocker,
    /// La vue à plat, quand elle est allumée.
    a_plat: Option<APlat>,
    /// La génération de la dernière lecture demandée : les réponses des autres sont jetées.
    pub generation: u64,
    /// Le nombre de dossiers ouverts par l'onglet : il change à chaque changement de dossier,
    /// et pas à une relecture.
    ouvertures: u64,
    /// Change avec ce qui est lu du dossier (lot, relecture, salve), ni avec le tri ni avec la
    /// recherche : la comparaison des deux dossiers la suit.
    version_du_dossier: u64,
    /// Pourquoi le dossier n'a pas pu être lu (« Ce dossier n'existe plus »…).
    pub erreur: Option<ErreurListe>,
    /// De quand est la liste, et si son partage ne répond plus.
    silence: muet::Silence,
    /// Les entrées montrées et la sélection ; [`Panneau::composer`] seul change les entrées.
    contenu: Rc<RefCell<Contenu>>,
    /// Tout le dossier lu, trié, quand la recherche montre autre chose ; sinon le contenu est
    /// tout le dossier (rien n'est recopié).
    tout: Option<Vec<Entree>>,
    /// La recherche ; `None` fermée.
    resultats: Option<Resultats>,
    /// Ce que ses recherches ont en commun.
    chercheur: recherche::Chercheur,
    /// La lecture en cours.
    chargement: Option<Chargement>,
    /// Les noms à choisir dès qu'ils apparaissent : le dossier quitté en remontant, les
    /// éléments collés ou créés. Vidé quand tous sont là, quand l'onglet change de dossier, ou
    /// quand l'utilisateur choisit lui-même ([`Panneau::choisir`]).
    a_choisir: Vec<OsString>,
    /// Combien de ces noms la liste montre déjà : la sélection se refait quand il en arrive un.
    arrives: usize,
    /// Vrai si le premier nom attendu passe en renommage à son arrivée (un élément créé).
    renommer: bool,
    /// Le nom arrivé qui attend son renommage : la liaison le prend
    /// ([`Panneau::prendre_renommage`]) et ouvre le champ.
    a_renommer: Option<OsString>,
    /// Le renommage sur place en cours (dessin B), s'il y en a un.
    renommage: Option<Renommage>,
    /// Le nom montré d'un élément parti ou renommé par un autre programme pendant son
    /// renommage, qui s'est fermé sans rien écrire : la liaison le prend
    /// ([`Panneau::prendre_renommage_perdu`]) et le dit (R166).
    renommage_perdu: Option<String>,
    /// Le dernier choix de l'utilisateur (clic, touche) : une opération lancée avant ne lui
    /// reprend pas sa sélection à sa fin (R132).
    dernier_choix: Option<Instant>,
    /// Vrai quand le curseur vient d'être posé sur un nom attendu : la liste le fait voir.
    voir_curseur: bool,
    suivi: Suivi,
    /// Le nouveau chemin réel du dossier montré quand la surveillance l'a vu changer et que le
    /// chemin affiché qui l'a suivi en diffère : si la relecture ne trouve rien au chemin
    /// affiché, ou si sa surveillance y lit un autre chemin réel, l'onglet prend le chemin réel
    /// (R229).
    repli_reel: Option<PathBuf>,
    /// Vrai quand une salve de la surveillance est arrivée (appliquée, différée ou qui fait
    /// relire le dossier) depuis le dernier [`Panneau::prendre_salve`].
    salve_recue: bool,
    sommeil: Sommeil,
    tailles: TaillesDuDossier,
    /// La génération en cours, partagée avec les ouvriers pour qu'ils se taisent une fois
    /// périmés.
    courante: Arc<AtomicU64>,
    retour: Retour<Lecture>,
}

/// Une lecture en cours.
struct Chargement {
    depuis: Instant,
    /// Le dossier était déjà montré (`actualiser`, un réveil).
    relecture: bool,
    /// Les lots amassés, qui remplaceront la liste d'un bloc à la fin ; sans quoi ils s'y
    /// ajoutent à mesure.
    lus: Option<Vec<Entree>>,
}

impl Panneau {
    /// Un panneau qui ne montre encore rien ; `retour` rapporte les lectures de ses ouvriers.
    pub fn new(retour: Retour<Lecture>) -> Self {
        Self {
            emplacement: Emplacement::de(&Lieu::default()),
            historique: Historique::new(),
            du_dossier: Affichage::default(),
            tris: TrisDesLieux::default(),
            docker: VuesDeDocker::default(),
            a_plat: None,
            generation: 0,
            ouvertures: 0,
            version_du_dossier: 0,
            erreur: None,
            silence: muet::Silence::default(),
            contenu: Rc::default(),
            tout: None,
            resultats: None,
            chercheur: recherche::Chercheur::default(),
            chargement: None,
            a_choisir: Vec::new(),
            arrives: 0,
            renommer: false,
            a_renommer: None,
            renommage: None,
            renommage_perdu: None,
            dernier_choix: None,
            voir_curseur: false,
            salve_recue: false,
            sommeil: Sommeil::default(),
            tailles: TaillesDuDossier::default(),
            suivi: Suivi::default(),
            repli_reel: None,
            courante: Arc::new(AtomicU64::new(0)),
            retour,
        }
    }

    /// Les entrées montrées et la sélection.
    pub fn contenu(&self) -> Ref<'_, Contenu> {
        self.contenu.borrow()
    }

    /// Le contenu, partagé avec le modèle de la liste qui le dessine.
    pub fn partage(&self) -> Rc<RefCell<Contenu>> {
        Rc::clone(&self.contenu)
    }

    /// Fait `action` sur la sélection, avec les entrées montrées : un choix de l'utilisateur
    /// (clic, touche). Les noms encore attendus sont oubliés, et une opération lancée avant ne
    /// lui reprendra pas sa sélection (voir [`Panneau::choisir_a_l_arrivee`]) : un élément
    /// collé ou créé qui arrive ensuite n'est ni choisi ni mis en renommage.
    pub fn choisir<R>(&mut self, action: impl FnOnce(&mut Selection, &[Entree]) -> R) -> R {
        self.noter_un_geste();
        let rendu = self.contenu.borrow_mut().choisir(action);
        self.garder_le_renommage();
        rendu
    }

    /// Relit le dossier à la demande de l'utilisateur (F5, le dossier montré redemandé) : la
    /// liste affichée reste jusqu'à la fin de la lecture, puis la nouvelle la remplace d'un
    /// bloc, sélection gardée par nom. Un geste : le renommage en cours se ferme (la liaison
    /// l'a validé avant, R150).
    pub fn actualiser(&mut self) {
        self.renommage = None;
        if let Some(resultats) = &mut self.resultats {
            resultats.ne_plus_rien_tenir();
        }
        self.vouloir_ailleurs();
        self.tailles.insister();
        self.chercher_les_jeux(Quand::Toujours);
        self.lire(true, true);
        if let Some(alias) = self.docker() {
            tenus::relecture_demandee(alias, self.generation);
        }
        self.revoir_les_images();
        self.insister();
    }

    /// Relit le dossier sans geste de l'utilisateur (la surveillance qui doit tout relire, un
    /// disque parti ou revenu), comme [`Panneau::actualiser`], mais le renommage en cours reste
    /// ouvert tant que son élément est là sous le même nom (R166).
    pub fn relire(&mut self) {
        self.lire(true, true);
    }

    /// Demande à la surveillance de relire le chemin réel du dossier montré : s'il a changé,
    /// une salve le dira ([`Changement::Deplace`]). Sans attente ni lecture du disque ici.
    pub fn verifier_chemin(&self) {
        self.suivi.verifier_chemin();
    }

    /// La fenêtre est cachée : la surveillance s'arrête (sur un ouvrier), la lecture en cours
    /// se tait, et rien ne repart tout seul. La liste reste telle quelle ; la fenêtre remontrée
    /// repart d'autres onglets (`Navigation::recommencer`, `Navigation::reprendre`).
    pub fn suspendre(&mut self) {
        self.generation = nouvelle_generation();
        self.courante.store(self.generation, Ordering::Relaxed);
        self.suivi.repartir(self.generation, false);
        self.chargement = None;
        if let Some(a_plat) = &mut self.a_plat {
            a_plat.ne_plus_relire();
        }
        self.tailles.suspendre();
        if let Some(page) = self.page_montree_mut() {
            page.taire();
        }
        if let Some(corbeille) = self.corbeille_montree_mut() {
            corbeille.taire();
        }
        if let Some(recents) = self.recents_montres_mut() {
            recents.taire();
        }
        if let Some(resultats) = &mut self.resultats {
            // Même finie : une opération a pu prévoir de la relancer.
            resultats.taire(Etat::AFaire);
        }
    }

    /// Applique une réponse d'ouvrier ; vrai si la liste ou l'emplacement ont changé. Une
    /// réponse d'une autre génération est jetée (une surveillance périmée s'arrête sur un
    /// ouvrier, voir [`crate::ouvriers::Garde`]) ; les salves de la surveillance portent la
    /// génération de la lecture qui l'a armée, et valent tant qu'elle reste en place, même après
    /// les relectures qu'elle a demandées (R252).
    pub fn recevoir(&mut self, lecture: Lecture) -> bool {
        let lecture = match lecture {
            Lecture::Changements {
                generation,
                changements,
                lus,
            } => {
                if generation != self.suivi.generation() {
                    return false;
                }
                self.suivre_les_renommes(&changements);
                return self.changer(changements, lus);
            }
            Lecture::Trouvailles(trouvailles) => return self.recevoir_trouvailles(trouvailles),
            Lecture::Relus {
                recherche,
                partout,
                relus,
            } => return self.recevoir_les_relus(recherche, partout, relus),
            Lecture::Relancer { recherche } => return self.a_l_echeance(recherche),
            Lecture::EverythingLance { recherche, lance } => {
                return self.everything_est_lance(recherche, lance);
            }
            Lecture::Tailles(tailles) => return self.recevoir_les_tailles(tailles),
            Lecture::Fiches { numero, relus } => return self.recevoir_les_fiches(numero, relus),
            Lecture::Projets { numero, vus } => return self.recevoir_les_projets(numero, vus),
            Lecture::Corbeille { numero, quoi } => {
                return self.recevoir_de_la_corbeille(numero, quoi);
            }
            Lecture::Recents { numero, relus } => return self.recevoir_les_recents(numero, relus),
            Lecture::RedemanderLesFiches => {
                self.redemander_les_fiches();
                return false;
            }
            Lecture::PrendreLeReleve => return self.prendre_le_releve_attendu(),
            Lecture::MesurerLesDossiers { panneau } => {
                self.a_l_heure_des_tailles(panneau);
                return false;
            }
            autre if autre.generation() != self.generation => return false,
            Lecture::Surveillance { garde, .. } => return self.armer(garde),
            Lecture::PlaceAilleurs { place, .. } => return self.recevoir_la_place(place),
            Lecture::RelireAPlat { .. } => {
                self.relire_a_plat();
                return false;
            }
            autre => autre,
        };
        let Some(chargement) = self.chargement.as_mut() else {
            return false;
        };
        match lecture {
            // Le dossier montré, tel que le disque l'écrit : l'emplacement est toujours le pas
            // actuel de l'historique.
            Lecture::Emplacement { chemin, .. } => {
                // Écrit autrement (un nom court) : c'est ce nom-là que son affichage retient.
                let relecture = chargement.relecture;
                let ici = self.dossier_de_l_onglet();
                if !relecture && !ici.is_some_and(|ici| chemin::memes_composants(ici, &chemin)) {
                    self.prendre_l_affichage(&chemin);
                }
                self.corriger_le_chemin(chemin);
            }
            Lecture::Lot {
                tri, mut entrees, ..
            } => {
                // Le tri a pu changer pendant la lecture : le lot se range selon le tri actuel.
                if tri != self.du_dossier.tri {
                    trier(&mut entrees, &self.du_dossier.tri);
                }
                if let Some(lus) = &mut chargement.lus {
                    fusionner(lus, entrees, &self.du_dossier.tri);
                } else {
                    self.erreur = None;
                    let mut entrees = self.sans_les_caches(entrees);
                    self.completer_les_tailles(&mut entrees);
                    self.ajouter(entrees);
                    self.liste_changee();
                }
            }
            // Elle ne se dit que si elle dure.
            Lecture::HoteJoint { .. } => {
                return self.attente_d_ailleurs() == Some(Duration::ZERO);
            }
            Lecture::DepartAilleurs { lieu, .. } => return self.prendre_le_depart(lieu),
            Lecture::FinAilleurs { resultat, .. } => return self.finir_ailleurs(resultat),
            Lecture::Telephones { resultat, .. } => return self.recevoir_les_telephones(resultat),
            Lecture::Docker { resultat, .. } => return self.finir_docker(resultat),
            Lecture::Fin {
                resultat, bilan, ..
            } => {
                let (relue, lus) = (chargement.relecture, chargement.lus.take());
                let duree = chargement.depuis.elapsed();
                self.chargement = None;
                self.version_du_dossier += 1;
                if let Some(a_plat) = &mut self.a_plat {
                    a_plat.lu(bilan, duree);
                }
                // Le chemin affiché qui a suivi un déplacement ne mène pas au dossier (une
                // jonction du même nom que lui, R229) : l'onglet prend son chemin réel.
                if let (Err(ErreurListe::Introuvable), Some(reel)) =
                    (&resultat, self.repli_reel.take())
                    && let Some(affiche) = self.dossier_de_l_onglet().map(Path::to_path_buf)
                {
                    return self.chemin_deplace(&affiche, &reel);
                }
                if resultat == Err(ErreurListe::Introuvable) && self.attendre_la_surveillance() {
                    return false;
                }
                if let Err(erreur) = resultat
                    && self.quitter_un_depart_perdu(erreur)
                {
                    return true;
                }
                match resultat {
                    Ok(()) => {
                        self.erreur = None;
                        self.dossier_lu();
                        self.suivi.trouve();
                        if let Some(lus) = lus {
                            self.prendre_la_relecture(lus);
                        }
                        if relue {
                            // La liste a changé de toute façon.
                            let _ = self.reposer();
                        }
                        self.poursuivre_la_recherche();
                    }
                    Err(ErreurListe::NeRepondPas) if self.garder_la_liste() => {}
                    Err(e) => {
                        self.erreur = Some(e);
                        self.oublier_la_lecture();
                        self.perdre_les_sous_dossiers();
                        self.composer(Apport::Dossier(Vec::new()));
                    }
                }
                self.liste_changee();
                match self.suivi.apres_lecture() {
                    Apres::Relire => self.tout_relire(),
                    Apres::Appliquer((changements, lus))
                        if self.erreur.is_none() && !changements.is_empty() =>
                    {
                        self.changer(changements, lus);
                    }
                    Apres::Appliquer(_) => {}
                }
                self.mesurer_apres_la_lecture();
            }
            Lecture::Surveillance { .. }
            | Lecture::PlaceAilleurs { .. }
            | Lecture::Changements { .. }
            | Lecture::RelireAPlat { .. }
            | Lecture::Relus { .. }
            | Lecture::Relancer { .. }
            | Lecture::EverythingLance { .. }
            | Lecture::Tailles(_)
            | Lecture::Fiches { .. }
            | Lecture::Projets { .. }
            | Lecture::Corbeille { .. }
            | Lecture::Recents { .. }
            | Lecture::RedemanderLesFiches
            | Lecture::PrendreLeReleve
            | Lecture::MesurerLesDossiers { .. }
            | Lecture::Trouvailles(_) => {
                unreachable!("traitées plus haut")
            }
        }
        true
    }

    /// Une relecture finie remplace la liste d'un bloc.
    fn prendre_la_relecture(&mut self, mut lus: Vec<Entree>) {
        self.completer_les_tailles(&mut lus);
        let anciennes = self.composer(Apport::Dossier(lus));
        let (mut contenu, tri) = (self.contenu.borrow_mut(), self.tri_montre());
        EnPlace::apres_la_relecture(&anciennes, &mut contenu, &tri);
    }

    /// Fait `f` sur tout le dossier lu, recherche ou non.
    fn dans_le_dossier<R>(&self, f: impl FnOnce(&[Entree]) -> R) -> R {
        #[cfg(test)]
        tests::PARCOURS.set(tests::PARCOURS.get() + 1);
        let contenu = self.contenu.borrow();
        f(self.tout.as_deref().unwrap_or(contenu.entrees()))
    }

    #[cfg(test)]
    pub fn generation_de_la_surveillance(&self) -> u64 {
        self.suivi.generation()
    }

    /// Vrai si le dossier a changé sur le disque (une salve est arrivée) depuis le dernier
    /// appel : l'espace libre de son disque a pu changer aussi, même si la liste montrée ne
    /// change qu'après une relecture.
    pub fn prendre_salve(&mut self) -> bool {
        mem::take(&mut self.salve_recue)
    }

    /// Vrai tant que la lecture du dossier n'est pas finie, que l'onglet attend ce que dira
    /// sa surveillance d'un dossier que sa relecture n'a pas trouvé (R252), ou que les pages ne se
    /// sont pas laissé lire.
    pub fn lit_encore(&self) -> bool {
        self.chargement.is_some()
            || self.suivi.attend()
            || self.page_montree().is_some_and(PageMontree::attendue)
            || (self.corbeille_montree()).is_some_and(CorbeilleMontree::lit_encore)
    }

    /// Montre `lieu`, dans l'affichage que ce dossier retient, et plus à plat : liste, sélection,
    /// défilement et erreur repartent de zéro, puis la lecture et la recherche partent. L'utilisateur y va : un hôte
    /// distant se joint. Son choix n'est pas un geste : il est attendu, et se fait à mesure que ses éléments apparaissent.
    fn ouvrir(&mut self, lieu: Lieu) {
        self.ouvertures += 1;
        self.repli_reel = None;
        self.tailles.oublier();
        self.renommage = None;
        self.erreur = None;
        self.oublier_la_lecture();
        self.tout = None;
        self.contenu.borrow_mut().recommencer();
        self.oublier_les_attendus();
        self.prendre_le_lieu(lieu);
        self.vouloir_ailleurs();
        self.voir_curseur = false;
        self.lire(false, true);
        self.demander();
        self.liste_changee();
    }

    /// L'onglet est à `lieu`, dans l'affichage qui lui revient ; rien ne s'y lit encore.
    fn prendre_le_lieu(&mut self, lieu: Lieu) {
        if let Some(page) = &lieu.page {
            self.du_dossier = self.tris.affichage(page);
        } else if lieu.ailleurs.is_some() {
            self.du_dossier = affichage_d_ailleurs();
        } else {
            self.prendre_l_affichage(&lieu.chemin);
        }
        self.emplacement = Emplacement::de(&lieu);
        self.a_plat = None;
        self.sommeil.oublier();
        self.resultats = lieu.recherche.map(Resultats::de);
        self.a_choisir = lieu.choix;
    }

    /// Lance la lecture de l'emplacement sous une génération neuve : les réponses de la
    /// lecture précédente seront jetées, et ses ouvriers se taisent. `rearmer` : la
    /// surveillance repart avec elle (l'ancienne s'arrête sur un ouvrier, la nouvelle est armée
    /// avant la lecture) ; sinon, celle en place reste, et ses salves comptent encore (R252).
    /// Une page n'est pas un dossier ([`Panneau::lire_la_page`]), la corbeille
    /// ([`Panneau::lire_la_corbeille`]) et les Récents ([`Panneau::lire_les_recents`]) non plus ; un lieu distant ne se
    /// lit pas sur ce PC ([`Panneau::lire_ailleurs`]).
    fn lire(&mut self, relecture: bool, rearmer: bool) {
        self.poser_le_jour(jour::aujourd_hui());
        self.generation = nouvelle_generation();
        self.courante.store(self.generation, Ordering::Relaxed);
        let dossier = match &self.emplacement {
            Emplacement::Dossier(dossier) => dossier.clone(),
            Emplacement::Page(_) => return self.lire_la_page(),
            Emplacement::Corbeille(_) => return self.lire_la_corbeille(),
            Emplacement::Recents(_) => return self.lire_les_recents(),
            Emplacement::Ailleurs(_) => return self.lire_ailleurs(relecture),
        };
        if rearmer {
            self.suivi.repartir(self.generation, relecture);
        } else {
            self.suivi.garder();
        }
        if let Some(a_plat) = &mut self.a_plat {
            a_plat.ne_plus_relire();
        }
        let d_un_bloc = relecture && !self.se_relit_a_mesure();
        self.chargement = Some(Chargement {
            depuis: Instant::now(),
            relecture,
            lus: d_un_bloc.then(Vec::new),
        });
        let demande = DemandeLecture {
            chemin: dossier,
            voir_caches: caches::montres(),
            tri: self.du_dossier.tri,
            generation: self.generation,
            surveiller: rearmer,
            a_plat: self.a_plat(),
            limite: limite_a_plat(),
            d_un_bloc: self.a_plat() && d_un_bloc,
        };
        lire_dossier(demande, self.courante.clone(), self.retour.clone());
    }
}

impl Drop for Panneau {
    /// Un onglet fermé fait taire ses ouvriers (aucune génération ne vaut 0) ; sa surveillance
    /// s'arrête sur un ouvrier.
    fn drop(&mut self) {
        self.courante.store(0, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests;
