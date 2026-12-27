//! Entrer dans un conteneur, voir ses journaux, le démarrer, l'arrêter, le redémarrer, lui ou son projet entier (tâche 13c).
//! Rien ne part d'autre que ce que la question a nommé.

use recif_core::distant::docker::{GesteDocker, IdConteneur};
use recif_ui::{Boites, GenreBoite, ReglagesUi, SigneDeBoite};
use slint::{ComponentHandle, SharedString};

use super::*;
use crate::actions::chantier::AvisDeManque;
use crate::liaison::garder;

/// Ce qu'une action a fait partir : son geste, et ses conteneurs dans l'ordre.
fn geste_de(commande: &CommandeDocker) -> Option<(GesteDocker, Vec<IdConteneur>)> {
    let (geste, cibles) = match commande {
        CommandeDocker::Lister | CommandeDocker::Reglages(_) => return None,
        CommandeDocker::Demarrer(cibles) => (GesteDocker::Demarrer, cibles),
        CommandeDocker::Arreter(cibles) => (GesteDocker::Arreter, cibles),
        CommandeDocker::Redemarrer(cibles) => (GesteDocker::Redemarrer, cibles),
    };
    Some((geste, cibles.ids().cloned().collect()))
}

impl Essai {
    /// Les actions reçues par Docker depuis le début, dans l'ordre.
    fn actions(&self) -> Vec<(GesteDocker, Vec<IdConteneur>)> {
        let commandes = self.fictif.lieux.commandes_docker(&self.alpha());
        commandes.iter().filter_map(geste_de).collect()
    }

    fn id(&self, nom: &str) -> IdConteneur {
        IdConteneur::new(&self.ligne(nom).cle[1..]).unwrap()
    }

    fn menu_de(&self, nom: &str) -> Vec<recif_ui::LigneAction> {
        let cle = self.ligne(nom).cle;
        self.docker(|d| d.invoke_menu(UN, cle, 300.0, 200.0, 0.0));
        assert_eq!(self.ui.get_menu_genre(), GenreMenuUi::Actions);
        self.ui.get_menu_actions().iter().collect()
    }

    /// Un clic sur cette ligne de son menu.
    fn par_le_menu(&self, nom: &str, action: ActionUi) {
        let lignes = self.menu_de(nom);
        assert!(lignes.iter().any(|l| l.action == action && l.active));
        self.ui.invoke_choisir_action(action);
        self.tourner();
    }

    /// Ce que son menu n'offre pas, et pourquoi.
    fn refus_au_menu(&self, nom: &str) -> Vec<(ActionUi, String)> {
        let lignes = self.menu_de(nom).into_iter();
        let refus = lignes.filter(|l| !l.separateur && !l.active);
        let refus = refus.map(|l| (l.action, l.pourquoi.into())).collect();
        self.ui.invoke_fermer_menu_actions();
        self.tourner();
        refus
    }

    /// Le titre et le message de la question ouverte.
    fn question(&self) -> (String, String) {
        let boites = self.ui.global::<Boites>();
        assert_eq!(boites.get_genre(), GenreBoite::Confirmation);
        (boites.get_titre().into(), boites.get_message().into())
    }

    fn sans_question(&self) -> bool {
        self.ui.global::<Boites>().get_genre() == GenreBoite::Aucune
    }

    fn confirmer(&self) {
        self.ui.global::<Boites>().invoke_confirmer();
        self.tourner();
    }

    fn presser(&self, touche: Key) {
        let text = SharedString::from(touche);
        let window = self.ui.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
        self.tourner();
    }

    fn bouton_de_l_avis(&self) -> String {
        self.ui.global::<Panneaux>().get_avis_bouton().into()
    }

    fn dans(&self, id: IdConteneur, sudo: bool) -> Programme {
        self.chez_alpha(CommandeDeTerminal::DansConteneur { id, sudo })
    }

    fn journaux(&self, id: IdConteneur, sudo: bool) -> Programme {
        self.chez_alpha(CommandeDeTerminal::Journaux { id, sudo })
    }

    fn chez_alpha(&self, quoi: CommandeDeTerminal) -> Programme {
        let Hote::Serveur(alias) = self.alpha() else {
            unreachable!()
        };
        Programme::Distant { alias, quoi }
    }
}

/// Le terminal et les journaux se notent, sans rien lancer ni demander à Docker : par bouton, menu, Entrée et double-clic.
#[test]
fn l_essai_note_et_ne_lance_rien() {
    let e = Essai::chez_docker();
    let (web, taches, pot) = (e.id("web"), e.id("taches"), e.id("pot"));
    let demandes = e.demandes_a_docker();
    e.bouton_du_projet("web", BoutonDeDocker::Entrer, false);
    e.bouton_du_projet("web", BoutonDeDocker::Journaux, false);
    e.par_le_menu("web", ActionUi::Terminal);
    e.par_le_menu("taches", ActionUi::Journaux);
    // En marche, on y entre ; sinon, ses journaux.
    e.prendre("web");
    e.taper(Key::Return);
    for nom in ["taches", "pot"] {
        let cle = e.ligne(nom).cle;
        e.docker(|d| d.invoke_ouvrir(UN, cle));
    }
    assert_eq!(
        e.partis(),
        [
            e.dans(web.clone(), false),
            e.journaux(web.clone(), false),
            e.dans(web.clone(), false),
            e.journaux(taches.clone(), false),
            e.dans(web, false),
            e.journaux(taches, false),
            e.journaux(pot, false),
        ]
    );
    assert_eq!(e.demandes_a_docker(), demandes);
    // Éteint, le bouton dit pourquoi.
    e.bouton_du_projet("pot", BoutonDeDocker::Entrer, false);
    assert_eq!((e.partis(), e.avis()), (vec![], "Il est en pause.".into()));
    e.intact("terminaux");
}

/// Lu par `sudo`, un conteneur s'ouvre par `sudo`, et sa question le dit.
#[test]
fn sudo_suit_le_conteneur() {
    let e = avec_des_conteneurs();
    e.fictif.lieux.docker_par_sudo(&e.alpha(), true);
    e.barre(DOCKER, false);
    let web = e.id("web");
    e.bouton_du_projet("web", BoutonDeDocker::Entrer, false);
    e.bouton_du_projet("web", BoutonDeDocker::Journaux, false);
    assert_eq!(
        e.partis(),
        [e.dans(web.clone(), true), e.journaux(web, true)]
    );
    e.par_le_menu("web", ActionUi::Arreter);
    assert!(e.question().1.ends_with("\nRécif le fera avec sudo."));
}

/// Un geste qui ne sert pas s'éteint, et dit pourquoi.
#[test]
fn chaque_etat_a_ses_gestes() {
    let e = avec_des_conteneurs();
    for (nom, etat, statut) in [
        ("neuf", "created", "Created"),
        ("boucle", "restarting", "Restarting (1) 5 seconds ago"),
        ("mort", "dead", "Dead"),
        ("part", "removing", "Removal In Progress"),
        ("drole", "bizarre", ""),
    ] {
        (e.fictif.lieux).conteneur(&e.alpha(), "divers", nom, etat, statut);
    }
    e.barre(DOCKER, false);
    let tous = [
        ActionUi::Terminal,
        ActionUi::Demarrer,
        ActionUi::Arreter,
        ActionUi::Redemarrer,
    ];
    let memes = |pourquoi: &str| tous.map(|a| (a, pourquoi.to_owned())).to_vec();
    let sauf = |sert: &[ActionUi], pourquoi: &str| {
        let mut refus = memes(pourquoi);
        refus.retain(|(action, _)| !sert.contains(action));
        refus
    };
    use ActionUi::{Arreter, Demarrer, Redemarrer, Terminal};
    for (nom, attendus) in [
        (
            "web",
            sauf(&[Terminal, Arreter, Redemarrer], "Il est déjà en marche"),
        ),
        ("taches", sauf(&[Demarrer], "Il est arrêté")),
        ("neuf", sauf(&[Demarrer], "Il n'a jamais démarré")),
        ("pot", sauf(&[Arreter, Redemarrer], "Il est en pause")),
        (
            "boucle",
            sauf(&[Arreter, Redemarrer], "Il redémarre en boucle"),
        ),
        ("part", memes("Docker est en train de le supprimer")),
        ("mort", memes("Docker n'a pas fini de le supprimer")),
        ("drole", memes("Récif ne connaît pas son état")),
    ] {
        assert_eq!(e.refus_au_menu(nom), attendus, "{nom}");
    }
    assert!(e.ligne("taches").demarre && !e.ligne("web").demarre);
    // « piege » n'a qu'un conteneur, en pause.
    let refus = e.refus_au_menu("piege");
    let gestes = refus
        .iter()
        .filter(|(a, _)| *a == Demarrer || *a == Arreter);
    let gestes: Vec<_> = gestes.map(|(a, r)| (*a, r.as_str())).collect();
    assert_eq!(gestes, [(Demarrer, "Rien n'y est arrêté")]);
}

#[test]
fn demarrer_part_sans_question() {
    let e = Essai::chez_docker();
    let taches = e.id("taches");
    e.bouton_du_projet("taches", BoutonDeDocker::Demarrer, false);
    assert!(e.sans_question());
    assert_eq!(e.actions(), [(GesteDocker::Demarrer, vec![taches])]);
    assert_eq!(e.avis(), "« taches » est démarré sur alpha.");
    assert_eq!(e.bouton_de_l_avis(), "");
    assert!(!e.ligne("taches").demarre, "la liste s'est relue");
    // Rien n'est à défaire.
    e.texte("z", true, false);
    assert_eq!(e.actions().len(), 1);
}

/// « Annuler » a le clavier : Entrée seule ne fait rien partir (R2570).
#[test]
fn entree_dans_la_question_annule() {
    let e = Essai::chez_docker();
    e.ui.show().unwrap();
    for (action, bouton, signe) in [
        (ActionUi::Arreter, "Arrêter", SigneDeBoite::Arret),
        (ActionUi::Redemarrer, "Redémarrer", SigneDeBoite::Relance),
    ] {
        e.par_le_menu("web", action);
        let boites = e.ui.global::<Boites>();
        assert_eq!(
            (boites.get_bouton().as_str(), boites.get_signe()),
            (bouton, signe)
        );
        e.banc.laisser_lire(&e.ui);
        e.presser(Key::Return);
        assert!(e.sans_question());
        assert_eq!(e.actions(), []);
    }
}

#[test]
fn fermer_ou_perdre_la_question_n_envoie_rien() {
    let e = Essai::chez_docker();
    e.par_le_menu("web", ActionUi::Arreter);
    e.ui.global::<Boites>().invoke_renoncer();
    e.tourner();
    e.confirmer();
    assert_eq!(e.actions(), [], "fermée, elle ne porte plus rien");
    // La question attend une relecture ; l'utilisateur passe à autre chose entre-temps, et le sait.
    let (faux, alpha) = (&e.fictif.lieux, e.alpha());
    let ailleurs = || aller(e.numero, Lieu::ailleurs(app()));
    let autre_ligne = || {
        let cle = e.ligne("relais").cle;
        e.docker(|d| d.invoke_choisir(UN, cle));
    };
    let boite = || e.ui.global::<ReglagesUi>().invoke_ouvrir();
    for (nom, partir) in [
        ("web", &autre_ligne as &dyn Fn()),
        ("boutique", &boite),
        ("boutique", &ailleurs),
    ] {
        faux.taire(&alpha, true);
        e.par_le_menu(nom, ActionUi::Arreter);
        partir();
        e.tourner();
        assert_eq!(e.avis(), "Rien n'a été arrêté : tu es passé à autre chose.");
        assert_eq!(e.bouton_de_l_avis(), "");
        faux.taire(&alpha, false);
        e.tourner();
        assert_ne!(
            e.ui.global::<Boites>().get_genre(),
            GenreBoite::Confirmation
        );
        e.ui.global::<Boites>().invoke_renoncer();
        e.tourner();
    }
    assert_eq!(e.actions(), []);
}

/// Dès le clic, la barre d'état dit ce qui se prépare, et le laisse arrêter.
#[test]
fn la_relecture_avant_une_question_se_voit_et_s_annule() {
    let e = Essai::chez_docker();
    let (faux, alpha) = (&e.fictif.lieux, e.alpha());
    faux.taire(&alpha, true);
    for (nom, action, dit) in [
        ("web", ActionUi::Arreter, "Rien n'a été arrêté."),
        ("boutique", ActionUi::Redemarrer, "Rien n'a été redémarré."),
    ] {
        for par_echap in [false, true] {
            e.par_le_menu(nom, action);
            assert!(e.sans_question());
            assert_eq!(e.avis(), "Je relis alpha…");
            assert_eq!(e.bouton_de_l_avis(), "Annuler");
            match par_echap {
                true => e.taper(Key::Escape),
                false => e.geste(|p| p.invoke_agir_sur_l_avis()),
            }
            assert_eq!((e.avis(), e.bouton_de_l_avis()), (dit.into(), "".into()));
        }
    }
    // La même ligne, reprise, n'annule rien ; et la réponse remplace l'annonce.
    e.par_le_menu("web", ActionUi::Arreter);
    e.prendre("web");
    assert_eq!(e.avis(), "Je relis alpha…");
    faux.taire(&alpha, false);
    e.tourner();
    assert_eq!(e.question().0, "Arrêter « web » ?");
    assert_eq!(e.avis(), "");
    assert_eq!(e.actions(), []);
}

/// Un avis à garder a sa propre ligne : il ne prend pas « Annuler » à la question qui se prépare. Les deux se lisent, et le bouton de
/// chacun ne fait que le sien.
#[test]
fn un_avis_a_garder_laisse_la_question_qui_se_prepare() {
    let e = Essai::chez_docker();
    let (faux, alpha) = (&e.fictif.lieux, e.alpha());
    faux.taire(&alpha, true);
    e.par_le_menu("web", ActionUi::Arreter);
    garder(
        e.numero,
        AvisDeManque::simple("Il manque 2 éléments.".into()),
    );
    e.tourner();
    let garde = || e.ui.global::<Panneaux>().get_avis_garde().avis.texte;
    assert_eq!(garde(), "Il manque 2 éléments.");
    assert_eq!(
        (e.avis(), e.bouton_de_l_avis()),
        ("Je relis alpha…".into(), "Annuler".into())
    );
    e.geste(|p| p.invoke_agir_sur_l_avis());
    assert_eq!(e.avis(), "Rien n'a été arrêté.");
    assert_eq!(garde(), "Il manque 2 éléments.");
    assert_eq!(e.actions(), []);
}

/// La question d'un conteneur, comme celle d'un projet, nomme ceux qui perdraient leur réseau sans être visés.
#[test]
fn la_question_nomme_qui_perd_son_reseau() {
    let e = Essai::chez_docker();
    let (faux, alpha) = (&e.fictif.lieux, e.alpha());
    let [web, relais, taches] = ["web", "relais", "taches"].map(|nom| e.id(nom));
    let voisin = faux.conteneur(&alpha, "boutique", "voisin", "running", "Up 2 days");
    faux.emprunter_le_reseau(&alpha, &taches, &web);
    faux.emprunter_le_reseau(&alpha, &voisin, &web);
    e.taper(Key::F5);
    let derniere = |nom, action| {
        e.par_le_menu(nom, action);
        let message = e.question().1;
        e.ui.global::<Boites>().invoke_renoncer();
        e.tourner();
        message.rsplit("\n\n").next().unwrap().to_owned()
    };
    let seul = "« voisin » passe par son réseau : il n'y aura plus accès tant qu'il n'aura pas redémarré lui aussi.";
    for action in [ActionUi::Arreter, ActionUi::Redemarrer] {
        assert_eq!(derniere("web", action), seul, "« taches » est arrêté");
        assert!(!derniere("boutique", action).contains("réseau"));
    }
    faux.emprunter_le_reseau(&alpha, &relais, &web);
    let deux = |par| {
        format!("{par} : ils n'y auront plus accès tant qu'ils n'auront pas redémarré eux aussi.")
    };
    assert_eq!(
        derniere("web", ActionUi::Redemarrer),
        deux("« voisin » et « relais » passent par son réseau")
    );
    assert_eq!(
        derniere("boutique", ActionUi::Arreter),
        "« relais » passe par le réseau de ce projet : il n'y aura plus accès tant qu'il n'aura pas redémarré lui aussi."
    );
    assert_eq!(e.actions(), []);
}

/// Des conteneurs sans rapport qui disparaissent pendant la relecture n'empêchent pas la question ; celui qu'elle vise, si.
#[test]
fn seul_le_conteneur_vise_peut_manquer_a_la_question() {
    let e = Essai::chez_docker();
    let (faux, alpha) = (&e.fictif.lieux, e.alpha());
    for action in [ActionUi::Arreter, ActionUi::Redemarrer] {
        for nom in ["passant-a", "passant-b"] {
            let passant = faux.conteneur(&alpha, "", nom, "running", "Up 1 second");
            faux.enlever_avant_les_reglages(&alpha, &passant);
        }
        e.par_le_menu("web", action);
        assert!(e.question().0.contains("« web »"));
        assert!(!e.noms_docker().iter().any(|nom| nom.starts_with("passant")));
        e.ui.global::<Boites>().invoke_renoncer();
        e.tourner();
    }
    faux.enlever_avant_les_reglages(&alpha, &e.id("web"));
    e.par_le_menu("web", ActionUi::Arreter);
    assert!(e.sans_question());
    assert_eq!(e.avis(), "Ce conteneur n'est plus là.");
    assert_eq!(e.actions(), []);
}

/// Lancé avec `--rm`, l'arrêter le supprime : la question, le bouton et la fin le disent (R2574).
#[test]
fn arreter_un_conteneur_jetable_se_dit_effacer() {
    let e = Essai::chez_docker();
    let (faux, alpha) = (&e.fictif.lieux, e.alpha());
    let bouton = || e.ui.global::<Boites>().get_bouton().to_string();
    for nom in ["web", "relais"] {
        faux.rendre_jetable(&alpha, &e.id(nom));
    }
    e.par_le_menu("web", ActionUi::Redemarrer);
    assert_eq!(bouton(), "Redémarrer");
    let message = e.question().1;
    assert!(message.ends_with(
        "\n\nSi Docker n'arrive pas à le redémarrer, il l'effacera, avec ce qu'il contient."
    ));
    e.ui.global::<Boites>().invoke_renoncer();
    e.tourner();

    e.par_le_menu("relais", ActionUi::Arreter);
    assert_eq!(bouton(), "Arrêter et effacer");
    assert_eq!(
        e.question(),
        (
            "Arrêter et effacer « relais » ?".to_owned(),
            "Ce conteneur, sur alpha, s'arrêtera : ce qu'il sert ne répondra plus.\n\n\
             Ce conteneur s'efface quand il s'arrête, avec ce qu'il contient : il ne pourra pas redémarrer."
                .to_owned()
        )
    );
    e.confirmer();
    assert_eq!(
        e.avis(),
        "« relais » est arrêté sur alpha, et Docker l'a effacé."
    );
    assert!(!e.noms_docker().contains(&"relais".to_owned()));

    e.par_le_menu("boutique", ActionUi::Arreter);
    assert_eq!(bouton(), "Arrêter et effacer");
    let message = e.question().1;
    assert!(
        message.contains("\n\n« web » s'efface quand il s'arrête, avec ce qu'il contient."),
        "{message}"
    );
    assert!(!message.contains("tant qu'il n'est pas redémarré"));
    e.confirmer();
    assert_eq!(
        e.avis(),
        "« boutique » : tout est arrêté sur alpha, et Docker en a effacé 1."
    );
}

/// Plusieurs conteneurs jetables qui redémarrent : la phrase s'accorde.
#[test]
fn redemarrer_des_conteneurs_jetables_s_accorde() {
    let e = Essai::chez_docker();
    let (faux, alpha) = (&e.fictif.lieux, e.alpha());
    let cache = faux.conteneur(&alpha, "boutique", "cache", "running", "Up 2 days");
    faux.rendre_jetable(&alpha, &e.id("web"));
    faux.rendre_jetable(&alpha, &cache);
    e.par_le_menu("boutique", ActionUi::Redemarrer);
    let message = e.question().1;
    assert!(
        message.contains("il les effacera, avec ce qu'ils contiennent."),
        "{message}"
    );
}

/// Une touche déjà partie quand la question surgit n'y répond pas, et ne se garde pas pour plus tard (R2674).
#[test]
fn une_touche_deja_partie_ne_repond_pas_a_la_question() {
    let e = Essai::chez_docker();
    e.ui.show().unwrap();
    e.par_le_menu("web", ActionUi::Arreter);
    for touche in [Key::Return, Key::Space] {
        e.presser(touche);
        assert!(!e.sans_question());
    }
    e.banc.laisser_lire(&e.ui);
    e.tourner();
    assert!(!e.sans_question());
    e.presser(Key::Return);
    assert!(e.sans_question());
    assert_eq!(e.actions(), []);
}

/// L'arrêt d'un projet compte ceux qui tournent, et dit ceux qui sont déjà arrêtés.
#[test]
fn la_question_ne_compte_que_ceux_qu_elle_arrete() {
    let e = Essai::chez_docker();
    let (faux, alpha) = (&e.fictif.lieux, e.alpha());
    let question = || {
        e.par_le_menu("boutique", ActionUi::Arreter);
        let (titre, message) = e.question();
        e.ui.global::<Boites>().invoke_renoncer();
        e.tourner();
        let phrases: Vec<_> = message.split("\n\n").map(str::to_owned).collect();
        (titre, phrases[0].clone(), phrases[2].clone())
    };
    assert_eq!(
        question(),
        (
            "Arrêter le conteneur de « boutique » qui tourne ?".to_owned(),
            "Sur alpha : « web ».".to_owned(),
            "« taches » est déjà arrêté.".to_owned(),
        )
    );
    faux.conteneur(&alpha, "boutique", "base", "running", "Up 2 days");
    faux.conteneur(&alpha, "boutique", "neuf", "created", "Created");
    assert_eq!(
        question(),
        (
            "Arrêter les 2 conteneurs de « boutique » qui tournent ?".to_owned(),
            "Sur alpha : « base » et « web ».".to_owned(),
            "« neuf » et « taches » sont déjà arrêtés.".to_owned(),
        )
    );
}

/// Un cercle fait par un réseau se dit avant de répondre, et non à la fin.
#[test]
fn la_question_dit_l_ordre_incertain() {
    let e = Essai::chez_docker();
    let (faux, alpha) = (&e.fictif.lieux, e.alpha());
    let [web, taches] = ["web", "taches"].map(|nom| e.id(nom));
    faux.faire_dependre(&alpha, &web, "taches:service_started:false");
    faux.emprunter_le_reseau(&alpha, &taches, &web);
    e.par_le_menu("boutique", ActionUi::Redemarrer);
    let message = e.question().1;
    assert!(
        message.ends_with("Récif n'est pas sûr de l'ordre à suivre entre eux."),
        "{message}"
    );
}

/// « Démarrer tout » part sans question : son infobulle nomme qui il démarre, une préparation finie comprise.
#[test]
fn demarrer_tout_dit_qui_demarre() {
    let e = Essai::chez_docker();
    let infobulle = |nom: &str| {
        let lignes = e.menu_de(nom);
        let ligne = lignes.iter().find(|l| l.action == ActionUi::Demarrer);
        let ligne = ligne.unwrap();
        (ligne.active, ligne.pourquoi.to_string())
    };
    assert_eq!(
        infobulle("boutique"),
        (true, "Démarre « taches », qui est arrêté".into())
    );
    let faux = &e.fictif.lieux;
    faux.conteneur(&e.alpha(), "boutique", "neuf", "created", "Created");
    e.taper(Key::F5);
    assert_eq!(
        infobulle("boutique"),
        (
            true,
            "Démarre « neuf » et « taches », qui sont arrêtés".into()
        )
    );
    assert_eq!(infobulle("taches"), (true, String::new()));
}

/// Le script court peut-être encore là-bas : ses conteneurs restent tenus jusqu'à ce que F5 les ait relus.
#[test]
fn une_fin_inconnue_tient_ses_conteneurs_jusqu_a_f5() {
    let e = Essai::chez_docker();
    let (faux, alpha) = (&e.fictif.lieux, e.alpha());
    let tenu = |nom: &str| {
        let refus = e.refus_au_menu(nom);
        refus.len() >= 3
            && (refus.iter()).all(|(_, r)| r == "Récif ne sait pas si c'est fini : F5 pour voir")
    };
    for (panne, dit) in [
        (
            PanneDocker::TropLong,
            "« web » : arrêt toujours en cours sur alpha. F5 pour voir.",
        ),
        (
            PanneDocker::Incertaine,
            "« web » : Récif ne sait pas si c'est fait. F5 pour voir.",
        ),
    ] {
        faux.rater_l_action(&alpha, panne);
        e.par_le_menu("web", ActionUi::Arreter);
        e.confirmer();
        assert_eq!(e.avis(), dit);
        assert_eq!(e.ligne("web").etat, "Arrêt à vérifier · F5");
        assert!(tenu("web") && tenu("boutique"));
        // Un autre onglet qui lit ses conteneurs n'en sait pas plus, ni un F5 raté.
        e.barre(DOCKER, true);
        assert!(tenu("web"));
        e.geste(|p| p.invoke_fermer_onglet(UN, 1));
        faux.rater_docker(&alpha, PanneDocker::Eteint);
        e.taper(Key::F5);
        assert!(tenu("web"));
        e.taper(Key::F5);
        assert_eq!(
            e.ligne("web").etat,
            "En marche · en bonne santé · depuis 12 h"
        );
        assert_eq!(e.ligne("web").refus, "");
    }
    assert_eq!(e.actions().len(), 2);
}

/// La question s'ouvre sous la souris : un clic parti avant elle, ou le second d'un double-clic, ne lui répond pas.
#[test]
fn la_question_n_entend_pas_un_clic_deja_parti() {
    let e = Essai::chez_docker();
    let clic = |point| e.cliquer(point, PointerEventButton::Left);
    let delai = || e.banc.vivre(Duration::from_millis(400));
    // Où est le bouton rouge ?
    let points = (300..700_u16).step_by(24);
    let mut points = points.flat_map(|y| (300..1400_u16).step_by(60).map(move |x| (x, y)));
    let bouton = points.find_map(|(x, y)| {
        let point = (f32::from(x), f32::from(y));
        e.par_le_menu("web", ActionUi::Arreter);
        e.ui.window().take_snapshot().unwrap();
        delai();
        clic(point);
        e.ui.global::<Boites>().invoke_renoncer();
        e.tourner();
        (e.actions().len() == 1).then_some(point)
    });
    let bouton = bouton.expect("un bouton rouge");
    e.bouton_du_projet("web", BoutonDeDocker::Demarrer, false);
    e.par_le_menu("web", ActionUi::Arreter);
    e.ui.window().take_snapshot().unwrap();
    // Sur le bouton, puis sur le voile.
    for point in [bouton, bouton, (5.0, 5.0)] {
        clic(point);
        assert!(!e.sans_question());
    }
    assert_eq!(e.actions().len(), 2);
    delai();
    clic(bouton);
    assert!(e.sans_question());
    assert_eq!(e.actions().len(), 3);
}

/// Le même nom est alors un autre conteneur (R2571).
#[test]
fn un_conteneur_recree_sous_le_meme_nom_n_est_pas_touche() {
    let e = Essai::chez_docker();
    let web = e.id("web");
    e.par_le_menu("web", ActionUi::Arreter);
    let neuf = e.fictif.lieux.recreer_le_conteneur(&e.alpha(), &web);
    e.confirmer();
    assert_eq!(e.actions(), []);
    assert_eq!(e.avis(), "Ce conteneur n'existe plus.");
    assert_eq!(e.id("web"), neuf, "la liste s'est relue");
}

#[test]
fn deux_clics_n_envoient_qu_une_action() {
    let e = Essai::chez_docker();
    let (faux, web) = (&e.fictif.lieux, e.id("web"));
    faux.retenir_les_actions(&e.alpha(), true);
    e.par_le_menu("web", ActionUi::Arreter);
    e.confirmer();
    e.confirmer();
    let taches = e.ligne("taches").cle;
    for _ in 0..2 {
        let cle = taches.clone();
        e.docker(|d| d.invoke_bouton(UN, cle, BoutonDeDocker::Demarrer, false));
    }
    assert_eq!(e.avis(), "Une action est déjà en cours.");
    faux.retenir_les_actions(&e.alpha(), false);
    e.tourner();
    let mut gestes = e.actions();
    gestes.sort_by_key(|(geste, _)| *geste == GesteDocker::Demarrer);
    let taches = e.id("taches");
    assert_eq!(
        gestes,
        [
            (GesteDocker::Arreter, vec![web]),
            (GesteDocker::Demarrer, vec![taches])
        ]
    );
}

/// La ligne dit ce qui se fait ; un conteneur tenu tient son projet, et l'inverse. Fermer l'onglet n'arrête rien.
#[test]
fn une_action_en_cours_se_voit_et_tient_son_conteneur() {
    let e = Essai::chez_docker();
    let (faux, alpha) = (&e.fictif.lieux, e.alpha());
    let deja = "Une action est déjà en cours";
    faux.retenir_les_actions(&alpha, true);
    e.par_le_menu("web", ActionUi::Arreter);
    e.confirmer();
    let web = e.ligne("web");
    assert_eq!(
        (web.etat.as_str(), web.pastille),
        ("Arrêt…", PastilleUi::Barree)
    );
    assert_eq!(web.refus, deja);
    assert_eq!(e.ligne("taches").refus, "", "lui est libre");
    for nom in ["web", "boutique"] {
        let refus = e.refus_au_menu(nom);
        assert!(
            refus.len() >= 3 && refus.iter().all(|(_, r)| r == deja),
            "{nom}"
        );
    }
    // Les journaux se lisent encore.
    e.bouton_du_projet("web", BoutonDeDocker::Journaux, false);
    assert_eq!(e.partis().len(), 1);
    // Une lecture ne l'attend pas.
    e.taper(Key::F5);
    assert_eq!(e.ligne("web").etat, "Arrêt…");
    e.dans_app();
    faux.retenir_les_actions(&alpha, false);
    e.tourner();
    assert_eq!(e.avis(), "« web » est arrêté sur alpha.");
    assert_eq!(e.noms(Cote::Premier), NOMS, "l'onglet n'a pas bougé");

    // Le projet entier, à l'inverse : ses conteneurs sont tenus, les autres non.
    e.barre(DOCKER, false);
    faux.retenir_les_actions(&alpha, true);
    e.par_le_menu("boutique", ActionUi::Demarrer);
    for nom in ["web", "taches"] {
        assert_eq!(e.ligne(nom).etat, "Démarrage…", "{nom}");
        assert_eq!(e.refus_au_menu(nom).len(), 4);
    }
    assert_eq!(e.ligne("relais").refus, "");
    faux.retenir_les_actions(&alpha, false);
    e.tourner();
    assert_eq!(e.avis(), "« boutique » : tout est démarré sur alpha.");
    assert_eq!(e.ligne("web").refus, "");
}

/// Ratée, elle le dit une fois, montre ce qui est relu, et propose les journaux : elle ne repart pas d'elle-même.
#[test]
fn une_action_ratee_ne_se_retente_pas() {
    let e = Essai::chez_docker();
    let taches = e.id("taches");
    e.fictif
        .lieux
        .rater_l_action(&e.alpha(), PanneDocker::Autre);
    e.bouton_du_projet("taches", BoutonDeDocker::Demarrer, false);
    assert_eq!(e.avis(), "« taches » n'a pas démarré. Docker a refusé.");
    assert_eq!(e.bouton_de_l_avis(), "Voir les journaux");
    e.banc.vivre(Duration::from_secs(600));
    e.tourner();
    assert_eq!(e.actions().len(), 1);
    assert_eq!(e.ligne("taches").refus, "", "rendu à l'utilisateur");
    e.geste(|p| p.invoke_agir_sur_l_avis());
    assert_eq!(e.partis(), [e.journaux(taches, false)]);
    // Trop longue, elle ne se dit ni faite, ni ratée.
    e.fictif
        .lieux
        .rater_l_action(&e.alpha(), PanneDocker::TropLong);
    e.bouton_du_projet("taches", BoutonDeDocker::Demarrer, false);
    assert_eq!(
        e.avis(),
        "« taches » : démarrage toujours en cours sur alpha. F5 pour voir."
    );
    assert_eq!(e.bouton_de_l_avis(), "");
}

/// Elle porte ce qu'elle a montré : la liste, le choix et l'onglet changent derrière elle sans la changer.
#[test]
fn la_question_nomme_ce_qui_partira() {
    let e = Essai::chez_docker();
    let (faux, alpha, web) = (&e.fictif.lieux, e.alpha(), e.id("web"));
    e.par_le_menu("web", ActionUi::Arreter);
    let question = e.question();
    assert_eq!(
        question,
        (
            "Arrêter « web » ?".to_owned(),
            "Ce conteneur de « boutique », sur alpha, s'arrêtera : \
             ce qu'il sert ne répondra plus tant qu'il n'est pas redémarré."
                .to_owned()
        )
    );
    faux.conteneur(&alpha, "atelier", "avant", "running", "Up 2 days");
    aller(e.numero, Lieu::ailleurs(app()));
    e.tourner();
    assert_eq!(e.question(), question);
    e.confirmer();
    assert_eq!(e.actions(), [(GesteDocker::Arreter, vec![web])]);
    assert_eq!(e.avis(), "« web » est arrêté sur alpha.");

    // Un projet se relit juste avant sa question, et ne part pas s'il a changé depuis.
    e.barre(DOCKER, false);
    let neuf = faux.conteneur(&alpha, "atelier", "neuf", "running", "Up 2 days");
    e.par_le_menu("atelier", ActionUi::Redemarrer);
    let (titre, message) = e.question();
    assert_eq!(titre, "Redémarrer les 2 conteneurs de « atelier » ?");
    assert!(
        message.starts_with("Sur alpha : « avant » et « neuf ».\n\n"),
        "{message}"
    );
    faux.enlever_le_conteneur(&alpha, &neuf);
    e.confirmer();
    assert_eq!(e.actions().len(), 1);
    assert_eq!(
        e.avis(),
        "« atelier » a changé entre-temps : rien n'est fait."
    );
}

/// Cinq noms, puis un compte ; ce qui démarrera en plus ; et des dossiers mêlés se disent.
#[test]
fn la_question_d_un_projet_dit_tout() {
    let e = avec_des_conteneurs();
    let (faux, alpha) = (&e.fictif.lieux, e.alpha());
    let mut ids = Vec::new();
    for rang in 1..=8 {
        let (etat, statut) = match rang {
            1 | 2 => ("exited", "Exited (0) 3 weeks ago"),
            _ => ("running", "Up 2 days"),
        };
        ids.push(faux.conteneur(&alpha, "usine", &format!("poste-{rang}"), etat, statut));
    }
    e.brut([
        "melange-a",
        "x",
        "running",
        "Up 1 hour",
        "melange",
        "/srv/a",
        "a",
    ]);
    e.brut([
        "melange-b",
        "x",
        "running",
        "Up 1 hour",
        "melange",
        "/srv/b",
        "b",
    ]);
    e.barre(DOCKER, false);
    e.par_le_menu("usine", ActionUi::Redemarrer);
    assert_eq!(e.question().0, "Redémarrer les 8 conteneurs de « usine » ?");
    assert_eq!(
        e.question().1.split("\n\n").collect::<Vec<_>>(),
        [
            "Sur alpha : « poste-1 », « poste-2 », « poste-3 », « poste-4 », « poste-5 » et 3 autres.",
            "Ce projet redémarrera : ce qu'il sert ne répondra plus pendant quelques secondes.",
            "Les 2 qui sont arrêtés démarreront aussi.",
        ]
    );
    e.confirmer();
    assert_eq!(e.actions(), [(GesteDocker::Redemarrer, ids)]);
    assert_eq!(e.avis(), "« usine » : tout a redémarré sur alpha.");
    e.par_le_menu("melange", ActionUi::Arreter);
    let message = e.question().1;
    assert!(message.starts_with(
        "Ses conteneurs viennent de plusieurs dossiers : ce sont peut-être plusieurs projets du même nom.\n\n"
    ));
    e.ui.global::<Boites>().invoke_renoncer();
    e.tourner();
    assert_eq!(e.actions().len(), 1);
}

/// Ni le sens de lecture, ni la longueur, ni un retour à la ligne d'un nom ne déguisent la question.
#[test]
fn un_nom_hostile_dans_la_question() {
    let e = avec_des_conteneurs();
    let long = "a".repeat(5_000);
    for nom in ["\u{202E}bew", "web\n\nRien ne s'arrête. »", &long] {
        e.brut([nom, "x", "running", "Up 1 hour", nom, "/srv/x", "x"]);
    }
    e.barre(DOCKER, false);
    let hostiles: Vec<_> = (e
        .lignes()
        .into_iter()
        .filter(|l| !l.groupe && l.dossier.is_empty()))
    .filter(|l| !["web", "taches", "pot", "relais"].contains(&l.nom.as_str()))
    .collect();
    assert_eq!(hostiles.len(), 3);
    for ligne in hostiles {
        e.docker(|d| d.invoke_menu(UN, ligne.cle, 300.0, 200.0, 0.0));
        e.ui.invoke_choisir_action(ActionUi::Arreter);
        e.tourner();
        let (titre, message) = e.question();
        for texte in [&titre, &message] {
            assert!(!texte.contains(['\u{202E}', '\n']), "{texte:?}");
            assert!(texte.chars().count() < 260, "{texte:?}");
        }
        assert!(titre.starts_with("Arrêter « ") && titre.ends_with(" » ?"));
        e.ui.global::<Boites>().invoke_renoncer();
        e.tourner();
    }
    assert_eq!(e.actions(), []);
}

/// Docker nomme ce projet comme il veut : aucune commande ne porte ce nom, seuls partent les identifiants de ses conteneurs.
/// Ceux de `compose run`, lancés à part, ne se visent pas.
#[test]
fn le_nom_d_un_projet_ne_part_jamais() {
    let e = avec_des_conteneurs();
    let (faux, alpha) = (&e.fictif.lieux, e.alpha());
    let nom = "-f /etc/passwd; reboot";
    let un = e.brut_rendu(["un", "x", "running", "Up 1 hour", nom, "/srv/x", "un"]);
    let seul = e.brut_rendu([
        "seul",
        "x",
        "running",
        "Up 1 hour",
        "a-part",
        "/srv/y",
        "seul",
    ]);
    faux.lancer_a_part(&alpha, &seul);
    e.barre(DOCKER, false);
    e.par_le_menu(nom, ActionUi::Arreter);
    assert_eq!(
        e.question().0,
        format!("Arrêter le conteneur de « {nom} » ?")
    );
    e.confirmer();
    assert_eq!(e.actions(), [(GesteDocker::Arreter, vec![un])]);
    let refus = e.refus_au_menu("a-part");
    let a_part = refus
        .iter()
        .filter(|(_, r)| r == "Ses conteneurs ont été lancés à part");
    assert_eq!(a_part.count(), 3);
}

/// Le conteneur part sous son menu ouvert, ou pendant la relecture qui précède la question de son projet.
#[test]
fn une_ligne_partie_ne_fait_rien_partir() {
    let e = Essai::chez_docker();
    let (faux, alpha) = (&e.fictif.lieux, e.alpha());
    e.menu_de("relais");
    faux.enlever_le_conteneur(&alpha, &e.id("relais"));
    e.taper(Key::F5);
    assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Aucun);
    assert_eq!(e.avis(), "Ce conteneur n'est plus là.");
    for nom in ["web", "taches"] {
        faux.enlever_le_conteneur(&alpha, &e.id(nom));
    }
    e.par_le_menu("boutique", ActionUi::Arreter);
    assert!(e.sans_question());
    assert_eq!(e.avis(), "Ce projet n'est plus là.");
    assert_eq!(e.noms_docker(), ["piege", "pot"], "la liste s'est relue");
    // Le serveur ne répond plus : pas de question à l'aveugle.
    faux.rater_docker(&alpha, PanneDocker::Eteint);
    e.par_le_menu("piege", ActionUi::Arreter);
    assert!(e.sans_question());
    assert_eq!(
        e.avis(),
        "Rien n'a été arrêté. Docker ne tourne pas sur ce serveur."
    );
    // La liste se lit, mais pas ce que l'arrêt entraînerait.
    for (nom, action, dit) in [
        (
            "piege",
            ActionUi::Redemarrer,
            "Rien n'a été redémarré. Docker a refusé.",
        ),
        (
            "pot",
            ActionUi::Arreter,
            "Rien n'a été arrêté. Docker a refusé.",
        ),
    ] {
        faux.rater_les_reglages(&alpha, PanneDocker::Autre);
        e.par_le_menu(nom, action);
        assert!(e.sans_question());
        assert_eq!(e.avis(), dit);
    }
    assert_eq!(e.actions(), []);
}
