//! Les fenêtres d'un rendu : la première, et une seconde sur le même dossier pour les gestes qui en
//! demandent deux.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use recif_core::disposition::Cote;
use recif_core::historique::Lieu;
use recif_core::pages::LieuSansPage;
use recif_sys::systeme;
use recif_ui::{FenetrePrincipale, Rect};
use slint::platform::software_renderer::MinimalSoftwareWindow;
use slint::platform::{WindowAdapter, WindowEvent};
use slint::{ComponentHandle, Model, PhysicalSize};

use super::plateforme::Commandes;
use super::scenario::{Quelle, Scenario};
use super::{Rendu, fictif};
use crate::liaison::Liaison;
use crate::navigation::decrit::{Depart, FenetreDecrite};
use crate::vie::relais::{self, Relais};
use crate::{fenetre, journal, liaison, pages};

/// Les fenêtres que les gestes ont demandées, pas encore ouvertes.
pub(super) type Demandees = Rc<RefCell<Vec<FenetreDecrite>>>;

/// Sans `Vie`, c'est le rendu qui ouvre les fenêtres demandées ([`Rendu::ouvrir_les_demandees`]), et
/// compte les changements de la session, que rien n'écrit.
pub(super) fn brancher_le_relais() -> (Demandees, Rc<Cell<u32>>) {
    let (demandees, changements) = (Demandees::default(), Rc::<Cell<u32>>::default());
    let (file, compte) = (Rc::clone(&demandees), Rc::clone(&changements));
    relais::poser(Relais {
        ouvrir: Box::new(move |decrite| file.borrow_mut().push(decrite)),
        session_changee: Box::new(move || compte.set(compte.get() + 1)),
        vues_changees: Box::new(|| {}),
        pages_changees: Box::new(liaison::pages::pages_changees),
        reglages_changes: Box::new(liaison::reglages::reglages_changes),
        recents_changes: Box::new(liaison::recents::recents_changes),
        dire: Box::new(liaison::dire_ou_l_on_est),
        activee: Box::new(|_| {}),
    });
    (demandees, changements)
}

/// Une fenêtre hors écran et sa liaison ; lâchée, elle est fermée.
pub(super) struct Montree {
    pub numero: u64,
    pub ui: FenetrePrincipale,
    pub fenetre: Rc<MinimalSoftwareWindow>,
    _liaison: Rc<RefCell<Liaison>>,
}

impl Montree {
    /// Une fenêtre sur `depart`, à la taille de `lu` ; son échelle est encore 1 (voir
    /// [`Self::sur_son_ecran`]).
    pub fn nouvelle(lu: &Scenario, depart: &Depart, commandes: &Commandes) -> Result<Self, String> {
        let numero = liaison::reserver();
        let ui = fenetre::composer(numero).map_err(|e| format!("Fenêtre non composée : {e}"))?;
        // La taille en pixels d'abord, comme `Vie`.
        let (largeur, hauteur) = lu.taille_image();
        ui.window().set_size(PhysicalSize::new(largeur, hauteur));
        // Rien n'est posé par `exterieur::poser` : disques, espace et favoris restent fictifs.
        let liaison = liaison::brancher(numero, &ui, depart, lu.apercu);
        // Sans barre de titre maison, les zones qu'elle aurait annoncées à Windows vont au journal.
        ui.on_zones_titre(|_, agrandir, actives| {
            let bloc = |r: &Rect| format!("{}..{}", r.x, r.x + r.largeur);
            let actives: Vec<String> = actives.iter().map(|r| bloc(&r)).collect();
            journal::info(format_args!(
                "Annonce des zones du titre : agrandir {}, actives {}",
                bloc(&agrandir),
                actives.join(" ")
            ));
        });
        ui.invoke_annoncer_zones();
        ui.show()
            .map_err(|e| format!("Fenêtre non montrée : {e}"))?;
        let fenetre = commandes
            .fenetre
            .borrow()
            .clone()
            .ok_or("Slint n'a pas créé de fenêtre")?;
        // Active, comme une fenêtre qu'on vient d'ouvrir.
        fenetre.dispatch_event(WindowEvent::WindowActiveChanged(true));
        Ok(Self {
            numero,
            ui,
            fenetre,
            _liaison: liaison,
        })
    }

    /// Windows vient de la créer : elle apprend l'échelle de son écran, ses pixels restent.
    pub fn sur_son_ecran(self, lu: &Scenario) -> Self {
        self.fenetre
            .dispatch_event(WindowEvent::ScaleFactorChanged {
                scale_factor: lu.echelle,
            });
        self.fenetre.set_size(self.fenetre.size());
        self
    }
}

impl Rendu<'_> {
    /// Ouvre ce qu'un onglet lâché dehors a demandé : la seconde fenêtre. Les gestes restent à la
    /// première ; le journal dit la place demandée.
    pub(super) fn ouvrir_les_demandees(&mut self) -> Result<(), String> {
        for decrite in self.demandees.take() {
            if self.seconde.is_some() {
                return Err("un onglet lâché dehors : la seconde fenêtre est déjà là".to_owned());
            }
            if let Some(voulue) = &decrite.place {
                let r = voulue.place.rect;
                journal::info(format_args!(
                    "Fenêtre demandée en ({}, {}) : {} × {} px",
                    r.gauche,
                    r.haut,
                    r.largeur(),
                    r.hauteur()
                ));
            }
            // Comme `Vie`, quand Windows ne crée pas la fenêtre.
            if fictif()?.lancements_en_panne.get() {
                journal::info("Fenêtre demandée, mais pas née (panne simulée)");
                if let Some(ferme) = decrite.a_rendre {
                    liaison::rendre_l_onglet(*ferme);
                }
                continue;
            }
            let depart = Depart::Fenetre(decrite);
            let neuve = Montree::nouvelle(self.scenario, &depart, self.commandes)?;
            // Le dossier est souvent lu avant que Windows ne crée la fenêtre.
            self.pomper_pour(neuve.numero)?;
            self.seconde = Some(neuve.sur_son_ecran(self.scenario));
        }
        Ok(())
    }

    /// Les gestes suivants vont à la fenêtre `quelle`.
    pub(super) fn passer_a(&mut self, quelle: Quelle) -> Result<(), String> {
        let dossier = Depart::Dossier(self.dossier.to_path_buf());
        if quelle == Quelle::Rouverte {
            // Comme `Vie::fermer`, puis `Vie::montrer` d'une fenêtre gardée en réserve.
            liaison::suspendre(self.numero);
            liaison::recommencer(self.numero, dossier, self.scenario.apercu);
            return Ok(());
        }
        if quelle == Quelle::Autre && self.seconde.is_none() {
            let seconde = Montree::nouvelle(self.scenario, &dossier, self.commandes)?
                .sur_son_ecran(self.scenario);
            self.seconde = Some(seconde);
        }
        let vers = match (quelle, &self.seconde) {
            (Quelle::Autre, Some(seconde)) => seconde,
            _ => &self.premiere,
        };
        self.numero = vers.numero;
        self.ui = vers.ui.clone_strong();
        self.fenetre = Rc::clone(&vers.fenetre);
        if matches!(quelle, Quelle::Fermee | Quelle::Partante)
            && let Some(fermee) = self.seconde.take()
        {
            // Comme `Vie::lacher`, d'une fenêtre que rien ne retient, ou dont la vidéo ou le document
            // s'en va encore.
            fermee
                .ui
                .hide()
                .map_err(|e| format!("Fenêtre non cachée : {e}"))?;
            liaison::finir(fermee.numero);
            if quelle == Quelle::Partante {
                self.partantes.push(fermee);
            }
        }
        self.fenetre.request_redraw();
        Ok(())
    }
}

/// Ce que le journal dit d'un lieu : son dossier, ou « page Projets ». D'un hôte distant, son genre seulement.
fn texte_du_lieu(lieu: &Lieu) -> String {
    if let Some(ailleurs) = &lieu.ailleurs {
        let genre = ailleurs.hote().map_or("un téléphone", |hote| hote.genre());
        return format!("un lieu distant, chez {genre}");
    }
    let Some(id) = &lieu.page else {
        return lieu.chemin.display().to_string();
    };
    match id.lieu() {
        None => {
            let nom = pages::avec(|pages| pages.page(id).map(|page| page.nom.clone()));
            format!("page {}", nom.ok().flatten().unwrap_or_default())
        }
        Some(LieuSansPage::Corbeille) => "la corbeille".to_owned(),
        Some(LieuSansPage::Recents) => "les Récents".to_owned(),
    }
}

/// Écrit au journal le dossier de chaque onglet de la fenêtre `numero`, une ligne par onglet
/// (« Onglet 1 (montré) : C:\… », ou « Onglet 1 (montré) du second panneau (actif) : C:\… » à deux
/// panneaux) : les tests y lisent ce qu'aucune image ne montre, le dossier d'un onglet caché.
pub(super) fn noter_les_onglets(numero: u64) {
    let Some(panneaux) = liaison::emplacements(numero) else {
        journal::info("Onglets illisibles : la fenêtre travaille encore");
        return;
    };
    let double = panneaux.len() > 1;
    for panneau in &panneaux {
        let cote = match panneau.cote {
            _ if !double => "",
            Cote::Premier => " du premier panneau",
            Cote::Second => " du second panneau",
        };
        let actif = if double && panneau.actif {
            " (actif)"
        } else {
            ""
        };
        for (i, lieu) in panneau.onglets.iter().enumerate() {
            let montre = if i == panneau.montre {
                " (montré)"
            } else {
                ""
            };
            journal::info(format_args!(
                "Onglet {}{montre}{cote}{actif} : {}",
                i + 1,
                texte_du_lieu(lieu)
            ));
        }
    }
}

/// Écrit au journal le nombre de fenêtres visibles du processus ; une erreur s'il y en a.
pub(super) fn verifier_aucune_fenetre_visible() -> Result<(), String> {
    let visibles = systeme::fenetres_visibles_du_processus();
    let fenetres = match visibles {
        0 | 1 => format!("{visibles} fenêtre visible"),
        n => format!("{n} fenêtres visibles"),
    };
    journal::info(&fenetres);
    if visibles == 0 {
        Ok(())
    } else {
        Err(format!("Le rendu a montré une fenêtre : {fenetres}"))
    }
}

/// Une seconde après le dernier geste, plus rien ne doit être animé : au repos, Récif ne redessine
/// rien. Un minuteur encore armé, qui réveillerait Récif, se dit au journal : une animation d'image en
/// garde un, voulu.
pub(super) fn verifier_le_repos(fenetre: &MinimalSoftwareWindow) -> Result<(), String> {
    if fenetre.window().has_active_animations() {
        return Err("Une animation tourne encore une seconde après le dernier geste".to_owned());
    }
    if let Some(delai) = slint::platform::duration_until_next_timer_update() {
        journal::info(format_args!(
            "Au repos, un minuteur reste armé : {} ms",
            delai.as_millis()
        ));
    }
    Ok(())
}
