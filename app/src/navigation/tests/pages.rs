//! Des gestes tirés au sort entre dossiers, pages et « Partout », avec le sommeil, le réveil et la session :
//! jamais une page ne se lit ni ne se surveille, et jamais un chemin vide n'arrive à l'extérieur.

use std::cell::Cell;

use essais_par_regles::prelude::proptest::test_runner::{TestCaseError, TestRunner};
use essais_par_regles::prelude::*;
use recif_core::pages::{Couleur, Element, IdPage, Pages, Picto};
use recif_core::requete::Portee;
use recif_core::tri::Colonne;

use super::double::decrit::decrite;
use super::*;
use crate::exterieur::{self, Exterieur, Fictif};
use crate::navigation::decrit::FenetreDecrite;
use crate::{jeux, pages};

/// Où l'on va ; tous dans la racine de l'essai.
const DOSSIERS: [&str; 3] = ["un", "deux", r"deux\sous"];
/// Ce que les pages réunissent : jamais un de ces dossiers, pour reconnaître une lecture d'une page.
const ELEMENTS: [&str; 5] = [
    r"elements\jeu",
    r"elements\projet",
    r"elements\note.txt",
    r"elements\parti",
    r"elements\autre.txt",
];
/// Pages, réservées et créées, nommées par leur rang.
const PAGES: usize = 4;

#[derive(Clone, Debug)]
enum Geste {
    Dossier(usize),
    Page(usize),

    Choisir(usize),
    Filtrer(&'static str),
    Portee(bool),
    FermerLaRecherche,
    Precedent,
    Suivant,
    Parent,
    Actualiser,
    NouvelOnglet,
    AutreOnglet,
    FermerLOnglet,
    /// L'onglet passe en face, ou change de rang.
    DeplacerLOnglet,
    LeSecond,
    AutreCote,
    APlat(bool),
    Trier,
    Caches(bool),
    /// La fenêtre se cache, une page se supprime peut-être, puis elle repart comme elle était.
    Cacher(Option<usize>),
    /// Récif s'arrête, et la session se relit.
    Relancer,
    Revenir,
    Volumes(bool),
    Operation(usize),
    Ajouter(usize, usize),
    Retirer(usize, usize),
    Supprimer(usize),
    /// `pages.json` ne se laisse plus lire, puis si.
    Attendre,
    /// Toutes les réponses arrivent.
    Recevoir,
}

fn geste() -> impl Strategy<Value = Geste> {
    use Geste::*;
    prop_oneof![
        4 => (0..DOSSIERS.len()).prop_map(Dossier),
        8 => (0..PAGES).prop_map(Page),

        2 => (0..3_usize).prop_map(Choisir),
        2 => prop_oneof![Just(""), Just("o"), Just("zzz")].prop_map(Filtrer),
        3 => any::<bool>().prop_map(Portee),
        1 => Just(FermerLaRecherche),
        4 => Just(Precedent),
        2 => Just(Suivant),
        1 => Just(Parent),
        1 => Just(Actualiser),
        2 => Just(NouvelOnglet),
        2 => Just(AutreOnglet),
        1 => Just(FermerLOnglet),
        1 => Just(DeplacerLOnglet),
        2 => Just(LeSecond),
        1 => Just(AutreCote),
        1 => any::<bool>().prop_map(APlat),
        1 => Just(Trier),
        1 => any::<bool>().prop_map(Caches),
        1 => proptest::option::of(0..PAGES).prop_map(Cacher),
        2 => Just(Relancer),
        1 => Just(Revenir),
        1 => any::<bool>().prop_map(Volumes),
        1 => (0..ELEMENTS.len()).prop_map(Operation),
        2 => (0..PAGES, 0..ELEMENTS.len()).prop_map(|(p, e)| Ajouter(p, e)),
        1 => (0..PAGES, 0..ELEMENTS.len()).prop_map(|(p, e)| Retirer(p, e)),
        1 => (0..PAGES).prop_map(Supprimer),
        1 => Just(Attendre),
        3 => Just(Recevoir),
    ]
}

struct Partie {
    racine: PathBuf,
    nav: Navigation,
    envoi: mpsc::Sender<(u64, Evenement)>,
    reception: mpsc::Receiver<(u64, Evenement)>,
    fictif: Rc<Fictif>,
    /// Projets, Jeux, et les deux créées, supprimées ou non.
    ids: Vec<IdPage>,
}

impl Partie {
    fn nouvelle(racine: &Path) -> Self {
        let fictif = Rc::new(Fictif::default());
        fictif.retenir_les_recherches.set(true);
        fictif.retenir_les_tailles.set(true);
        exterieur::poser(Exterieur::Fictif(fictif.clone()));
        pages::lues(recif_core::pages::Pages::default());
        let mut ids = vec![IdPage::projets(), IdPage::jeux()];
        pages::changer(|p| {
            for nom in ["Photos", "Cours"] {
                ids.extend(p.creer(nom, Picto::Photo, Couleur::Ciel));
            }
            for (rang, element) in ELEMENTS.iter().enumerate() {
                let element = Element::nouveau(racine.join(element), rang < 2);
                p.ajouter(&ids[rang % PAGES], [element]);
            }
        })
        .unwrap();
        crate::caches::montrer(false);
        let (envoi, reception) = mpsc::channel();
        let depart = racine.join(DOSSIERS[0]);
        let nav = Navigation::new(&depart, poste(1, &envoi));
        Self {
            racine: racine.to_path_buf(),
            nav,
            envoi,
            reception,
            fictif,
            ids,
        }
    }

    fn changer(&mut self, f: impl FnOnce(&mut recif_core::pages::Pages)) {
        pages::changer(f).unwrap();
        self.nav.pages_changees();
    }

    fn faire(&mut self, geste: &Geste) {
        let nav = &mut self.nav;
        match geste {
            Geste::Dossier(rang) => nav.aller(&self.racine.join(DOSSIERS[*rang])),
            Geste::Page(rang) => nav.aller_a(Lieu::page(self.ids[*rang].clone())),

            Geste::Choisir(rang) => {
                if *rang < nav.panneau().contenu().entrees().len() {
                    nav.cliquer(*rang, Modificateurs::default());
                }
            }
            Geste::Filtrer(texte) => nav.filtrer(texte),
            Geste::Portee(partout) => {
                nav.chercher(false);
                let portee = if *partout {
                    Portee::Partout
                } else {
                    Portee::Ici
                };
                nav.panneau_mut().porter_la_recherche(portee);
            }
            Geste::FermerLaRecherche => nav.fermer_recherche(),
            Geste::Precedent => nav.precedent(),
            Geste::Suivant => nav.suivant(),
            Geste::Parent => nav.parent(),
            Geste::Actualiser => nav.panneau_mut().actualiser(),
            Geste::NouvelOnglet => nav.nouvel_onglet(),
            Geste::AutreOnglet => nav.onglet_suivant(),
            Geste::FermerLOnglet => {
                let (cote, rang) = (nav.actif(), nav.onglet_actif());
                nav.fermer_onglet_de(cote, rang);
            }
            Geste::DeplacerLOnglet => {
                let (cote, rang) = (nav.actif(), nav.onglet_actif());
                nav.deplacer_onglet((cote, rang), (cote.autre(), 0));
            }
            Geste::LeSecond if nav.double() => nav.fermer_le_second(),
            Geste::LeSecond => nav.ouvrir_le_second(),
            Geste::AutreCote => nav.activer_cote(nav.actif().autre()),
            Geste::APlat(a_plat) => nav.panneau_mut().mettre_a_plat(*a_plat),
            Geste::Trier => nav.panneau_mut().trier_par(Colonne::Taille),
            Geste::Caches(voir) => nav.montrer_les_caches(*voir),
            Geste::Cacher(supprimee) => {
                let decrite = decrite(nav);
                nav.suspendre();
                if let Some(page) = supprimee {
                    self.faire(&Geste::Supprimer(*page));
                }
                self.nav.reprendre(&decrite);
            }
            Geste::Relancer => {
                let decrite = FenetreDecrite::depuis(&nav.retenue(None), None);
                *nav = Navigation::decrite(&decrite, poste(1, &self.envoi));
            }
            Geste::Revenir => {
                nav.verifier_chemins();
                nav.relancer_les_recherches();
            }
            Geste::Volumes(la) => {
                nav.volumes_changes(|_| *la, if *la { &['C', 'D', 'E'] } else { &[] });
            }
            Geste::Operation(rang) => {
                let chemins = [self.racine.join(ELEMENTS[*rang])];
                nav.relire_ces_resultats(&chemins);
                nav.perdre_ces_resultats(&chemins);
                nav.mesurer_apres_une_operation();
                nav.mesurer_everything_lance();
            }
            Geste::Ajouter(page, rang) => {
                let element = Element::nouveau(self.racine.join(ELEMENTS[*rang]), *rang < 2);
                let id = self.ids[*page].clone();
                self.changer(|p| {
                    p.ajouter(&id, [element]);
                });
            }
            Geste::Retirer(page, rang) => {
                let chemin = self.racine.join(ELEMENTS[*rang]);
                let id = self.ids[*page].clone();
                self.changer(|p| {
                    p.retirer(&id, &[chemin]);
                });
            }
            Geste::Supprimer(page) => {
                let id = self.ids[*page].clone();
                self.changer(|p| {
                    p.supprimer(&id);
                });
            }
            Geste::Attendre => {
                let tenues = pages::avec(Clone::clone).unwrap();
                pages::tenues_par_un_autre();
                nav.pages_changees();
                self.faire(&Geste::Relancer);
                self.faire(&Geste::Precedent);
                pages::lues(tenues);
                self.nav.pages_changees();
            }
            Geste::Recevoir => finir(nav, &self.reception),
        }
    }

    /// Ce qui est vrai après chaque geste. `compte` : combien d'onglets montraient une page.
    fn verifier(&self, compte: &Cell<usize>) -> Result<(), TestCaseError> {
        let elements = self.racine.join("elements");
        let juste = |chemin: &Path| chemin.is_absolute();
        for lu in self.fictif.dossiers_lus.borrow().iter() {
            prop_assert!(juste(lu) && !lu.starts_with(&elements), "lu : {lu:?}");
        }
        for chemin in self.fictif.relectures_demandees.borrow().iter().flatten() {
            prop_assert!(juste(chemin), "relu : {chemin:?}");
        }
        for retenue in self.fictif.tailles_demandees.borrow().iter() {
            let dossier = &retenue.demande.dossier;
            prop_assert!(juste(dossier), "mesuré : {dossier:?}");
        }
        for retenue in self.fictif.recherches.borrow().iter() {
            let demande = &retenue.demande;
            let dossier = demande.dossier.as_deref();
            let partout = demande.recherche.portee == Portee::Partout;
            prop_assert_eq!(dossier.is_none(), partout, "cherché dans {:?}", dossier);
            prop_assert!(dossier.is_none_or(juste), "cherché dans {dossier:?}");
        }
        for panneau in self.nav.rangees().flat_map(Rangee::panneaux) {
            let (pas, _) = panneau.historique.pas();
            for lieu in pas {
                let connue = |id| pages::avec(|p| p.page(id).is_some()).unwrap();
                prop_assert!(lieu.page.as_ref().is_none_or(connue), "{lieu:?} : partie");
                let seule = lieu.page.is_some() && lieu.chemin.as_os_str().is_empty();
                prop_assert!(seule || lieu.page.is_none() && juste(&lieu.chemin));
            }
            let actuel = panneau.historique.actuel().unwrap();
            prop_assert!(panneau.lieu().meme_endroit(actuel));
            let Some(id) = panneau.page_de_l_onglet() else {
                continue;
            };
            compte.set(compte.get() + 1);
            prop_assert!(!panneau.surveille() && !panneau.mesure_encore());
            prop_assert!(!panneau.lit_encore() && !panneau.a_plat());
            prop_assert!(panneau.erreur.is_none() && panneau.dossier().is_none());
            if panneau.dort() {
                prop_assert!(panneau.contenu().entrees().is_empty());
            } else if panneau.montre_une_page() && panneau.recherche().is_none() {
                let chemins = |p: &Pages| -> Vec<PathBuf> {
                    if *id == IdPage::jeux() {
                        let jeux = jeux::avec(|releve| p.jeux(releve));
                        return jeux.into_iter().map(|jeu| jeu.chemin).collect();
                    }
                    let elements = p.page(id).unwrap().elements.iter();
                    elements.map(|e| e.chemin.clone()).collect()
                };
                let ordre = pages::avec(chemins).unwrap();
                let contenu = panneau.contenu();
                let montres = contenu.entrees().iter().map(|e| PathBuf::from(&e.nom));
                prop_assert_eq!(montres.collect::<Vec<_>>(), ordre);
            }
        }
        let retenue = self.nav.retenue(None);
        for onglet in retenue.rangees.iter().flat_map(|r| &r.onglets) {
            prop_assert!(onglet.dossier().is_none_or(|dossier| juste(&dossier)));
        }
        Ok(())
    }
}

#[test]
fn une_page_ne_se_lit_ni_ne_se_surveille_jamais() {
    let (_tmp, racine) = dossier_d_essai();
    for dossier in DOSSIERS.iter().chain(&ELEMENTS[..2]) {
        fs::create_dir_all(racine.join(dossier)).unwrap();
        fs::write(racine.join(dossier).join("dedans.txt"), b"x").unwrap();
    }
    fs::write(racine.join(ELEMENTS[2]), b"x").unwrap();
    let compte = Cell::new(0);
    let gestes = vec(geste(), 1..30);
    let essai = TestRunner::new(reglages(150)).run(&gestes, |gestes| {
        let mut partie = Partie::nouvelle(&racine);
        for geste in &gestes {
            partie.faire(geste);
            partie.verifier(&compte)?;
        }
        Ok(())
    });
    if let Err(e) = essai {
        panic!("{e}");
    }
    // Sans quoi l'essai ne prouverait rien.
    assert!(compte.get() > 1000, "{} onglets sur une page", compte.get());
}
