//! Trouver les doublons : la boîte, et la recherche qu'elle mène (R1723 à R1726). La seule de Récif qui propose de
//! jeter beaucoup de fichiers d'un coup : rien n'y est coché d'avance, un fichier de chaque groupe reste toujours, et
//! ce qui part vient d'être relu en entier par un ouvrier (`ouvriers::doublons::relecture`).

mod modele;
mod textes;

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use recif_core::apercu::Jeton;
use recif_core::chemin::meme_chemin;
use recif_core::doublons::{Garder, Groupe};
use recif_core::historique::Lieu;
use recif_sys::corbeille::PasDAccueil;
use recif_sys::liste::ErreurListe;
use recif_ui::{Doublons, FenetrePrincipale, GenreBoite, LigneDeDoublon};
use slint::{ComponentHandle, ModelRc};

use self::modele::{Bascule, Contenu, ModeleDesDoublons, Vise};
use crate::actions::chantier::{
    DesJetes, FinDesJetes, Origine, Promesse, agir_au_chantier, avec_chantier,
};
use crate::actions::{Contexte, Montre};
use crate::caches;
use crate::exterieur::{self, Exterieur};
use crate::incidents::{signaler, sur_la_boucle};
use crate::liaison::boites::Boite;
use crate::liaison::boites::outil::BoiteDOutil;
use crate::liaison::{Liaison, agir};
use crate::ouvriers::doublons::rangement::ranger;
use crate::ouvriers::doublons::relecture::{self, DeLaRelecture, DemandeDeRelecture, Refus, Relus};
use crate::ouvriers::doublons::{self as moteur, Bilan, DemandeDeDoublons, DesDoublons};
use crate::ouvriers::{lancer, nouvelle_generation};

const UN_DOSSIER: &str = "Choisis d'abord un dossier";

/// Dans le dossier choisi seul, sinon dans celui que montre la liste.
pub(super) fn refus(c: &Contexte) -> Option<&'static str> {
    (!c.dossier_seul() && !c.d_un_dossier()).then_some(UN_DOSSIER)
}

/// Ce que mène un ouvrier pour la boîte ; lâché, il s'arrête, et ce qu'il dit encore ne va nulle part.
struct Travail {
    numero: u64,
    courante: Arc<AtomicU64>,
}

impl Travail {
    fn neuf() -> (Self, Jeton) {
        let numero = nouvelle_generation();
        let courante = Arc::new(AtomicU64::new(numero));
        let jeton = Jeton::new(Arc::clone(&courante), numero);
        (Self { numero, courante }, jeton)
    }
}

impl Drop for Travail {
    fn drop(&mut self) {
        self.courante.store(0, Ordering::Release);
    }
}

thread_local! {
    static VERIFIE: Cell<bool> = const { Cell::new(false) };
}

/// La seule vérification de l'appli : deux fenêtres pourraient sinon jeter chacune le fichier que l'autre garde.
struct Seule;

impl Seule {
    fn prendre() -> Option<Self> {
        (!VERIFIE.replace(true)).then_some(Self)
    }
}

impl Drop for Seule {
    fn drop(&mut self) {
        VERIFIE.set(false);
    }
}

struct Verification {
    travail: Travail,
    /// La dernière chose qu'elle a dite.
    avance: Avance,
    /// La dernière opération demandée au chantier avant elle : une autre depuis, et tout est à relire.
    operation: Option<u64>,
    seule: Seule,
}

#[derive(Clone, Copy)]
enum Avance {
    /// Octets réglés, et à lire.
    Lecture(u64, u64),
    /// Noms revus, et à revoir.
    Controle(usize, usize),
}

/// Ce que la relecture a laissé partir, jusqu'à ce que l'opération finisse. La boîte fermée, l'opération continue.
struct Envoi {
    /// Sa marque pour le chantier, puis le numéro de l'ouvrier qui compte ce qui est parti.
    travail: Travail,
    relus: Relus,
    /// La part faite.
    part: f32,
    /// L'opération est finie, un ouvrier compte et retire de la liste ce qui n'y est plus.
    compte: bool,
    /// Ce que la recherche trouve pendant ce temps.
    trouves: Vec<Groupe>,
    _seule: Seule,
}

/// Où en est la recherche.
enum Recherche {
    Parcours { fichiers: usize },
    Lecture { faits: u64, total: u64 },
    Finie(Bilan),
    Arretee,
    Ratee(ErreurListe),
}

impl Recherche {
    fn court(&self) -> bool {
        matches!(self, Self::Parcours { .. } | Self::Lecture { .. })
    }
}

/// La boîte ouverte.
struct BoiteDoublons {
    modele: Rc<ModeleDesDoublons>,
    recherche: Recherche,
    /// L'ouvrier qui cherche.
    cherche: Option<Travail>,
    /// Pourquoi la corbeille du disque ne prend rien, la dernière fois qu'elle a répondu. Le clic le lui redemande.
    sans_accueil: Option<PasDAccueil>,
    /// L'ouvrier qui le lui demande.
    demande_l_accueil: Option<Travail>,
    /// L'utilisateur a cliqué la corbeille : ses fichiers se relisent, puis partent.
    verification: Option<Verification>,
    envoi: Option<Envoi>,
    /// Il sait que la corbeille est presque pleine, pour ce qui est coché.
    prevenu: bool,
    /// L'utilisateur tient la liste (pointeur, défilement, curseur) : rien n'y bouge.
    tenue: bool,
    message: Option<Message>,
}

/// Ce qui vient d'arriver.
struct Message {
    texte: String,
    /// Tout n'est pas allé comme demandé.
    grave: bool,
    /// Ce qu'il promet de Ctrl+Z, et ce qu'il dira quand ce ne sera plus vrai.
    promesse: Option<(Promesse, String)>,
}

/// Ouvre la boîte, et cherche dans le dossier choisi seul, sinon dans celui de la liste.
pub(super) fn chercher(liaison: &mut Liaison) {
    let choisis = liaison.choisis();
    if let [(_, true)] = &choisis[..] {
        liaison.relire_les_choisis_puis(|liaison, choisis| {
            if let [(chemin, true)] = &choisis[..] {
                ouvrir(liaison, chemin.clone());
            }
        });
    } else if let Some(dossier) = liaison.nav.panneau().dossier() {
        ouvrir(liaison, dossier.to_owned());
    }
}

fn ouvrir(liaison: &mut Liaison, dossier: PathBuf) {
    let Some(ui) = liaison.ui.upgrade().filter(|_| liaison.boite.is_none()) else {
        return;
    };
    let boite = BoiteDoublons {
        modele: Rc::new(ModeleDesDoublons::sur(dossier)),
        recherche: Recherche::Parcours { fichiers: 0 },
        cherche: None,
        sans_accueil: None,
        demande_l_accueil: None,
        verification: None,
        envoi: None,
        prevenu: false,
        tenue: false,
        message: None,
    };
    let textes = ui.global::<Doublons>();
    textes.set_titre(format!("Doublons dans « {} »", boite.modele.nom()).into());
    textes.set_portee(textes::PORTEE.into());
    textes.set_lignes(ModelRc::from(Rc::clone(&boite.modele)));
    boite.montrer(&ui);
    if liaison.ouvrir_la_boite(GenreBoite::Doublons, Box::new(boite)) {
        dans_la_boite(liaison, |boite, liaison| {
            boite.demander_l_accueil(liaison.numero);
            boite.lancer_la_recherche(liaison.numero);
        });
    }
}

/// Fait `f` sur la boîte ouverte, si c'est celle-ci, puis montre ce qui a changé.
fn dans_la_boite(liaison: &mut Liaison, f: impl FnOnce(&mut BoiteDoublons, &mut Liaison)) {
    liaison.dans_la_boite::<BoiteDoublons>(|boite, liaison| {
        f(boite, liaison);
        if let Some(ui) = liaison.ui.upgrade() {
            boite.montrer(&ui);
        }
        true
    });
}

/// De même, d'un ouvrier, dans la fenêtre `numero`.
fn revenir(numero: u64, f: impl FnOnce(&mut BoiteDoublons, &mut Liaison) + Send + 'static) {
    sur_la_boucle(
        || "la réponse d'une recherche de doublons",
        move || agir(numero, move |liaison| dans_la_boite(liaison, f)),
    );
}

/// Ce que le chantier dit de l'opération que `marque` désigne ; une boîte fermée depuis ne l'entend pas.
pub(in crate::liaison) fn suivre_les_jetes(liaison: &mut Liaison, marque: u64, quoi: DesJetes) {
    dans_la_boite(liaison, |boite, liaison| {
        boite.suivre_l_envoi(liaison.numero, marque, quoi);
    });
}

fn est_le(travail: Option<&Travail>, numero: u64) -> bool {
    travail.is_some_and(|travail| travail.numero == numero)
}

impl BoiteDoublons {
    fn montrer(&self, ui: &FenetrePrincipale) {
        let textes = ui.global::<Doublons>();
        let groupes = self.modele.groupes();
        let combien = groupes.ordre().len();
        let trouves = || textes::trouves(combien, groupes.a_gagner());
        let part = |faits: u64, total: u64| match total {
            0 => 0.0,
            _ => (faits as f64 / total as f64).clamp(0.0, 1.0) as f32,
        };
        let suite = match combien {
            0 => String::new(),
            _ => format!(" · {}", trouves()),
        };
        let mene = (self.envoi.as_ref().map(|envoi| envoi.part))
            .map(|part| (textes::EN_ROUTE.to_owned(), part))
            .or_else(|| {
                Some(match self.verification.as_ref()?.avance {
                    Avance::Lecture(faits, total) => {
                        let lus = textes::lecture(faits, total);
                        (format!("Dernière vérification… {lus}"), part(faits, total))
                    }
                    Avance::Controle(faits, total) => {
                        let avance = part(faits as u64, total as u64);
                        (textes::controle(faits, total), avance)
                    }
                })
            });
        let (etat, avance) = match (mene, &self.recherche) {
            (Some(mene), _) => mene,
            (None, Recherche::Parcours { fichiers }) => (textes::parcours(*fichiers), 0.0),
            (None, Recherche::Lecture { faits, total }) => {
                let lus = textes::lecture(*faits, *total);
                (format!("Comparaison… {lus}{suite}"), part(*faits, *total))
            }
            (None, Recherche::Arretee) => (format!("Recherche arrêtée{suite}"), -1.0),
            (None, Recherche::Ratee(e)) => (format!("{e}."), -1.0),
            (None, Recherche::Finie(_)) if combien > 0 => (trouves(), -1.0),
            (None, Recherche::Finie(_)) => ("Recherche finie".to_owned(), -1.0),
        };
        textes.set_etat(etat.into());
        textes.set_avance(avance);
        textes.set_vide(match &self.recherche {
            // Un groupe écarté n'est pas réglé.
            Recherche::Finie(_) if groupes.arrives() > 0 => match &self.message {
                Some(Message { grave: true, .. }) => "La liste est vide.".into(),
                _ => "Tout est réglé.".into(),
            },
            Recherche::Finie(bilan) => textes::aucun(bilan.fichiers).into(),
            _ => Default::default(),
        });
        textes.set_sautes(match &self.recherche {
            Recherche::Finie(bilan) => textes::sautes(bilan).into(),
            _ => Default::default(),
        });
        let coches = groupes.coches();
        let fige = self.est_figee();
        textes.set_fige(fige);
        textes.set_occupee(fige || self.recherche.court());
        textes.set_des_groupes(combien > 0);
        textes.set_des_coches(coches.fichiers > 0);
        textes.set_bouton(textes::bouton(coches).into());
        textes.set_pret(coches.fichiers > 0 && !fige);
        let refus = || {
            let refus = self.sans_accueil.filter(|_| !fige)?;
            Some((textes::sans_accueil(refus), true))
        };
        let (message, grave) = (self.message.as_ref())
            .map(|message| (message.texte.as_str(), message.grave))
            .or_else(refus)
            .unwrap_or_default();
        textes.set_message(message.into());
        textes.set_grave(grave);
    }

    fn demander_l_accueil(&mut self, fenetre: u64) {
        let (travail, _) = Travail::neuf();
        let numero = travail.numero;
        let corbeille = exterieur::avec(Exterieur::corbeille);
        let dossier = self.modele.dossier().to_owned();
        let lancement = lancer("recif-doublons-corbeille", move || {
            let accueil = corbeille.accueil(&dossier);
            revenir(fenetre, move |boite, _| {
                if est_le(boite.demande_l_accueil.as_ref(), numero) {
                    boite.demande_l_accueil = None;
                    boite.sans_accueil = accueil.err();
                }
            });
        });
        match lancement {
            Ok(()) => self.demande_l_accueil = Some(travail),
            // La relecture le demandera de toute façon.
            Err(e) => signaler(format_args!("Corbeille d'une recherche non lue : {e}")),
        }
    }

    fn lancer_la_recherche(&mut self, fenetre: u64) {
        let (travail, jeton) = Travail::neuf();
        let numero = travail.numero;
        self.cherche = Some(travail);
        let demande = DemandeDeDoublons {
            dossier: self.modele.dossier().to_owned(),
            voir_caches: caches::montres(),
            jeton,
        };
        moteur::chercher(
            demande,
            Arc::new(move |dit| {
                revenir(fenetre, move |boite, _| boite.recevoir(numero, dit));
            }),
        );
    }

    /// La recherche a dit quelque chose ; celle d'une boîte d'avant, ou arrêtée, ne compte plus.
    fn recevoir(&mut self, numero: u64, dit: DesDoublons) {
        if !est_le(self.cherche.as_ref(), numero) {
            return;
        }
        match dit {
            DesDoublons::Parcours { fichiers } => self.recherche = Recherche::Parcours { fichiers },
            DesDoublons::Lecture { faits, total } => {
                self.recherche = Recherche::Lecture { faits, total };
            }
            DesDoublons::Trouves(groupes) => self.trouver(groupes),
            DesDoublons::Fin(fin) => {
                self.cherche = None;
                self.recherche = match fin {
                    Ok(bilan) => Recherche::Finie(bilan),
                    Err(e) => Recherche::Ratee(e),
                };
            }
        }
    }

    /// Des groupes arrivent ; pendant qu'un ouvrier refait la liste, ils attendent.
    fn trouver(&mut self, groupes: Vec<Groupe>) {
        match &mut self.envoi {
            Some(envoi) if envoi.compte => envoi.trouves.extend(groupes),
            _ => self.modele.ajouter(groupes, self.tenue),
        }
    }

    fn dire(&mut self, texte: impl Into<String>, grave: bool) {
        self.message = Some(Message {
            texte: texte.into(),
            grave,
            promesse: None,
        });
    }

    /// Vrai si une vérification, ou la mise à la corbeille, fige la liste.
    fn est_figee(&self) -> bool {
        self.verification.is_some() || self.envoi.is_some()
    }

    fn tenir(&mut self, tenue: bool) {
        self.tenue = tenue;
        if !tenue {
            self.modele.trier();
        }
    }

    fn basculer(&mut self, vise: Vise) {
        if self.est_figee() {
            return;
        }
        let texte = match self.modele.basculer(vise) {
            Bascule::Faite => None,
            Bascule::SansGain => Some(textes::SANS_GAIN),
            Bascule::Refusee => Some(textes::LE_DERNIER),
        };
        self.message = None;
        if let Some(texte) = texte {
            self.dire(texte, false);
        }
        self.prevenu = false;
    }

    fn regler(&mut self, garder: Option<Garder>) {
        if !self.est_figee() {
            self.message = None;
            self.prevenu = false;
            self.modele.regler(garder);
        }
    }

    /// « Arrêter » : la vérification ou la mise à la corbeille, sinon la recherche. Ce qui est trouvé et ce qui est
    /// coché restent.
    fn arreter(&mut self) {
        if let Some(envoi) = &self.envoi {
            // Sa fin dira ce qui était déjà parti.
            let marque = envoi.travail.numero;
            agir_au_chantier(move |c| {
                c.arreter_les_doublons(marque);
                Vec::new()
            });
        } else if self.verification.take().is_some() {
            self.dire(textes::ARRETEE, false);
        } else if self.cherche.take().is_some() {
            self.recherche = Recherche::Arretee;
        }
    }

    /// Rien d'autre ne touche aux fichiers en ce moment.
    fn chantier_libre() -> bool {
        avec_chantier(|c| c.occupe()) == Some(false)
    }

    /// Le bouton de la corbeille : ce qui est coché se relit d'abord.
    fn jeter(&mut self, fenetre: u64) {
        let rien = self.modele.groupes().coches().fichiers == 0;
        if rien || self.est_figee() {
            return;
        }
        if !Self::chantier_libre() {
            self.dire(textes::OCCUPE, true);
            return;
        }
        let Some(seule) = Seule::prendre() else {
            self.dire(textes::DEJA, true);
            return;
        };
        self.message = None;
        self.relire(fenetre, seule);
    }

    /// Relit ce qui est coché.
    fn relire(&mut self, fenetre: u64, seule: Seule) {
        let (travail, jeton) = Travail::neuf();
        let numero = travail.numero;
        self.verification = Some(Verification {
            travail,
            avance: Avance::Lecture(0, 0),
            operation: Self::derniere_operation(),
            seule,
        });
        #[cfg(test)]
        RELECTURES.set(RELECTURES.get() + 1);
        let demande = DemandeDeRelecture {
            dossier: self.modele.dossier().to_owned(),
            groupes: self.modele.groupes().clone(),
            corbeille: exterieur::avec(Exterieur::corbeille),
            prevenu: self.prevenu,
            jeton,
        };
        relecture::relire(
            demande,
            Arc::new(move |dit| {
                revenir(fenetre, move |boite, liaison| {
                    boite.recevoir_la_relecture(liaison.numero, numero, dit);
                });
            }),
        );
    }

    fn recevoir_la_relecture(&mut self, fenetre: u64, numero: u64, dit: DeLaRelecture) {
        let elle = |v: &&mut Verification| v.travail.numero == numero;
        let Some(verification) = self.verification.as_mut().filter(elle) else {
            return;
        };
        let fin = match dit {
            DeLaRelecture::Avance { faits, total } => {
                verification.avance = Avance::Lecture(faits, total);
                return;
            }
            DeLaRelecture::Controle { faits, total } => {
                verification.avance = Avance::Controle(faits, total);
                return;
            }
            DeLaRelecture::Fin(fin) => fin,
        };
        let Some(Verification {
            operation, seule, ..
        }) = self.verification.take()
        else {
            return;
        };
        self.sans_accueil = match fin {
            Err(Refus::Corbeille(refus)) => Some(refus),
            _ => None,
        };
        match fin {
            Err(refus) => {
                self.prevenu = refus == Refus::PresquePleine;
                self.dire(textes::refus(refus), true);
            }
            Ok(_) if !Self::chantier_libre() => {
                self.dire(textes::OCCUPE, true);
            }
            // Une opération a pu changer ce qui vient d'être lu.
            Ok(_) if Self::derniere_operation() != operation => self.relire(fenetre, seule),
            Ok(relus) => self.envoyer(fenetre, relus, seule),
        }
    }

    fn derniere_operation() -> Option<u64> {
        avec_chantier(|c| c.derniere_demandee())
    }

    /// Ce qui vient d'être relu part, d'une seule opération.
    fn envoyer(&mut self, fenetre: u64, mut relus: Relus, seule: Seule) {
        let cibles = std::mem::take(&mut relus.cibles);
        let garants = std::mem::take(&mut relus.garants);
        let (travail, _) = Travail::neuf();
        let marque = travail.numero;
        self.envoi = Some(Envoi {
            travail,
            relus,
            part: 0.0,
            compte: false,
            trouves: Vec::new(),
            _seule: seule,
        });
        if cibles.is_empty() {
            self.compter(fenetre, None);
            return;
        }
        let origine = Origine::de(fenetre, Montre::Dossier);
        agir_au_chantier(move |c| c.jeter_des_doublons(origine, cibles, garants, marque));
    }

    /// L'opération avance, ou finit : un ouvrier compte alors ce qui est vraiment parti.
    fn suivre_l_envoi(&mut self, fenetre: u64, marque: u64, quoi: DesJetes) {
        let elle = |envoi: &&mut Envoi| envoi.travail.numero == marque;
        let Some(envoi) = self.envoi.as_mut().filter(elle) else {
            return;
        };
        match quoi {
            DesJetes::Avance(part) => envoi.part = part,
            DesJetes::Fin(fin) => self.compter(fenetre, Some(fin)),
        }
    }

    /// Un ouvrier compte ce qui est parti, et le retire d'une copie de la liste, avec les groupes écartés. Des
    /// dizaines de milliers de chemins se lâchent là aussi. `fin` : rien si aucune opération n'est partie.
    fn compter(&mut self, fenetre: u64, fin: Option<Arc<FinDesJetes>>) {
        let Some(envoi) = &mut self.envoi else {
            return;
        };
        envoi.compte = true;
        let marque = envoi.travail.numero;
        let relus = std::mem::take(&mut envoi.relus);
        let mut reste = self.modele.copie();
        let tenue = self.tenue;
        #[cfg(test)]
        let panique = COMPTE_EN_PANIQUE.take();
        let compter = move || {
            #[cfg(test)]
            assert!(!panique, "voulue par l'essai");
            let mut compte = textes::Fin {
                ecartes: relus.ecartes.len(),
                trop_longs: relus.trop_longs,
                ..textes::Fin::default()
            };
            if let Some(fin) = &fin {
                compte.rangement = ranger(&relus.partants, &fin.bilan);
                compte.erreur = fin.bilan.erreurs.first().cloned();
                compte.avis = fin.avis.clone();
                compte.arretee = fin.bilan.annulee;
            }
            reste.retirer(&relus.ecartes, &compte.rangement.partis);
            if !tenue {
                reste.trier();
            }
            (compte, fin.map(|fin| fin.promesse), reste)
        };
        let ouvrier = move || {
            let compte = catch_unwind(AssertUnwindSafe(compter)).ok();
            if compte.is_none() {
                signaler("Doublons : panique, ce qui est parti n'est pas compté");
            }
            revenir(fenetre, move |boite, _| {
                boite.recevoir_le_compte(marque, compte);
            });
        };
        if let Err(e) = lancer("recif-doublons-partis", ouvrier) {
            signaler(format_args!("Doublons jetés non comptés : {e}"));
            self.recevoir_le_compte(marque, None);
        }
    }

    /// La boîte dit ce qui est parti, et n'en montre plus rien. `None` : le compte a échoué, la liste reste.
    fn recevoir_le_compte(
        &mut self,
        marque: u64,
        compte: Option<(textes::Fin, Option<Promesse>, Contenu)>,
    ) {
        if !est_le(self.envoi.as_ref().map(|envoi| &envoi.travail), marque) {
            return;
        }
        self.prevenu = false;
        let Some((compte, promesse, reste)) = compte else {
            self.finir_l_envoi();
            self.dire(textes::PAS_COMPTES, true);
            return;
        };
        lacher(self.modele.remplacer(reste));
        self.finir_l_envoi();
        let promesse = promesse.filter(tient);
        self.dire(compte.texte(promesse.is_some()), compte.est_grave());
        if let Some(message) = &mut self.message {
            message.promesse = promesse.map(|promesse| (promesse, compte.texte(false)));
        }
    }

    /// L'envoi ne fige plus la liste : elle prend ce que la recherche a trouvé pendant qu'il se comptait.
    fn finir_l_envoi(&mut self) {
        if let Some(envoi) = self.envoi.take()
            && !envoi.trouves.is_empty()
        {
            self.modele.ajouter(envoi.trouves, self.tenue);
        }
        // Lâchée depuis, la liste attendait de se ranger.
        if !self.tenue {
            self.modele.trier();
        }
    }

    /// Montre ce fichier derrière la boîte, choisi dans son dossier : l'onglet montré s'il y est déjà, sinon un neuf.
    fn montrer_l_emplacement(&self, liaison: &mut Liaison, vise: Vise) {
        let Some(chemin) = self.modele.chemin(vise) else {
            return;
        };
        let (Some(dossier), Some(nom)) = (chemin.parent(), chemin.file_name()) else {
            return;
        };
        let panneau = liaison.nav.panneau_mut();
        let cherche = panneau.resultats().is_some_and(|r| r.actifs());
        let deja = |montre: &Path| !cherche && meme_chemin(montre, dossier);
        let choisi = panneau.dossier().is_some_and(deja)
            && panneau.choisir_a_l_arrivee(vec![nom.to_owned()], false, Instant::now());
        if !choisi {
            liaison.nav.nouvel_onglet_a(Lieu {
                choix: vec![nom.to_owned()],
                ..Lieu::sur(dossier.to_owned())
            });
        }
        liaison.montrer();
    }
}

/// Vrai si Ctrl+Z fera ce que `promesse` disait.
fn tient(promesse: &Promesse) -> bool {
    avec_chantier(|c| c.tient(promesse)).unwrap_or_default()
}

/// Le journal a pu changer, d'ici ou d'une autre fenêtre : la boîte ne promet plus Ctrl+Z s'il ferait autre chose.
pub(in crate::liaison) fn corriger_la_promesse(liaison: &mut Liaison) {
    liaison.dans_la_boite::<BoiteDoublons>(|boite, liaison| {
        if let Some(message) = &mut boite.message
            && let Some((_, sinon)) = message.promesse.take_if(|(promesse, _)| !tient(promesse))
        {
            message.texte = sinon;
            if let Some(ui) = liaison.ui.upgrade() {
                boite.montrer(&ui);
            }
        }
        true
    });
}

/// Des milliers de groupes se lâchent sur un ouvrier.
fn lacher(contenu: Contenu) {
    if let Err(e) = lancer("recif-doublons-lacher", move || drop(contenu)) {
        signaler(format_args!(
            "Doublons lâchés sur le fil de l'interface : {e}"
        ));
    }
}

impl BoiteDOutil for BoiteDoublons {
    /// Tout s'arrête ; des milliers de groupes se lâchent sur un ouvrier.
    fn fermer(self: Box<Self>, liaison: &mut Liaison) {
        if let Some(ui) = liaison.ui.upgrade() {
            ui.global::<Doublons>().set_lignes(ModelRc::default());
        }
        lacher(self.modele.remplacer(Contenu::default()));
    }

    /// Elle a son dossier à elle : la liste derrière peut en montrer un autre.
    fn suivre(&mut self, _: &mut Liaison) -> bool {
        true
    }
}

/// Ce qu'un geste fait à la boîte.
type Geste = Box<dyn FnOnce(&mut BoiteDoublons, &mut Liaison)>;

pub(super) fn brancher(ui: &FenetrePrincipale, numero: u64) {
    let faire = move |f: Geste| {
        agir(numero, move |liaison| dans_la_boite(liaison, f));
    };
    let sur_la_ligne = move |ligne: &LigneDeDoublon,
                             f: fn(&mut BoiteDoublons, &mut Liaison, Vise)| {
        if let Some(vise) = Vise::de(ligne) {
            faire(Box::new(move |boite, liaison| f(boite, liaison, vise)));
        }
    };
    let textes = ui.global::<Doublons>();
    textes.on_basculer(move |ligne| sur_la_ligne(&ligne, |boite, _, vise| boite.basculer(vise)));
    textes.on_ouvrir(move |ligne| {
        sur_la_ligne(&ligne, |boite, liaison, vise| {
            boite.montrer_l_emplacement(liaison, vise);
        });
    });
    textes.on_garder(move |recent| {
        let garder = if recent {
            Garder::Recent
        } else {
            Garder::Ancien
        };
        faire(Box::new(move |boite, _| boite.regler(Some(garder))));
    });
    textes.on_tout_decocher(move || faire(Box::new(|boite, _| boite.regler(None))));
    textes.on_tenir(move |tenue| faire(Box::new(move |boite, _| boite.tenir(tenue))));
    textes.on_arreter(move || faire(Box::new(|boite, _| boite.arreter())));
    textes.on_jeter(move || faire(Box::new(|boite, liaison| boite.jeter(liaison.numero))));
}

/// Ce que l'outil attend encore d'un ouvrier.
pub(super) fn attente(liaison: &Liaison) -> Option<&'static str> {
    let Some(Boite::Outil(boite)) = &liaison.boite else {
        return None;
    };
    let boite = (&**boite as &dyn std::any::Any).downcast_ref::<BoiteDoublons>()?;
    if boite.cherche.is_some() || boite.demande_l_accueil.is_some() {
        return Some("la recherche des doublons");
    }
    // L'opération elle-même est au chantier : un essai peut la retenir.
    let compte = boite.envoi.as_ref().is_some_and(|envoi| envoi.compte);
    (boite.verification.is_some() || compte).then_some("la vérification des doublons")
}

/// Un rendu montre la recherche au milieu de ses lectures, `part` faite ; faux si la boîte n'est pas ouverte.
pub(crate) fn montrer_en_cours(numero: u64, part: f64) -> bool {
    let ouverte = Rc::new(Cell::new(false));
    let vue = Rc::clone(&ouverte);
    agir(numero, move |liaison| {
        dans_la_boite(liaison, |boite, _| {
            let total: u64 = 6 << 30;
            let faits = (total as f64 * part) as u64;
            boite.recherche = Recherche::Lecture { faits, total };
            vue.set(true);
        });
    });
    ouverte.get()
}

/// Une autre fenêtre vérifie ses doublons, tant que ce qui est rendu vit.
#[cfg(test)]
pub(crate) fn verifier_ailleurs_pour_un_essai() -> impl Drop {
    Seule::prendre().unwrap()
}

#[cfg(test)]
thread_local! {
    static RELECTURES: Cell<usize> = const { Cell::new(0) };
    static COMPTE_EN_PANIQUE: Cell<bool> = const { Cell::new(false) };
}

/// Le prochain ouvrier qui comptera ce qui est parti paniquera.
#[cfg(test)]
pub(crate) fn paniquer_au_compte_pour_un_essai() {
    COMPTE_EN_PANIQUE.set(true);
}

/// Combien de vérifications sont parties sur ce fil.
#[cfg(test)]
pub(crate) fn relectures_pour_un_essai() -> usize {
    RELECTURES.get()
}

/// La recherche trouve encore ces groupes.
#[cfg(test)]
pub(crate) fn trouver_pour_un_essai(numero: u64, groupes: Vec<Groupe>) {
    agir(numero, move |liaison| {
        dans_la_boite(liaison, |boite, _| boite.trouver(groupes));
    });
}

/// Un ouvrier compte ce qui est parti : sa réponse n'est pas encore lue.
#[cfg(test)]
pub(crate) fn se_compte_pour_un_essai(numero: u64) -> bool {
    let compte = Rc::new(Cell::new(false));
    let vu = Rc::clone(&compte);
    agir(numero, move |liaison| {
        dans_la_boite(liaison, |boite, _| {
            vu.set(boite.envoi.as_ref().is_some_and(|envoi| envoi.compte));
        });
    });
    compte.get()
}
