//! La recherche d'un onglet (Ctrl+F) : ses gestes, ce qu'elle demande à Everything et ce qu'elle en
//! reçoit. Son état est dans [`Resultats`], ce que la liste en montre dans `composition.rs`.
//!
//! Le dossier même se filtre sur place, tout de suite ; les étages arrivent ensuite. Un onglet caché ou
//! endormi ne demande rien : sa recherche part à son retour.

use std::path::Path;

use recif_core::famille::Famille;
use recif_core::requete::{Portee, Recherche};
use recif_core::tri::trier;
use recif_sys::liste::ErreurListe;

use super::Panneau;
use super::composition::Apport;
use super::resultats::{Etat, Resultats};
use crate::caches;
use crate::exterieur;
use crate::ouvriers::recherche::{DemandeRecherche, Trouvailles};
use crate::ouvriers::{Lecture, nouvelle_generation};

/// Ce qui reste d'une recherche à l'autre d'un onglet.
pub(super) struct Chercheur {
    /// L'onglet est derrière un autre : il ne cherche rien.
    cache: bool,
    /// Le numéro du fil qui lit ses dossiers.
    fil: u64,
}

impl Default for Chercheur {
    fn default() -> Self {
        Self {
            cache: false,
            fil: nouvelle_generation(),
        }
    }
}

impl Panneau {
    /// Ouvre la recherche (Ctrl+F), vide : rien n'est caché. Un geste (R165).
    pub fn ouvrir_recherche(&mut self) {
        self.noter_un_geste();
        self.resultats.get_or_insert_default();
    }

    /// Cherche `recherche`. Un geste (R165). Une autre que celle d'avant montre ses premiers résultats :
    /// la liste revient en haut, même si un élément est choisi plus bas (R961).
    pub fn chercher(&mut self, recherche: Recherche) {
        self.noter_un_geste();
        let resultats = self.resultats.get_or_insert_default();
        if *resultats.recherche() == recherche {
            return;
        }
        resultats.changer(recherche, caches::montres());
        self.composer(Apport::Recherche);
        self.liste_changee();
        self.contenu.borrow_mut().defilement.haut = 0.0;
        self.sommeil.remonter();
        self.demander();
        // Vidée, elle n'est plus à attendre.
        if self.reposer() {
            self.liste_changee();
        }
    }

    /// Vrai si la recherche ne sort pas d'ici : « Partout » ne trouverait rien de ce que garde la corbeille, et
    /// montrerait les disques de ce PC dans un lieu distant.
    pub fn ne_cherche_qu_ici(&self) -> bool {
        self.montre_la_corbeille() || self.ailleurs().is_some()
    }

    /// Cherche le même texte ici ou partout, avec les mêmes filtres ; rien si la recherche est fermée, ni « Partout » là
    /// où elle n'en sort pas ([`Self::ne_cherche_qu_ici`]).
    pub fn porter_la_recherche(&mut self, portee: Portee) {
        if self.ne_cherche_qu_ici() && portee == Portee::Partout {
            return;
        }
        if let Some(recherche) = self.recherche().cloned() {
            self.chercher(Recherche {
                portee,
                ..recherche
            });
        }
    }

    /// Allume ou éteint le filtre de `famille` ; rien si la recherche est fermée.
    pub fn basculer_le_filtre(&mut self, famille: Famille) {
        if let Some(mut recherche) = self.recherche().cloned() {
            recherche.filtres.basculer(famille);
            self.chercher(recherche);
        }
    }

    /// Cherche ce texte, dans la même portée et avec les mêmes filtres.
    pub fn filtrer(&mut self, texte: &str) {
        let recherche = self.recherche().cloned().unwrap_or_default();
        self.chercher(Recherche {
            texte: texte.to_owned(),
            ..recherche
        });
    }

    /// Une lettre tapée dans la liste (R836) : elle s'ajoute à la recherche, ouverte au besoin.
    pub fn ecrire_dans_la_recherche(&mut self, c: char) {
        let mut texte = (self.recherche()).map_or_else(String::new, |r| r.texte.clone());
        texte.push(c);
        self.filtrer(&texte);
    }

    /// Vrai si la recherche n'a qu'un résultat : Entrée l'ouvre (R838). Le dossier même, une fois lu,
    /// suffit à le dire ; au-delà, elle doit être finie. Un champ vide n'a pas de résultat, même dans un
    /// dossier d'un seul élément.
    pub fn un_seul_resultat(&self) -> bool {
        let Some(resultats) = self.resultats.as_ref().filter(|r| r.demande()) else {
            return false;
        };
        let contenu = self.contenu.borrow();
        let ailleurs: usize = resultats.etages().iter().map(|e| e.entrees.len()).sum();
        let seul = contenu.entrees().len() == 1 && resultats.etat() == Etat::Finie;
        if resultats.partout() {
            seul
        } else {
            !self.lit_encore() && (seul || contenu.entrees().len() - ailleurs == 1)
        }
    }

    /// Ferme la recherche : tout le dossier revient.
    pub fn fermer_recherche(&mut self) {
        let montrait = self.resultats.take().is_some_and(|r| r.actifs());
        if montrait {
            self.composer(Apport::Recherche);
        }
        if self.reposer() || montrait {
            self.liste_changee();
        }
    }

    /// Ce que l'onglet cherche ; `None` si la recherche est fermée.
    pub fn recherche(&self) -> Option<&Recherche> {
        self.resultats.as_ref().map(Resultats::recherche)
    }

    /// L'état de la recherche ; `None` si elle est fermée.
    pub fn resultats(&self) -> Option<&Resultats> {
        self.resultats.as_ref()
    }

    /// La liste montre « Partout » : elle n'est celle d'aucun dossier.
    pub fn en_partout(&self) -> bool {
        self.resultats.as_ref().is_some_and(Resultats::partout)
    }

    /// Le nom d'un élément montré peut être un chemin, depuis le dossier montré ou entier.
    pub fn noms_en_chemins(&self) -> bool {
        self.a_plat()
            || self.dossier().is_none()
            || self.resultats.as_ref().is_some_and(Resultats::actifs)
    }

    /// Le dossier du seul élément choisi dans « Partout » ou sur une page, où la liste ne dit pas toujours
    /// où il est.
    pub fn dossier_du_resultat_choisi(&self) -> Option<String> {
        let contenu = self.contenu();
        let choisi = contenu.selection.seul_choisi(contenu.entrees());
        let choisi = choisi.filter(|_| self.dossier().is_none())?;
        let dossier = contenu.entrees()[choisi].sous_dossier()?;
        let montre = exterieur::avec(|e| e.chemin_montre(Path::new(dossier)));
        Some(montre.to_string_lossy().into_owned())
    }

    /// Pourquoi la liste est vide, si le dossier ne se lit pas ; « Partout » n'en dit rien.
    pub fn erreur_montree(&self) -> Option<ErreurListe> {
        self.erreur.filter(|_| !self.en_partout())
    }

    /// Vrai tant que la recherche n'a pas tout rendu.
    pub fn cherche_encore(&self) -> bool {
        (self.resultats.as_ref()).is_some_and(|r| r.etat() == Etat::EnCours)
    }

    /// Le nombre d'entrées de tout le dossier, quand la recherche en cache une partie et ne montre rien
    /// d'ailleurs (la barre d'état dit « 3 résultats sur 54 ») ; `None` sinon.
    pub fn total_du_dossier(&self) -> Option<usize> {
        let ailleurs = (self.resultats.as_ref())
            .is_some_and(|r| r.partout() || r.etages().iter().any(|e| !e.entrees.is_empty()));
        let dossier = self.tout.as_ref().filter(|_| !ailleurs);
        dossier.map(Vec::len)
    }

    /// Demande ce qui est cherché, à la place de la demande d'avant ; ce qui est montré reste jusqu'à la
    /// réponse. À plat, « Ici » montre déjà les sous-dossiers, et ni une page ni la corbeille n'en ont ; elle
    /// ne cherche rien dans un dossier qui ne se lit pas.
    pub(super) fn demander(&mut self) {
        self.demander_a_everything(false);
    }

    /// Comme [`Self::demander`], même à un Everything qui vient de rester muet.
    pub(super) fn insister(&mut self) {
        self.demander_a_everything(true);
    }

    fn demander_a_everything(&mut self, insister: bool) {
        let fil = self.chercheur.fil;
        let absent = self.chercheur.cache || self.dort() || self.erreur_montree().is_some();
        let (tri, dossier) = (self.tri(), self.dossier().map(Path::to_path_buf));
        let sans_etage = self.a_plat() || self.dossier_de_l_onglet().is_none();
        let Some(resultats) = &mut self.resultats else {
            return;
        };
        if !resultats.demande() || sans_etage && !resultats.partout() {
            return resultats.ne_rien_demander();
        }
        if absent {
            return resultats.taire(Etat::AFaire);
        }
        resultats.taire(Etat::EnCours);
        let (onglet, generation, courante) = resultats.adresse();
        let demande = DemandeRecherche {
            onglet,
            fil,
            generation,
            insister,
            courante,
            recherche: resultats.recherche().clone(),
            dossier,
            voir_caches: caches::montres(),
            tri,
        };
        let retour = self.retour.clone();
        exterieur::avec(|e| {
            e.chercher(demande, move |trouvailles| {
                retour(Lecture::Trouvailles(trouvailles));
            });
        });
    }

    /// La recherche qui attendait part.
    pub(super) fn poursuivre_la_recherche(&mut self) {
        if (self.resultats.as_ref()).is_some_and(|r| r.etat() == Etat::AFaire) {
            self.demander();
        }
    }

    /// La recherche en cours s'arrête : elle repartira avec l'onglet.
    pub(super) fn suspendre_la_recherche(&mut self) {
        if let Some(resultats) = self.resultats.as_mut().filter(|r| !r.close()) {
            resultats.taire(Etat::AFaire);
        }
    }

    /// Le dossier ne se lit pas : ce qui venait de ses sous-dossiers s'en va, et se cherchera quand il
    /// reviendra.
    pub(super) fn perdre_les_sous_dossiers(&mut self) {
        let ici = |r: &&mut Resultats| r.recherche().portee == Portee::Ici;
        if let Some(resultats) = self.resultats.as_mut().filter(ici) {
            // L'erreur prend la place de toute la liste.
            let _ = resultats.vider();
            resultats.taire(Etat::AFaire);
        }
    }

    /// L'onglet est derrière un autre.
    pub(super) fn est_cache(&self) -> bool {
        self.chercheur.cache
    }

    /// L'onglet se montre, ou se cache derrière un autre. Endormi, son réveil suivra.
    pub fn se_montrer(&mut self, montre: bool) {
        let etait_cache = std::mem::replace(&mut self.chercheur.cache, !montre);
        if montre && etait_cache {
            self.verifier_la_page();
            self.verifier_les_recents();
        }
        self.surveiller_si_montre(montre);
        self.montrer_les_tailles(montre);
        if montre {
            self.poursuivre_la_recherche();
        } else {
            self.suspendre_la_recherche();
        }
    }

    /// Une réponse de la recherche ; vrai si ce que l'onglet montre a changé.
    pub(super) fn recevoir_trouvailles(&mut self, trouvailles: Trouvailles) -> bool {
        let (tri, montre) = (self.tri(), self.tri_montre());
        let generation = trouvailles.generation();
        let resultats = self.resultats.as_mut();
        let Some(resultats) = resultats.filter(|r| r.attend(generation)) else {
            return false;
        };
        let change = match trouvailles {
            Trouvailles::Etage {
                endroit,
                total,
                mut entrees,
                finie,
                ..
            } => {
                resultats.everything_repond();
                // L'ouvrier a trié selon la demande ; l'ordre de la liste a pu changer depuis.
                trier(&mut entrees, &tri);
                let pose = resultats.poser(endroit, total, entrees, &tri);
                finie && resultats.finir() || pose
            }
            Trouvailles::Sans { sans, .. } => resultats.sans_everything(sans),
            Trouvailles::Lot { entrees, .. } => {
                let neufs = resultats.recevoir_un_lot(entrees, &montre);
                self.ajouter_des_trouves(neufs);
                false
            }
            Trouvailles::Parcouru { bilan, .. } => resultats.finir_le_parcours(bilan, &tri),
            Trouvailles::Echec { echec, .. } => {
                resultats.echouer(echec);
                false
            }
        };
        if change {
            self.recomposer();
        }
        self.relire_les_contredits();
        // Ce qui attendait la fin d'un parcours.
        self.armer_la_relance();
        if self.reposer() {
            self.liste_changee();
        }
        true
    }
}
