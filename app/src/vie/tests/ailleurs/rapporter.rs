//! Copier sur ce PC, par F7, le menu ou la souris : ce qui part, ce qui se demande avant, et Ctrl+Z.

use std::collections::BTreeMap;
use std::fs;

use recif_core::depot::{EffetsDepot, Touches};
use recif_core::distant::{DemandeDistante, SiPris};
use recif_sys::operations::Demande;
use slint::platform::WindowEvent;
use slint::{Model, SharedString};

use super::*;
use crate::actions::chantier::{agir_au_chantier, avec_chantier};
use crate::exterieur::{Operations, Ramasseur};
use crate::liaison::depot::Lache;
use crate::liaison::essais::{centre_de, relire, vide_de};

const DEUX: CoteUi = CoteUi::Second;

/// `/srv/app` à gauche, lu, et à droite le vrai dossier `b`, vide. Les opérations sont réelles, dans le dossier de l'essai.
pub(super) struct Copie {
    pub e: Essai,
    _ramasseur: Ramasseur,
}

impl Copie {
    pub fn nouvelle() -> Self {
        Self::depuis(app())
    }

    pub fn depuis(lieu: LieuDistant) -> Self {
        let e = Essai::rouvrant_dans(|racine| {
            let b = RangeeRetenue {
                onglets: vec![racine.join("b").as_path().into()],
                actif: 0,
            };
            vec![retenus(vec![lieu.clone()]), b]
        });
        let racine = e.banc.chemin("");
        e.fictif.operations.replace(Operations::Reelles { racine });
        let _ramasseur = e.fictif.ramasseur();
        (e.ui.window()).dispatch_event(WindowEvent::WindowActiveChanged(true));
        aller(e.numero, Lieu::ailleurs(lieu));
        e.tourner();
        Self { e, _ramasseur }
    }

    /// Ce que contient `b`.
    pub fn arrives(&self) -> BTreeMap<String, String> {
        let dossier = self.e.banc.chemin("b");
        let mut arrives = BTreeMap::new();
        let mut a_lire = vec![dossier.clone()];
        while let Some(ici) = a_lire.pop() {
            for element in fs::read_dir(ici).unwrap() {
                let chemin = element.unwrap().path();
                let nom = chemin.strip_prefix(&dossier).unwrap().display().to_string();
                if chemin.is_dir() {
                    a_lire.push(chemin);
                } else {
                    arrives.insert(nom, fs::read_to_string(chemin).unwrap());
                }
            }
        }
        arrives
    }

    /// Un fichier que `b` montre.
    pub fn poser(&self, nom: &str, contenu: &str) {
        fs::write(self.e.banc.chemin("b").join(nom), contenu).unwrap();
        relire(self.e.numero, Cote::Second);
        self.tourner();
    }

    /// Jusqu'à ce que plus rien ne se fasse, opérations comprises, sauf si l'essai les retient.
    pub fn tourner(&self) {
        self.e.tourner();
        while !self.e.fictif.retenir.get() && avec_chantier(|c| c.occupe()) == Some(true) {
            let travail = self.e.boucle.recv_timeout(Duration::from_secs(60));
            travail.expect("la fin de l'opération")();
            self.e.tourner();
        }
    }

    pub fn tout_choisir(&self) {
        self.e.texte("a", true, false);
        assert_eq!(noms_choisis(self.e.numero).len(), NOMS.len());
    }

    pub fn f7(&self) {
        self.e.texte(&char::from(Key::F7).to_string(), false, false);
        if !self.e.fictif.retenir.get() {
            self.tourner();
        }
    }

    /// L'avis de la barre d'état.
    pub fn passager(&self) -> String {
        self.e.ui.get_etat_avis().texte.to_string()
    }

    /// Celui qui attend sa croix, sur sa ligne.
    pub fn garde(&self) -> String {
        let panneaux = self.e.ui.global::<Panneaux>();
        panneaux.get_avis_garde().avis.texte.to_string()
    }

    /// Le titre de la question ouverte, et ses boutons.
    pub fn question(&self) -> Option<(String, Vec<String>)> {
        let ouverte = self.e.ui.global::<Boites>().get_genre() == GenreBoite::Conflit;
        let conflit = self.e.ui.global::<Conflit>();
        let boutons = conflit.get_boutons();
        let boutons = boutons.iter().map(|b| b.to_string()).collect();
        ouverte.then(|| (conflit.get_titre().into(), boutons))
    }

    pub fn repondre(&self, bouton: &str) {
        let (_, boutons) = self.question().expect("une question");
        let rang = boutons.iter().position(|b| b == bouton).expect(bouton);
        self.e.ui.global::<Conflit>().invoke_repondre(rang as i32);
        self.tourner();
    }

    pub fn presser(&self, touche: impl Into<SharedString>) {
        let text = touche.into();
        let window = self.e.ui.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
        self.tourner();
    }

    /// Rien n'a été lu ni ouvert chez l'hôte depuis que le dossier se montre.
    pub fn rien_n_est_parti(&self) {
        assert_eq!(self.e.fictif.lieux.compte(Geste::Lire), 0);
        assert_eq!(avec_chantier(|c| c.occupe()), Some(false));
    }
}

pub(super) fn contient<const N: usize>(dits: [(&str, &str); N]) -> BTreeMap<String, String> {
    let dits = dits.into_iter();
    dits.map(|(nom, contenu)| (nom.to_owned(), contenu.to_owned()))
        .collect()
}

/// Tout ce que porte `/srv/app`.
pub(super) fn tout() -> BTreeMap<String, String> {
    contient([("Cargo.toml", "abc"), (r"src\a.txt", "abc")])
}

#[test]
fn f7_copie_en_face_et_ctrl_z_met_a_la_corbeille() {
    let c = Copie::nouvelle();
    let avant = c.e.fictif.lieux.tout(&app().hote);
    c.tout_choisir();
    assert!(c.e.ui.global::<Panneaux>().get_peut_copier());
    assert!(c.e.ui.global::<Panneaux>().get_peut_deplacer());
    c.f7();
    assert_eq!(c.question(), None);
    assert_eq!(c.arrives(), tout());
    assert_eq!(c.passager(), "2 éléments copiés dans « b ».");
    // Le dossier d'arrivée choisit ce qui vient d'y venir, comme après toute copie.
    c.e.geste(|p| p.invoke_prendre(DEUX));
    c.e.texte("z", true, false);
    c.tourner();
    assert_eq!(c.arrives(), contient([]));
    let jetes = c.e.fictif.corbeille.lock().unwrap().len();
    assert_eq!(jetes, 2);
    assert_eq!(c.e.fictif.lieux.tout(&app().hote), avant);
    assert_eq!(retenues(), 0);
}

/// Changée depuis, l'arrivée ne part pas à la corbeille sans qu'on le demande : son empreinte n'est plus la même.
#[test]
fn ctrl_z_garde_une_arrivee_modifiee_depuis() {
    let c = Copie::nouvelle();
    c.e.choisir(FICHIER);
    c.f7();
    assert_eq!(c.arrives(), contient([("Cargo.toml", "abc")]));
    c.poser("Cargo.toml", "le mien, plus long");
    c.e.texte("z", true, false);
    c.tourner();
    c.e.geste(|p| p.invoke_prendre(DEUX));
    c.e.texte("z", true, false);
    c.tourner();
    let encore = contient([("Cargo.toml", "le mien, plus long")]);
    assert_eq!(c.arrives(), encore, "{}", c.passager());
}

/// Une question pour tout le lot, posée avant que rien ne parte ; « Garder les deux » a le clavier d'office.
#[test]
fn un_nom_pris_se_demande_avant() {
    let c = Copie::nouvelle();
    c.poser("cargo.TOML", "ancien");
    c.tout_choisir();
    c.f7();
    let (titre, boutons) = c.question().expect("une question");
    assert_eq!(titre, "« Cargo.toml » est déjà dans « b »");
    let attendus = ["Annuler", "Remplacer", "Ignorer", "Garder les deux"];
    assert_eq!(boutons, attendus);
    c.rien_n_est_parti();

    c.presser(Key::Escape);
    assert_eq!(c.question(), None);
    c.rien_n_est_parti();
    assert_eq!(c.arrives(), contient([("cargo.TOML", "ancien")]));

    c.f7();
    c.e.banc.laisser_lire(&c.e.ui);
    c.presser(Key::Return);
    assert_eq!(c.question(), None);
    let mut deux = tout();
    deux.remove("Cargo.toml");
    deux.insert("cargo.TOML".into(), "ancien".into());
    deux.insert("Cargo - Copie.toml".into(), "abc".into());
    assert_eq!(c.arrives(), deux);
}

#[test]
fn ignorer_et_remplacer_font_ce_qu_ils_disent() {
    let c = Copie::nouvelle();
    c.poser("Cargo.toml", "ancien");
    c.tout_choisir();
    c.f7();
    c.repondre("Ignorer");
    let mut arrives = tout();
    arrives.insert("Cargo.toml".into(), "ancien".into());
    assert_eq!(c.arrives(), arrives);
    assert!(c.garde().contains("1 élément ignoré"), "{}", c.garde());

    c.e.choisir(FICHIER);
    c.f7();
    c.repondre("Remplacer");
    assert_eq!(c.arrives(), tout());
    let jetes = c.e.fictif.corbeille.lock().unwrap();
    let jetes: Vec<_> = jetes.iter().map(|e| e.origine.clone()).collect();
    assert_eq!(jetes, [c.e.banc.chemin(r"b\Cargo.toml")]);
}

/// Un dossier de la racine se demande d'abord, « Annuler » d'office ; puis le nom pris, s'il l'est.
#[test]
fn un_dossier_de_premier_niveau_se_demande() {
    let c = Copie::depuis(lieu(app().hote, "/"));
    fs::create_dir(c.e.banc.chemin(r"b\srv")).unwrap();
    c.tourner();
    let rang = c.e.noms(Cote::Premier).iter().position(|n| n == "srv");
    c.e.choisir(rang.unwrap());
    c.f7();
    let (titre, boutons) = c.question().expect("une question");
    assert_eq!(titre, "Copier tout « srv » ?");
    assert_eq!(boutons, ["Annuler", "Copier"]);
    c.e.banc.laisser_lire(&c.e.ui);
    c.presser(Key::Return);
    assert_eq!(c.question(), None);
    c.rien_n_est_parti();

    c.f7();
    c.repondre("Copier");
    let (titre, boutons) = c.question().expect("une autre question");
    assert_eq!(titre, "« srv » est déjà dans « b »");
    assert_eq!(boutons, ["Annuler", "Ignorer", "Garder les deux"]);
    c.rien_n_est_parti();
    c.repondre("Garder les deux");
    let attendus = contient([
        (r"srv - Copie\app\Cargo.toml", "abc"),
        (r"srv - Copie\app\src\a.txt", "abc"),
    ]);
    assert_eq!(c.arrives(), attendus);
}

/// Ce qui change dans la fenêtre pendant la question ne change ni ce qui part, ni où.
#[test]
fn la_demande_ne_suit_pas_les_panneaux() {
    let c = Copie::nouvelle();
    c.poser("Cargo.toml", "ancien");
    c.e.choisir(FICHIER);
    c.f7();
    aller(c.e.numero, Lieu::sur(c.e.banc.chemin("a")));
    c.tourner();
    c.repondre("Garder les deux");
    let deux = contient([("Cargo - Copie.toml", "abc"), ("Cargo.toml", "ancien")]);
    assert_eq!(c.arrives(), deux);
    assert_eq!(fs::read_dir(c.e.banc.chemin("a")).unwrap().count(), 0);
}

/// Elle attend, se montre et s'arrête comme les autres ; arrêtée avant de commencer, elle ne joint personne.
#[test]
fn elle_se_montre_et_s_arrete() {
    let c = Copie::nouvelle();
    c.e.fictif.retenir.set(true);
    c.e.choisir(FICHIER);
    c.f7();
    let en_cours = avec_chantier(|c| c.libelles_en_cours()).unwrap();
    assert_eq!(en_cours.len(), 1, "{en_cours:?}");
    let sessions = c.e.fictif.lieux.compte(Geste::Ouvrir);
    agir_au_chantier(|c| {
        assert_eq!(c.tout_arreter().len(), 1);
        Vec::new()
    });
    c.e.fictif.retenir.set(false);
    c.e.fictif.finir();
    c.tourner();
    assert_eq!(c.passager(), "Copie arrêtée.");
    assert_eq!(c.arrives(), contient([]));
    assert_eq!(c.e.fictif.lieux.compte(Geste::Ouvrir), sessions);
}

/// De la liste au dossier d'en face : une copie, même avec Maj, et les mêmes questions. Au bouton droit, rien ne part.
#[test]
fn glisser_copie_dans_le_dossier_vise() {
    let c = Copie::nouvelle();
    fs::create_dir(c.e.banc.chemin(r"b\dedans")).unwrap();
    c.poser("Cargo.toml", "ancien");
    let maj = Touches {
        maj: true,
        ..Touches::default()
    };
    let glisser = |(x, y), touches, droit| {
        c.e.fictif.lache.set(Some(Lache { x, y, touches }));
        c.e.geste(|p| p.invoke_glisser_ligne(UN, FICHIER as i32, droit));
        c.tourner();
    };
    glisser(centre_de(c.e.numero, Cote::Second, 0), maj, false);
    assert_eq!(c.question(), None);
    let mut arrives = contient([("Cargo.toml", "ancien"), (r"dedans\Cargo.toml", "abc")]);
    assert_eq!(c.arrives(), arrives);

    glisser(vide_de(c.e.numero, Cote::Second), maj, false);
    c.repondre("Garder les deux");
    arrives.insert("Cargo - Copie.toml".into(), "abc".into());
    assert_eq!(c.arrives(), arrives);

    // Sur la liste d'où il vient, rien.
    let demandes = c.e.fictif.glisses.borrow().len();
    glisser(
        vide_de(c.e.numero, Cote::Premier),
        Touches::default(),
        false,
    );
    assert_eq!(c.question(), None);
    let glisses = c.e.fictif.glisses.take();
    assert_eq!(glisses.len(), demandes + 1);
    for depart in glisses {
        assert!(depart.chemins.is_empty() && depart.permis == EffetsDepot::COPIE);
    }
    glisser(vide_de(c.e.numero, Cote::Second), Touches::default(), true);
    assert!(c.e.fictif.glisses.borrow().is_empty());
    assert_eq!(c.arrives(), arrives);
    assert_eq!(retenues(), 0);
}

/// Le menu d'une ligne le propose ; sans rien en face, non.
#[test]
fn le_menu_copie_en_face() {
    let c = Copie::nouvelle();
    c.e.choisir(FICHIER);
    c.e.ui.invoke_choisir_action(vers_ui(Action::CopierEnFace));
    c.tourner();
    assert_eq!(c.arrives(), contient([("Cargo.toml", "abc")]));
    let tenues = c.e.fictif.tenues.borrow();
    assert!(tenues.is_empty());
}

/// La demande qui part dit exactement ce qui a été choisi.
#[test]
fn la_demande_porte_les_noms_de_l_hote() {
    let c = Copie::nouvelle();
    c.e.fictif.retenir.set(true);
    c.e.choisir(DOSSIER);
    c.f7();
    {
        let tenues = c.e.fictif.tenues.borrow();
        let [
            (
                Demande::Distante(DemandeDistante::Rapporter {
                    de,
                    noms,
                    dossier,
                    si_pris,
                    pour_deplacer,
                    ..
                }),
                _,
            ),
        ] = &tenues[..]
        else {
            panic!("{} demandes", tenues.len());
        };
        assert!(*de == app() && noms.len() == 1 && noms[0].affiche() == "src");
        assert_eq!(dossier, &c.e.banc.chemin("b"));
        assert_eq!((*si_pris, *pour_deplacer), (SiPris::GarderLesDeux, false));
    }
    c.e.fictif.retenir.set(false);
    c.e.fictif.finir();
    c.tourner();
}
