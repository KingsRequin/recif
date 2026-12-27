//! L'aperçu d'un élément distant (R2217). Il commence par ce que la liste en sait : le panneau en dit le nom, la taille, la date et
//! les droits, sans rien demander. D'un serveur, un bouton charge le reste ; d'un téléphone, il vient seul. Le contenu arrive dans
//! une copie temporaire ([`Cache`]), que les lecteurs de l'aperçu lisent comme un fichier de ce PC.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use recif_core::apercu::{Element, Genre as GenreDApercu, Jeton, Sujet, genre_de};
use recif_core::disposition::Cote;
use recif_core::distant::apercu::{ALire, LIEN_CASSE, a_lire};
use recif_core::distant::{EntreeDistante, Genre, LieuDistant, NomDistant, Panne};
use recif_core::format::taille_lisible;

use super::{Liaison, agir};
use crate::ailleurs::apercus::{Cache, Rate, Venu};
use crate::ailleurs::est_occupe;
use crate::apercu::modele::{LECTURE, Vue};
use crate::apercu::{Tir, Visibilite};
use crate::incidents::sur_la_boucle;
use crate::liaison::ailleurs::ouvrir::nom_sur_ce_pc;
use crate::ouvriers::{self, Bout, Retour, nouvelle_generation};

/// Un téléphone attend que le choix ne bouge plus : les flèches en passent dix par seconde.
const APRES_LA_DERNIERE_TOUCHE: Duration = Duration::from_millis(150);
/// Au-delà, le nom de la copie ne garde que son extension : Windows et les lecteurs refusent un chemin trop long.
const NOM_MAX: usize = 100;

const SUIVRE: &str = "Voir où il mène";
const REESSAYER: &str = "Réessayer";
const COPIE_EN_COURS: &str =
    "Une copie est en cours avec ce téléphone : l'aperçu attend qu'elle finisse.";
const SANS_DOSSIER: &str = "Aperçu impossible : Windows ne dit pas où garder le fichier.";

/// Où en est la lecture de l'élément choisi.
#[derive(Debug, PartialEq, Eq)]
enum Etape {
    /// Rien n'est demandé.
    Repos,
    /// Le choix vient de changer.
    Patiente,
    Lit,
    Pret(Arc<Venu>),
    Rate {
        phrase: String,
        se_retente: bool,
    },
}

/// L'élément distant montré.
struct Montre {
    lieu: LieuDistant,
    /// Ce que la liste en dit : il a changé, et tout recommence.
    dit: EntreeDistante,
    /// D'un lien suivi, où il mène.
    bout: Option<Bout>,
    /// L'utilisateur a demandé la lecture.
    demande: bool,
    etape: Etape,
}

impl Montre {
    fn nouveau(lieu: LieuDistant, dit: EntreeDistante) -> Self {
        Self {
            lieu,
            dit,
            bout: None,
            demande: false,
            etape: Etape::Repos,
        }
    }

    /// Le nom qui dit ce qu'il contient : d'un lien suivi, celui de ce qui est au bout.
    fn nom(&self) -> &NomDistant {
        let vise = self.bout.as_ref().and_then(|bout| bout.vise.as_ref());
        vise.map_or(&self.dit.nom, |(nom, _)| nom)
    }

    fn genre(&self) -> GenreDApercu {
        genre_de(self.nom().affiche().as_ref())
    }

    fn a_lire(&self) -> ALire {
        let suivi = (self.bout.as_ref()).map(|bout| bout.vise.as_ref().map(|(_, etat)| *etat));
        a_lire(&self.lieu.hote, &self.dit, suivi, self.genre())
    }

    /// Un téléphone ne lit rien pour l'aperçu pendant qu'il copie.
    fn attend_une_copie(&self) -> bool {
        self.lieu.hote.est_un_telephone() && est_occupe(&self.lieu.hote)
    }

    /// Une lecture doit partir.
    fn est_voulu(&self) -> bool {
        self.demande || self.a_lire().part_seule()
    }

    /// La phrase de la fiche, et le bouton dessous ; vides s'il n'y en a pas.
    fn phrase(&self) -> (String, String) {
        let bouton = match (&self.etape, self.a_lire()) {
            (Etape::Lit, _) => return (LECTURE.to_owned(), String::new()),
            (Etape::Rate { phrase, se_retente }, _) => {
                let bouton = if *se_retente { REESSAYER } else { "" };
                return (phrase.clone(), bouton.to_owned());
            }
            (Etape::Patiente | Etape::Pret(_), _) => String::new(),
            (Etape::Repos, _) if self.est_voulu() && self.attend_une_copie() => {
                return (COPIE_EN_COURS.to_owned(), String::new());
            }
            (Etape::Repos, ALire::Rien) => String::new(),
            (Etape::Repos, ALire::Jamais(raison)) => return (raison.to_owned(), String::new()),
            (Etape::Repos, ALire::Cible { .. }) => SUIVRE.to_owned(),
            (Etape::Repos, ALire::Contenu { taille, .. }) => {
                format!("Voir ({})", taille_lisible(taille))
            }
        };
        // La liste sait déjà qu'un lien ne mène à rien ; suivi, il en dit plus qu'elle.
        let casse =
            self.dit.etat.genre == Genre::Lien && self.dit.cible.is_none() && self.bout.is_none();
        let phrase = if casse { LIEN_CASSE } else { "" };
        (phrase.to_owned(), bouton)
    }

    /// `sujet`, où son contenu est venu s'il l'est : les lecteurs le prennent alors pour un fichier de ce PC.
    fn habiller(&self, sujet: Sujet) -> Sujet {
        match (sujet, &self.etape) {
            (Sujet::Absent { element, .. }, Etape::Pret(venu)) => {
                let taille = match self.a_lire() {
                    ALire::Contenu { taille, .. } => taille,
                    _ => element.taille,
                };
                Sujet::Fichier {
                    genre: self.genre(),
                    element: Element {
                        chemin: venu.chemin.clone(),
                        present: true,
                        taille,
                        ..element
                    },
                }
            }
            (sujet, _) => sujet,
        }
    }
}

/// Ce que l'aperçu d'une fenêtre lit d'un hôte distant.
#[derive(Default)]
pub(super) struct DAilleurs {
    montre: Option<Montre>,
    /// La génération de la lecture en cours, partagée avec son jeton : une autre l'arrête.
    courante: Arc<AtomicU64>,
    tir: Tir,
}

impl DAilleurs {
    /// Arrête ce qui se lit ou allait se lire.
    fn arreter(&mut self) {
        self.courante
            .store(nouvelle_generation(), Ordering::Release);
        self.tir.armer(None, || {});
        if let Some(montre) = &mut self.montre
            && matches!(montre.etape, Etape::Patiente | Etape::Lit)
        {
            montre.etape = Etape::Repos;
        }
    }

    /// `element` est maintenant celui qui se montre ; `None` : aucun n'est distant.
    fn suivre(&mut self, element: Option<(LieuDistant, &EntreeDistante)>) {
        let avant = self
            .montre
            .as_ref()
            .map(|montre| (&montre.lieu, &montre.dit));
        if avant == element.as_ref().map(|(lieu, dit)| (lieu, *dit)) {
            return;
        }
        self.arreter();
        self.montre = element.map(|(lieu, dit)| Montre::nouveau(lieu, dit.clone()));
    }

    /// Vrai tant qu'une lecture n'est pas revenue.
    pub(super) fn attend(&self) -> bool {
        (self.montre.as_ref()).is_some_and(|montre| montre.etape == Etape::Lit)
    }

    /// Où mène le lien montré, s'il a été suivi.
    pub(super) fn cible(&self) -> Option<&str> {
        let bout = self.montre.as_ref()?.bout.as_ref()?;
        Some(&bout.ecrit)
    }

    /// Ce que la fiche dit de plus d'un élément dont rien n'est encore venu.
    pub(super) fn completer(&self, vue: &mut Vue) {
        if let Some(montre) = &self.montre
            && !matches!(montre.etape, Etape::Pret(_))
        {
            (vue.message, vue.bouton) = montre.phrase();
        }
    }
}

impl Drop for DAilleurs {
    fn drop(&mut self) {
        self.arreter();
    }
}

/// Le nom d'une copie de `nom`, que tout lecteur accepte.
fn nom_de_la_copie(nom: &NomDistant) -> String {
    let entier = nom_sur_ce_pc(nom);
    if (1..=NOM_MAX).contains(&entier.chars().count()) {
        return entier;
    }
    let type_ = Path::new(&entier).extension().and_then(|e| e.to_str());
    let type_ = type_.filter(|type_| type_.len() <= NOM_MAX);
    type_.map_or_else(|| "apercu".to_owned(), |type_| format!("apercu.{type_}"))
}

/// Remet à la fenêtre `numero` ce qu'un ouvrier rapporte.
fn vers<T: Send + 'static>(
    numero: u64,
    recevoir: impl Fn(&mut Liaison, T) + Clone + Send + Sync + 'static,
) -> Retour<T> {
    Arc::new(move |rendu| {
        let recevoir = recevoir.clone();
        sur_la_boucle(
            || "l'aperçu d'un élément distant",
            move || agir(numero, move |liaison| recevoir(liaison, rendu)),
        );
    })
}

impl Liaison {
    /// Le sujet tiré de la sélection, où un élément distant montre ce qui en est venu ; le reste se demande s'il le faut.
    pub(super) fn suivre_l_element_distant(&mut self, sujet: Sujet) -> Sujet {
        let distant = match &sujet {
            Sujet::Absent { element, .. } => element.ailleurs.as_deref(),
            _ => None,
        };
        let ici = self.nav.panneau().lieu_distant();
        let element = distant.and_then(|dit| Some((ici?.joindre(&dit.nom), dit)));
        self.panneau_apercu.ailleurs.suivre(element);
        self.avancer_l_apercu_distant();
        match &self.panneau_apercu.ailleurs.montre {
            Some(montre) => montre.habiller(sujet),
            None => sujet,
        }
    }

    /// Fait partir la lecture voulue, ou l'arrête si l'aperçu ne se voit plus.
    pub(super) fn avancer_l_apercu_distant(&mut self) {
        let visibilite = self.panneau_apercu.visibilite(self.apercu.en_grand());
        let (numero, ailleurs) = (self.numero, &mut self.panneau_apercu.ailleurs);
        let Some(montre) = &mut ailleurs.montre else {
            return;
        };
        if visibilite != Visibilite::Vu {
            montre.demande = false;
            return ailleurs.arreter();
        }
        if montre.etape != Etape::Repos || !montre.est_voulu() || montre.attend_une_copie() {
            return;
        }
        if montre.demande {
            return self.lire_l_element_distant();
        }
        montre.etape = Etape::Patiente;
        (ailleurs.tir).armer(Some(APRES_LA_DERNIERE_TOUCHE), move || {
            agir(numero, |liaison| {
                liaison.lire_l_element_distant();
                liaison.montrer_l_element_distant();
            });
        });
    }

    fn lire_l_element_distant(&mut self) {
        let (numero, ailleurs) = (self.numero, &mut self.panneau_apercu.ailleurs);
        let Some(montre) = &mut ailleurs.montre else {
            return;
        };
        let generation = nouvelle_generation();
        let jeton = Jeton::new(Arc::clone(&ailleurs.courante), generation);
        ailleurs.courante.store(generation, Ordering::Release);
        let lieu = montre.lieu.clone();
        match montre.a_lire() {
            ALire::Rien | ALire::Jamais(_) => {
                montre.demande = false;
                montre.etape = Etape::Repos;
            }
            ALire::Cible { .. } => {
                montre.etape = Etape::Lit;
                let retour = vers(numero, move |liaison, bout| {
                    liaison.recevoir_le_bout(generation, bout);
                });
                ouvriers::suivre_un_lien(lieu, jeton, retour);
            }
            ALire::Contenu { .. } => {
                let Some(cache) = Cache::du_fil() else {
                    montre.etape = Etape::Rate {
                        phrase: SANS_DOSSIER.to_owned(),
                        se_retente: true,
                    };
                    return;
                };
                montre.etape = Etape::Lit;
                let vise = montre.bout.as_ref().and_then(|bout| bout.vise.as_ref());
                let etat = vise.map_or(montre.dit.etat, |(_, etat)| *etat);
                let retour = vers(numero, move |liaison, venu| {
                    liaison.recevoir_le_contenu_distant(generation, venu);
                });
                let nom = nom_de_la_copie(montre.nom());
                // D'un type inconnu, l'aperçu ne montrera que du texte.
                let du_texte = montre.genre() == GenreDApercu::Autre;
                ouvriers::faire_venir(cache, lieu, etat, nom, du_texte, jeton, retour);
            }
        }
    }

    /// L'élément dont la réponse `generation` est attendue.
    fn attendu(&mut self, generation: u64) -> Option<&mut Montre> {
        let ailleurs = &mut self.panneau_apercu.ailleurs;
        let courante = ailleurs.courante.load(Ordering::Acquire);
        (courante == generation).then_some(())?;
        let montre = ailleurs.montre.as_mut()?;
        (montre.etape == Etape::Lit).then_some(montre)
    }

    fn recevoir_le_bout(&mut self, generation: u64, bout: Result<Bout, Panne>) {
        let Some(montre) = self.attendu(generation) else {
            return;
        };
        match bout {
            Ok(bout) => {
                montre.bout = Some(bout);
                montre.etape = Etape::Repos;
                // Le choix ne bouge plus : la suite n'attend pas.
                montre.demande = montre.a_lire().part_seule();
            }
            Err(panne) => {
                montre.etape = Etape::Rate {
                    phrase: panne.phrase().to_owned(),
                    se_retente: true,
                };
            }
        }
        self.montrer_l_element_distant();
    }

    fn recevoir_le_contenu_distant(&mut self, generation: u64, venu: Result<Arc<Venu>, Rate>) {
        let Some(montre) = self.attendu(generation) else {
            return;
        };
        montre.demande = false;
        montre.etape = match venu {
            Ok(venu) => Etape::Pret(venu),
            Err(rate) => Etape::Rate {
                phrase: rate.phrase(),
                se_retente: rate.se_retente(),
            },
        };
        self.montrer_l_element_distant();
    }

    /// Le bouton de la fiche, ou Espace.
    pub(in crate::liaison) fn demander_l_element_distant(&mut self) {
        let Some(montre) = &mut self.panneau_apercu.ailleurs.montre else {
            return;
        };
        if matches!(
            montre.etape,
            Etape::Rate {
                se_retente: true,
                ..
            }
        ) {
            montre.etape = Etape::Repos;
        }
        if montre.etape == Etape::Repos {
            montre.demande = true;
        }
        self.montrer_l_element_distant();
    }

    /// Tout est caché depuis un moment : la copie venue se lâche. D'un téléphone, elle reviendra quand la fenêtre se reverra.
    pub(in crate::liaison) fn lacher_l_element_distant(&mut self) {
        if let Some(montre) = &mut self.panneau_apercu.ailleurs.montre
            && matches!(montre.etape, Etape::Pret(_))
        {
            montre.etape = Etape::Repos;
            self.montrer_l_element_distant();
        }
    }

    /// Où en est l'élément distant a changé : le panneau le montre.
    fn montrer_l_element_distant(&mut self) {
        self.panneau_apercu.source = None;
        self.montrer_apercu();
    }

    /// Une opération commence ou finit chez un hôte.
    pub(crate) fn suivre_les_hotes_occupes(&mut self) {
        for cote in Cote::TOUS {
            if let Some(vue) = self.vue_mut(cote) {
                vue.liste.suivre_les_hotes_occupes();
            }
        }
        let ailleurs = &mut self.panneau_apercu.ailleurs;
        let Some(montre) = &ailleurs.montre else {
            return;
        };
        if montre.attend_une_copie() {
            ailleurs.arreter();
        }
        self.montrer_l_element_distant();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_nom_d_une_copie_tient_partout() {
        let nom = |texte: &str| nom_de_la_copie(&NomDistant::new(texte).unwrap());
        assert_eq!(nom("photo.jpg"), "photo.jpg");
        assert_eq!(nom(&format!("{}.jpg", "a".repeat(200))), "apercu.jpg");
        assert_eq!(nom(&"a".repeat(200)), "apercu");
        assert!(!nom("a:b?.txt").contains([':', '?']));
    }
}
