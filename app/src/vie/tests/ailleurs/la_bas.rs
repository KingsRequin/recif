//! Changer un hôte distant depuis la fenêtre : y copier, créer, renommer, déplacer et supprimer. Il n'y a pas de corbeille
//! là-bas : rien ne s'y efface sans une question, qui dit ce qui se perd.

use std::fs;

use recif_core::depot::{EffetsDepot, Touches};
use recif_core::distant::{AEffacer, DemandeDistante, Panne};
use recif_sys::operations::Demande;

use super::rapporter::{Copie, contient, tout};
use super::*;
use crate::actions::chantier::avec_chantier;
use crate::liaison::depot::{Lache, refus_du_glisse};
use crate::liaison::essais::{centre_de, vide_de};

const DEUX: CoteUi = CoteUi::Second;

impl Copie {
    /// Presse le bouton de l'avis gardé, qui dit `libelle`.
    #[track_caller]
    pub(super) fn proposer_les_originaux(&self, libelle: &str) {
        let garde = self.e.ui.global::<Panneaux>().get_avis_garde();
        assert_eq!(garde.geste, libelle);
        self.e.geste(|p| p.invoke_agir_sur_l_avis_garde(garde.rang));
        self.tourner();
    }

    /// Une touche de la liste, jusqu'à la fin de ce qu'elle lance.
    pub(super) fn touche(&self, touche: Key, maj: bool) {
        self.e.texte(&char::from(touche).to_string(), false, maj);
        self.tourner();
    }

    pub(super) fn ctrl_z(&self) {
        self.e.texte("z", true, false);
        self.tourner();
    }

    pub(super) fn agir(&self, action: Action) {
        self.e.ui.invoke_choisir_action(vers_ui(action));
        self.tourner();
    }

    /// Le dossier `b` prend la main, et choisit son élément `rang`.
    pub(super) fn choisir_en_face(&self, rang: usize) {
        self.e.geste(|p| p.invoke_prendre(DEUX));
        self.e
            .geste(|p| p.invoke_cliquer_ligne(DEUX, rang as i32, false, false));
    }

    pub(super) fn message(&self) -> String {
        self.e.ui.global::<Conflit>().get_message().into()
    }

    pub(super) fn chez(&self) -> Vec<String> {
        self.e.fictif.lieux.tout(&app().hote)
    }

    /// Vrai si l'hôte porte cela.
    pub(super) fn a(&self, chemin: &str) -> bool {
        self.e.fictif.lieux.voir(&app().hote, chemin).is_some()
    }

    pub(super) fn contenu(&self, chemin: &str) -> String {
        let contenu = self.e.fictif.lieux.contenu(&app().hote, chemin);
        String::from_utf8(contenu.expect(chemin)).unwrap()
    }

    /// Le champ du renommage, ouvert sur l'élément choisi, se valide avec ce nom.
    pub(super) fn nommer(&self, nom: &str) {
        self.e.geste(|p| p.invoke_valider_nom(UN, nom.into()));
        self.tourner();
    }

    /// F2 sur `rang`, puis ce nom.
    pub(super) fn renommer(&self, rang: usize, nom: &str) {
        self.e.choisir(rang);
        self.touche(Key::F2, false);
        self.nommer(nom);
    }

    pub(super) fn erreur_de_nom(&self) -> String {
        self.e.ui.get_erreur_nom().into()
    }

    pub(super) fn occupe(&self) -> bool {
        avec_chantier(|c| c.occupe()) == Some(true)
    }

    /// Tout ce que la fenêtre dit en ce moment.
    pub(super) fn dits(&self) -> String {
        let question = self
            .question()
            .map(|(titre, boutons)| format!("{titre} {} {}", self.message(), boutons.join(" ")));
        format!(
            "{} {} {}",
            self.passager(),
            self.garde(),
            question.unwrap_or_default()
        )
    }
}

/// Suppr comme Maj+Suppr : la même boîte, qui nomme le lieu, et jamais le mot « corbeille » comme une promesse.
#[test]
fn suppr_ne_dit_jamais_corbeille_ailleurs() {
    let c = Copie::nouvelle();
    let avant = c.chez();
    let promet = |dits: &str| {
        let sans = dits.replace("Il n'y a pas de corbeille là-bas", "");
        sans.to_lowercase().contains("corbeille")
    };
    let mut boites = Vec::new();
    for maj in [false, true] {
        c.e.choisir(FICHIER);
        c.touche(Key::Delete, maj);
        let (titre, boutons) = c.question().expect("une question");
        assert_eq!(
            titre,
            "Supprimer définitivement « Cargo.toml » de « app » sur « alpha » ?"
        );
        assert_eq!(boutons, ["Annuler", "Supprimer définitivement"]);
        assert!(c.message().contains("Il n'y a pas de corbeille là-bas"));
        assert!(c.message().contains("tu ne pourras pas le récupérer"));
        assert_eq!(c.e.ui.global::<Conflit>().get_danger(), 1);
        assert!(!promet(&c.dits()), "{}", c.dits());
        assert_eq!(c.chez(), avant);
        boites.push((titre, c.message()));
        c.repondre("Annuler");
    }
    assert_eq!(boites[0], boites[1]);
    assert_eq!(c.chez(), avant);

    c.agir(Action::Supprimer);
    c.repondre("Supprimer définitivement");
    assert!(!c.a("/srv/app/Cargo.toml"));
    assert!(c.a("/srv/app/src/a.txt"));
    assert!(!promet(&c.dits()), "{}", c.dits());
    assert!(c.passager().contains("définitivement"), "{}", c.dits());
    assert!(!c.dits().contains("Ctrl+Z"), "{}", c.dits());
    assert!(c.e.fictif.corbeille.lock().unwrap().is_empty());
    assert_eq!(c.e.noms(Cote::Premier), ["src"]);
    assert_eq!(retenues(), 0);
}

/// Un dossier se compte d'abord, tout ce qu'il porte compris ; Entrée, comme Échap, renonce.
#[test]
fn entree_dans_la_boite_annule() {
    let c = Copie::nouvelle();
    let avant = c.chez();
    c.tout_choisir();
    for touche in [Key::Return, Key::Escape] {
        c.touche(Key::Delete, false);
        let (titre, _) = c.question().expect("une question");
        assert_eq!(
            titre,
            "Supprimer définitivement 2 éléments de « app » sur « alpha » ?"
        );
        let message = c.message();
        assert!(message.contains("3 éléments partiront"), "{message}");
        assert_eq!(c.e.ui.global::<Conflit>().get_office(), 0);
        c.e.banc.laisser_lire(&c.e.ui);
        c.presser(touche);
        assert_eq!(c.question(), None);
        assert_eq!(c.chez(), avant);
        assert!(!c.occupe());
    }
    for geste in [Geste::SupprimerFichier, Geste::SupprimerDossierVide] {
        assert_eq!(c.e.fictif.lieux.compte(geste), 0);
    }
}

/// Une touche déjà partie quand la question surgit n'y répond pas, et ne se garde pas pour plus tard ; Échap ferme toujours.
#[test]
fn une_touche_deja_partie_ne_repond_pas() {
    let c = Copie::nouvelle();
    c.tout_choisir();
    c.touche(Key::Delete, false);
    for touche in [Key::Return, Key::Space] {
        c.presser(touche);
        assert!(c.question().is_some());
    }
    c.e.banc.laisser_lire(&c.e.ui);
    c.tourner();
    assert!(c.question().is_some());
    c.presser(Key::Return);
    assert_eq!(c.question(), None);
    c.touche(Key::Delete, false);
    c.presser(Key::Escape);
    assert_eq!(c.question(), None);
}

/// Un lien s'efface seul, et la boîte le dit : ce qu'il montre reste.
#[test]
fn un_lien_s_efface_jamais_sa_cible() {
    let c = Copie::nouvelle();
    (c.e.fictif.lieux).lien(&app().hote, "/srv/app/a-lien", "/srv/app/src");
    c.touche(Key::F5, false);
    let rang = c.e.noms(Cote::Premier).iter().position(|n| n == "a-lien");
    c.e.choisir(rang.unwrap());
    c.touche(Key::Delete, false);
    assert!(
        c.message().contains("ce qu'il montre reste"),
        "{}",
        c.message()
    );
    c.repondre("Supprimer définitivement");
    assert!(!c.a("/srv/app/a-lien"));
    assert!(c.a("/srv/app/src/a.txt"));
}

/// Ce qui est arrivé dans le dossier derrière la question n'était pas annoncé : rien ne part.
#[test]
fn plus_d_elements_qu_annonce_ne_partent_pas() {
    let c = Copie::nouvelle();
    c.e.choisir(DOSSIER);
    c.touche(Key::Delete, false);
    (c.e.fictif.lieux).fichier(&app().hote, "/srv/app/src/nouveau.txt", "abc");
    let avant = c.chez();
    c.repondre("Supprimer définitivement");
    assert_eq!(c.chez(), avant);
    assert!(c.garde().contains("rien n'a été supprimé"), "{}", c.dits());
}

/// La boîte ouverte, la fenêtre va ailleurs : ce qui part est ce qu'elle a dit.
#[test]
fn la_suppression_ne_suit_pas_la_fenetre() {
    let c = Copie::nouvelle();
    c.e.choisir(FICHIER);
    c.touche(Key::Delete, false);
    aller(c.e.numero, Lieu::ailleurs(lieu(app().hote, "/srv/app/src")));
    c.tourner();
    c.repondre("Supprimer définitivement");
    assert!(c.a("/srv/app/src/a.txt") && !c.a("/srv/app/Cargo.toml"));
}

/// À la racine, rien de ce qui est un dossier, ou un lien qui en tient la place, ne se supprime, ne se renomme ni ne se déplace.
#[test]
fn un_dossier_de_premier_niveau_ne_se_supprime_pas() {
    let c = Copie::depuis(lieu(app().hote, "/"));
    (c.e.fictif.lieux).lien(&app().hote, "/bin", "/usr/bin");
    c.touche(Key::F5, false);
    let avant = c.chez();
    for nom in ["srv", "bin"] {
        let rang = c.e.noms(Cote::Premier).iter().position(|n| n == nom);
        let rang = rang.unwrap();
        for (touche, maj) in [(Key::Delete, false), (Key::Delete, true), (Key::F8, false)] {
            c.e.choisir(rang);
            c.touche(touche, maj);
            assert_eq!(c.question(), None, "{nom}");
            assert!(c.passager().contains("racine"), "{nom} : {}", c.dits());
        }
        c.renommer(rang, "autre");
        assert!(c.passager().contains("racine"), "{nom} : {}", c.dits());
        assert_eq!(c.chez(), avant, "{nom}");
        c.touche(Key::Escape, false);
    }
    assert_eq!(c.arrives(), contient([]));
    assert_eq!(c.e.fictif.lieux.compte(Geste::Renommer), 0);
}

/// F7 de ce PC vers le serveur : dossiers compris ; ce qui est arrivé se choisit, et l'original reste.
#[test]
fn f7_envoie_en_face_et_montre_l_arrivee() {
    let c = Copie::nouvelle();
    fs::create_dir(c.e.banc.chemin(r"b\neuf")).unwrap();
    fs::write(c.e.banc.chemin(r"b\neuf\x.txt"), "x").unwrap();
    c.poser("z.txt", "zzz");
    let avant = c.arrives();
    c.e.geste(|p| p.invoke_prendre(DEUX));
    c.e.texte("a", true, false);
    assert!(c.e.ui.global::<Panneaux>().get_peut_copier());
    assert!(!c.e.ui.global::<Panneaux>().get_peut_deplacer());
    c.f7();
    assert_eq!(c.question(), None);
    assert_eq!(c.contenu("/srv/app/z.txt"), "zzz");
    assert_eq!(c.contenu("/srv/app/neuf/x.txt"), "x");
    assert_eq!(c.arrives(), avant);
    assert_eq!(c.passager(), "2 éléments copiés dans « app ».");
    assert_eq!(
        c.e.noms(Cote::Premier),
        ["neuf", "src", "Cargo.toml", "z.txt"]
    );
    assert_eq!(retenues(), 0);
}

/// Un envoi ne se défait pas : il faudrait effacer là-bas. Ctrl+Z n'en parle pas, et n'y touche pas.
#[test]
fn ctrl_z_d_un_envoi_n_efface_rien() {
    let c = Copie::nouvelle();
    c.poser("z.txt", "zzz");
    c.choisir_en_face(0);
    c.f7();
    assert!(c.a("/srv/app/z.txt"));
    assert!(!c.dits().contains("Ctrl+Z"), "{}", c.dits());
    assert_eq!(avec_chantier(|c| c.annulable()), Some(None));
    let apres = c.chez();
    for cote in [DEUX, UN] {
        c.e.geste(|p| p.invoke_prendre(cote));
        c.ctrl_z();
        assert_eq!(c.chez(), apres);
        assert_eq!(c.arrives(), contient([("z.txt", "zzz")]));
    }
    assert!(c.e.fictif.corbeille.lock().unwrap().is_empty());
}

/// F8 de ce PC vers le serveur : refusé, avec la phrase qui dit quoi faire.
#[test]
fn rien_ne_quitte_ce_pc_pour_un_lieu_sans_corbeille() {
    let c = Copie::nouvelle();
    c.poser("z.txt", "zzz");
    let avant = c.chez();
    c.choisir_en_face(0);
    c.touche(Key::F8, false);
    assert_eq!(c.question(), None);
    assert!(
        c.passager().contains("Copie-le plutôt (F7)"),
        "{}",
        c.dits()
    );
    assert_eq!(c.chez(), avant);
    assert_eq!(c.arrives(), contient([("z.txt", "zzz")]));
}

/// Le nom pris se demande avant que rien ne parte ; « Remplacer » dit ce qui se perd, et n'est pas d'office.
#[test]
fn remplacer_la_bas_dit_ce_qui_se_perd() {
    let c = Copie::nouvelle();
    c.poser("Cargo.toml", "le neuf");
    c.choisir_en_face(0);
    c.f7();
    let (titre, boutons) = c.question().expect("une question");
    assert_eq!(titre, "« Cargo.toml » est déjà dans « app » sur « alpha »");
    let attendus = ["Annuler", "Remplacer", "Ignorer", "Garder les deux"];
    assert_eq!(boutons, attendus);
    assert_eq!(c.e.ui.global::<Conflit>().get_office(), 3);
    let message = c.message();
    for perdu in [
        "efface définitivement l'ancien fichier",
        "pas de corbeille",
        "réglages avancés de l'ancien (droits particuliers, autres noms)",
    ] {
        assert!(message.contains(perdu), "{perdu} : {message}");
    }
    assert_eq!(c.e.fictif.lieux.compte(Geste::EcrireProvisoire), 0);

    c.e.banc.laisser_lire(&c.e.ui);
    c.presser(Key::Return);
    assert_eq!(c.contenu("/srv/app/Cargo.toml"), "abc");
    assert_eq!(c.chez().iter().filter(|n| n.contains("Cargo")).count(), 2);

    c.choisir_en_face(0);
    c.f7();
    c.repondre("Remplacer");
    assert_eq!(c.contenu("/srv/app/Cargo.toml"), "le neuf");
}

/// Un dossier ne se remplace pas : la question ne le propose pas.
#[test]
fn un_dossier_pris_ne_se_remplace_pas() {
    let c = Copie::nouvelle();
    fs::create_dir(c.e.banc.chemin(r"b\src")).unwrap();
    c.poser("z.txt", "zzz");
    c.choisir_en_face(0);
    c.f7();
    let (_, boutons) = c.question().expect("une question");
    assert_eq!(boutons, ["Annuler", "Ignorer", "Garder les deux"]);
    c.repondre("Ignorer");
    assert_eq!(c.contenu("/srv/app/src/a.txt"), "abc");
}

/// Un fichier encore en ligne se télécharge en l'envoyant : cela se demande, avec sa taille.
#[test]
fn un_fichier_du_nuage_se_demande_avant() {
    let c = Copie::nouvelle();
    c.poser("z.txt", "zzz");
    let loin = c.e.banc.chemin(r"b\z.txt");
    recif_sys::attributs::poser(&loin, recif_core::entree::attr::HORS_LIGNE).unwrap();
    let avant = c.chez();
    c.choisir_en_face(0);
    c.f7();
    let (titre, boutons) = c.question().expect("une question");
    assert_eq!(titre, "Télécharger d'abord ?");
    assert_eq!(boutons, ["Annuler", "Télécharger et copier"]);
    assert!(c.message().contains("1 fichier"), "{}", c.message());
    c.repondre("Annuler");
    assert_eq!(c.chez(), avant);
}

/// L'hôte ne répond plus au moment de demander : rien ne part, et la phrase le dit.
#[test]
fn une_panne_avant_la_question_n_envoie_rien() {
    let c = Copie::nouvelle();
    c.poser("z.txt", "zzz");
    let avant = c.chez();
    (c.e.fictif.lieux).rater(&app().hote, Geste::Etat, Panne::DroitRefuse);
    c.choisir_en_face(0);
    c.f7();
    assert!(c.passager().contains("Rien n'a été copié"), "{}", c.dits());
    assert_eq!(c.chez(), avant);
}

/// Lâché sur un dossier du serveur, un fichier de ce PC s'y copie ; Maj ne le fait pas quitter ce PC.
#[test]
fn glisser_de_ce_pc_y_copie_meme_avec_maj() {
    let c = Copie::nouvelle();
    c.poser("z.txt", "zzz");
    let maj = Touches {
        maj: true,
        ..Touches::default()
    };
    for (ou, arrivee) in [
        (
            centre_de(c.e.numero, Cote::Premier, DOSSIER),
            "/srv/app/src/z.txt",
        ),
        (vide_de(c.e.numero, Cote::Premier), "/srv/app/z.txt"),
    ] {
        let (x, y) = ou;
        c.e.fictif.lache.set(Some(Lache { x, y, touches: maj }));
        c.e.geste(|p| p.invoke_glisser_ligne(DEUX, 0, false));
        c.tourner();
        assert_eq!(c.contenu(arrivee), "zzz");
        assert_eq!(c.arrives(), contient([("z.txt", "zzz")]));
    }
}

/// F2 : le nouveau nom, choisi ; Ctrl+Z le rend.
#[test]
fn f2_renomme_et_ctrl_z_rend_l_ancien_nom() {
    let c = Copie::nouvelle();
    c.renommer(FICHIER, "neuf.toml");
    assert_eq!(c.erreur_de_nom(), "");
    assert_eq!(c.e.noms(Cote::Premier), ["src", "neuf.toml"]);
    assert_eq!(noms_choisis(c.e.numero), ["neuf.toml"]);
    c.ctrl_z();
    assert_eq!(c.e.noms(Cote::Premier), NOMS);
    assert!(c.passager().contains("Annulé"), "{}", c.dits());
}

/// L'ancien nom est repris par un autre : Ctrl+Z ne l'écrase pas, et le dit.
#[test]
fn ctrl_z_refuse_un_nom_repris() {
    let c = Copie::nouvelle();
    c.renommer(FICHIER, "neuf.toml");
    (c.e.fictif.lieux).fichier(&app().hote, "/srv/app/Cargo.toml", "un autre");
    c.ctrl_z();
    assert_eq!(c.contenu("/srv/app/Cargo.toml"), "un autre");
    assert_eq!(c.contenu("/srv/app/neuf.toml"), "abc");
    assert!(c.dits().contains("Rien n'a été annulé"), "{}", c.dits());
}

/// Un nom que Windows refuse passe sur un serveur, avec un avertissement ; `/`, jamais.
#[test]
fn un_nom_refuse_par_windows_passe_sur_un_serveur() {
    let c = Copie::nouvelle();
    c.e.choisir(FICHIER);
    c.touche(Key::F2, false);
    c.nommer("a/b");
    assert_ne!(c.erreur_de_nom(), "");
    assert_eq!(c.e.ui.global::<Panneaux>().get_actif(), UN);
    c.nommer("..");
    assert!(c.erreur_de_nom().contains("désignent déjà ce dossier"));
    c.nommer("src");
    assert_ne!(c.erreur_de_nom(), "", "déjà pris");
    c.nommer("12:30");
    assert!(c.a("/srv/app/12:30"));
    assert!(c.dits().contains("Windows n'accepte pas"), "{}", c.dits());
}

/// Ctrl+Maj+N et « Nouveau fichier texte » : un nom libre, choisi, et rien à défaire.
#[test]
fn creer_la_bas() {
    let c = Copie::nouvelle();
    c.e.texte("n", true, true);
    c.tourner();
    assert!(c.a("/srv/app/Nouveau dossier"), "{:?}", c.chez());
    assert_eq!(noms_choisis(c.e.numero), ["Nouveau dossier"]);
    c.touche(Key::Escape, false);
    c.agir(Action::NouveauFichier);
    assert_eq!(c.contenu("/srv/app/Nouveau document texte.txt"), "");
    let apres = c.chez();
    c.touche(Key::Escape, false);
    c.ctrl_z();
    assert_eq!(c.chez(), apres);
}

/// Deux dossiers du même serveur, côte à côte.
fn cote_a_cote() -> Copie {
    let c = Copie::nouvelle();
    c.e.geste(|p| p.invoke_prendre(DEUX));
    aller(c.e.numero, Lieu::ailleurs(lieu(app().hote, "/srv/app/src")));
    c.e.geste(|p| p.invoke_prendre(UN));
    c.tourner();
    assert_eq!(c.e.noms(Cote::Second), ["a.txt"]);
    c
}

/// F8 chez le même hôte : sur place, sans rien recopier ; chaque panneau se relit une fois ; Ctrl+Z le ramène.
#[test]
fn f8_deplace_sur_place_et_ctrl_z_ramene() {
    let c = cote_a_cote();
    c.e.choisir(FICHIER);
    let lus = c.e.fictif.lieux.compte(Geste::Lister);
    c.touche(Key::F8, false);
    assert_eq!(c.question(), None);
    assert_eq!(c.e.noms(Cote::Premier), ["src"]);
    assert_eq!(c.e.noms(Cote::Second), ["a.txt", "Cargo.toml"]);
    assert_eq!(c.e.fictif.lieux.compte(Geste::Lister), lus + 2);
    assert_eq!(c.e.fictif.lieux.compte(Geste::Lire), 0);
    assert_eq!(c.passager(), "1 élément déplacé dans « src ».");
    c.ctrl_z();
    assert_eq!(c.e.noms(Cote::Premier), NOMS);
    assert_eq!(c.e.noms(Cote::Second), ["a.txt"]);
}

/// La liste s'est coupée : « tout » n'est pas tout, et F8 le demande avant.
#[test]
fn f8_sur_une_liste_coupee_se_demande() {
    let c = cote_a_cote();
    let lieux = &c.e.fictif.lieux;
    for nom in ["x", "y"] {
        lieux.fichier(&app().hote, format!("/srv/autre/{nom}"), nom);
    }
    lieux.couper_la_liste_apres(&app().hote, 1, Panne::Coupee);
    aller(c.e.numero, Lieu::ailleurs(lieu(app().hote, "/srv/autre")));
    c.tourner();
    let avant = c.chez();
    c.e.texte("a", true, false);
    c.touche(Key::F8, false);
    let (titre, boutons) = c.question().expect("une question");
    assert_eq!(titre, "La liste de ce dossier est incomplète");
    assert_eq!(boutons, ["Annuler", "Déplacer quand même"]);
    assert_eq!(c.chez(), avant);
    c.repondre("Déplacer quand même");
    let partis = ["x", "y"].map(|nom| c.a(&format!("/srv/app/src/{nom}")));
    assert_ne!(partis[0], partis[1], "{}", c.dits());
}

/// Un autre volume : le serveur refuse, l'avis le dit, et rien ne se copie en repli.
#[test]
fn un_autre_volume_se_dit_sans_copie() {
    let c = cote_a_cote();
    (c.e.fictif.lieux).monter(&app().hote, "/srv/app/src");
    let avant = c.chez();
    c.e.choisir(FICHIER);
    c.touche(Key::F8, false);
    assert_eq!(c.chez(), avant);
    assert!(c.garde().contains("Rien n'a été déplacé"), "{}", c.dits());
    assert_eq!(c.e.fictif.lieux.compte(Geste::EcrireProvisoire), 0);
}

/// F8 vers ce PC : tout se copie, puis l'avis propose d'effacer les originaux, « Garder » d'office.
#[test]
fn f8_vers_ce_pc_propose_les_originaux() {
    let c = Copie::nouvelle();
    let avant = c.chez();
    c.tout_choisir();
    c.touche(Key::F8, false);
    assert_eq!(c.arrives(), tout());
    c.proposer_les_originaux("Supprimer les 2 originaux…");
    let (titre, boutons) = c.question().expect("une question");
    assert_eq!(
        titre,
        "Supprimer définitivement les 2 originaux de « app » sur « alpha » ?"
    );
    assert!(
        c.message().contains("3 éléments en tout"),
        "{}",
        c.message()
    );
    assert_eq!(boutons, ["Garder", "Supprimer définitivement"]);
    c.e.banc.laisser_lire(&c.e.ui);
    c.presser(Key::Return);
    assert_eq!(c.chez(), avant);
    assert!(c.garde().contains("encore sur « alpha »"), "{}", c.dits());

    c.proposer_les_originaux("Supprimer les 2 originaux…");
    // Changé depuis sa copie : il reste.
    (c.e.fictif.lieux).fichier(&app().hote, "/srv/app/Cargo.toml", "changé depuis");
    c.repondre("Supprimer définitivement");
    assert_eq!(c.contenu("/srv/app/Cargo.toml"), "changé depuis");
    assert!(!c.a("/srv/app/src"));
    assert!(!c.garde().contains("encore sur"), "{}", c.garde());
    assert_eq!(retenues(), 0);
}

/// La demande figée derrière la boîte porte chaque élément qu'elle a compté.
#[test]
fn la_demande_porte_ce_qui_est_compte() {
    let c = Copie::nouvelle();
    c.tout_choisir();
    c.touche(Key::Delete, false);
    c.e.fictif.retenir.set(true);
    let conflit = c.e.ui.global::<Conflit>();
    conflit.invoke_repondre(1);
    c.e.tourner();
    {
        let tenues = c.e.fictif.tenues.borrow();
        let [(Demande::Distante(DemandeDistante::Supprimer { noms, quoi, .. }), _)] = &tenues[..]
        else {
            panic!("{} demandes", tenues.len());
        };
        let AEffacer::Recenses(recenses) = quoi else {
            panic!("ce ne sont pas des originaux");
        };
        let mut recenses: Vec<_> = (recenses.iter())
            .map(|r| (r.chemin.affiche(), r.est_un_dossier))
            .collect();
        recenses.sort();
        let attendus = [
            ("/srv/app/Cargo.toml", false),
            ("/srv/app/src", true),
            ("/srv/app/src/a.txt", false),
        ];
        assert_eq!(recenses, attendus.map(|(c, d)| (c.to_owned(), d)));
        assert_eq!(noms.len(), 2);
    }
    c.e.fictif.retenir.set(false);
    c.e.fictif.finir();
    c.tourner();
}

/// Au bouton droit, ou sur la ligne qui change de nom, le refus dit la vraie raison.
#[test]
fn glisser_dit_pourquoi_rien_n_y_arrive() {
    let c = Copie::nouvelle();
    c.poser("z.txt", "zzz");
    let z = c.e.banc.chemin(r"b\z.txt");
    let droit = Touches {
        droit: true,
        ..Touches::default()
    };
    let refus = |ou, touches, permis| {
        let (x, y) = ou;
        refus_du_glisse(
            c.e.numero,
            Lache { x, y, touches },
            permis,
            std::slice::from_ref(&z),
        )
    };
    let copie = EffetsDepot::COPIE;
    let liste = vide_de(c.e.numero, Cote::Premier);
    let dit = refus(liste, droit, copie).expect("un refus");
    assert!(dit.contains("bouton gauche"), "{dit}");
    let dit = refus(liste, Touches::default(), EffetsDepot::DEPLACEMENT).expect("un refus");
    assert!(dit.contains("n'en permet pas la copie"), "{dit}");
    assert_eq!(refus(liste, Touches::default(), copie), None);
    c.e.choisir(FICHIER);
    c.touche(Key::F2, false);
    let ligne = centre_de(c.e.numero, Cote::Premier, FICHIER);
    let dit = refus(ligne, Touches::default(), copie).expect("un refus");
    assert!(dit.contains("en train de changer"), "{dit}");
}

/// Ailleurs pendant le compte d'un dossier : la boîte ne s'ouvre pas sur une liste qu'on ne voit plus.
#[test]
fn le_compte_d_une_liste_quittee_ne_demande_rien() {
    let c = Copie::nouvelle();
    c.e.choisir(DOSSIER);
    let avant = c.chez();
    c.e.ui.invoke_touche_liste(
        char::from(Key::Delete).to_string().into(),
        false,
        false,
        false,
        false,
        false,
    );
    aller(c.e.numero, Lieu::sur(c.e.banc.chemin("a")));
    c.tourner();
    assert_eq!(c.question(), None);
    assert_eq!(c.chez(), avant);
}

/// Un remplacement perdu a peut-être vidé l'ancien : l'envoi qui attendait derrière lui ne part pas seul, il effacerait la copie
/// provisoire.
#[test]
fn rien_ne_part_seul_apres_un_remplacement_douteux() {
    let c = Copie::nouvelle();
    c.poser("Cargo.toml", "le neuf");
    c.poser("z.txt", "zzz");
    let lieux = &c.e.fictif.lieux;
    lieux.pendant(&app().hote, Geste::Remplacer, |faux| {
        faux.fichier(&app().hote, "/srv/app/Cargo.toml", "");
    });
    lieux.rater(&app().hote, Geste::Remplacer, Panne::Incertaine);
    c.e.fictif.retenir.set(true);
    c.choisir_en_face(0);
    c.f7();
    c.e.ui.global::<Conflit>().invoke_repondre(1);
    c.e.tourner();
    c.choisir_en_face(1);
    c.f7();
    c.e.fictif.retenir.set(false);
    c.e.fictif.finir();
    c.tourner();
    assert!(!c.a("/srv/app/z.txt"));
    assert!(
        c.chez().iter().any(|n| n.contains(".partiel")),
        "{:?}",
        c.chez()
    );
    assert_eq!(lieux.compte(Geste::EcrireProvisoire), 1);
    let deux = contient([("Cargo.toml", "le neuf"), ("z.txt", "zzz")]);
    assert_eq!(c.arrives(), deux);
    assert!(c.garde().contains("érifie"), "{}", c.dits());
}
