//! Le rendu hors écran : `recif.exe --rendu <scénario.toml> --sortie <image.png> [--echelle e]
//! [--theme sombre|clair]` rend l'interface de Récif dans une image PNG, sans créer aucune
//! fenêtre. Les tâches visibles s'en servent pour se vérifier : l'image ne dépend que du
//! scénario (et des icônes du système), jamais du temps qui passe ni des disques de la machine.
//!
//! Le déroulé :
//! 1. le dossier d'essai `%TEMP%\recif-rendu\<nom du scénario>` est fait à neuf (`essai`) ;
//! 2. la plateforme hors écran est posée (`plateforme`) ; la fenêtre principale est composée et
//!    branchée sur le dossier d'essai, avec les réglages par défaut et l'extérieur fictif
//!    (rien n'est lu ni écrit des données de l'utilisateur) ;
//! 3. la boucle est pompée jusqu'au repos (plus rien dans la file, aucune minuterie due,
//!    aucun ouvrier attendu), puis chaque geste est fait et suivi d'une pompe ;
//! 4. l'horloge du rendu avance d'une seconde (fin des animations, si Windows les veut), l'image est dessinée
//!    jusqu'à ce qu'elle ne change plus ; les fenêtres visibles du processus sont comptées
//!    (aucune n'est permise) avant que la fenêtre ne soit lâchée, puis l'image est écrite ;
//! 5. le dossier d'essai est supprimé, même en cas d'erreur.

mod essai;
mod exterieur_fictif;
mod fenetres;
mod frappe;
mod medias;
#[cfg(test)]
mod mesures;
mod plateforme;
mod pointeur;
pub mod reglages_communs;
mod scenario;

use std::error::Error;
use std::fmt::Display;
use std::fs::File;
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use recif_core::depot::EffetsDepot;
use recif_core::requete::{Portee, Recherche};
use recif_sys::donnees::Fichiers;
use recif_sys::systeme;
use recif_ui::{ComparaisonProfonde, FenetrePrincipale, HoteDeLaBarre, Panneaux, SectionAilleurs};
use slint::platform::WindowEvent;
use slint::platform::software_renderer::MinimalSoftwareWindow;
use slint::{ComponentHandle, Model, PhysicalSize, Rgb8Pixel};

use crate::actions::chantier::{DELAI_PROGRESSION, EnCours};
use crate::exterieur::Muet;
use crate::{fenetre, journal, liaison, pages, theme};
use essai::DossierEssai;
use exterieur_fictif::{fictif, operation_reelle_en_cours, regler_le_fictif};
use fenetres::{
    Demandees, Montree, noter_les_onglets, verifier_aucune_fenetre_visible, verifier_le_repos,
};
use plateforme::Commandes;
use scenario::{Element, Geste, OperationsDuRendu, Scenario, dans, element_de, page_de};

pub use scenario::Theme;

/// Au-delà, le rendu renonce à attendre (garde-fou, jamais une attente voulue). Large : quand plusieurs copies
/// compilent ensemble, un rendu de 5 s a pris plus de 60.
const GARDE_FOU: Duration = Duration::from_secs(180);
/// L'attente d'un ouvrier, d'un tour de pompe au suivant.
const ATTENTE: Duration = Duration::from_millis(20);
/// Les dessins successifs permis avant que l'image ne se stabilise.
const DESSINS_MAX: usize = 10;
/// Ce dont l'horloge avance avant l'image : les animations sont finies.
const FIN_DES_ANIMATIONS: Duration = Duration::from_secs(1);

/// Rend `scenario` dans l'image `sortie` ; `echelle` et `theme` remplacent ceux du scénario.
pub fn lancer(
    scenario: &Path,
    sortie: &Path,
    echelle: Option<f32>,
    theme: Option<Theme>,
) -> Result<(), Box<dyn Error>> {
    let debut = Instant::now();
    journal::nommer_les_elements();
    let illisible = |e: &dyn Display| format!("Scénario illisible ({}) : {e}", scenario.display());
    let texte = std::fs::read_to_string(scenario).map_err(|e| illisible(&e))?;
    let mut lu = Scenario::lire(&texte).map_err(|e| illisible(&e))?;
    lu.echelle = echelle.unwrap_or(lu.echelle);
    lu.theme = theme.unwrap_or(lu.theme);
    let elements = lu.elements().map_err(|e| illisible(&e))?;
    let dossier_du_scenario = scenario.parent().unwrap_or(Path::new("."));
    let medias = medias::resoudre(&lu.medias, dossier_du_scenario).map_err(|e| illisible(&e))?;
    let nom = scenario
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .ok_or_else(|| illisible(&"sans nom de fichier"))?;
    let (largeur, hauteur) = lu.taille_image();
    journal::info(format_args!(
        "Rendu de {} : {largeur} × {hauteur} px (échelle {}), thème {}, {} éléments, {} médias, \
         {} gestes, aperçu {}",
        scenario.display(),
        lu.echelle,
        lu.theme.nom(),
        elements.len(),
        medias.len(),
        lu.gestes.len(),
        if lu.apercu { "ouvert" } else { "fermé" }
    ));
    // Une image d'avant ne doit pas passer pour celle-ci si le rendu échoue.
    match std::fs::remove_file(sortie) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            return Err(format!("Ancienne image {} non supprimée : {e}", sortie.display()).into());
        }
        _ => {}
    }

    let commandes =
        plateforme::poser().map_err(|e| format!("Plateforme du rendu impossible : {e}"))?;
    let essai = DossierEssai::preparer(&nom, &elements, &medias)?;
    let image = dessiner(&lu, &essai.chemin, sortie, &commandes)?;
    if lu.operations == OperationsDuRendu::Reelles {
        essai::noter_les_fichiers(&essai.chemin, &essai.chemin)
            .map_err(|e| format!("Dossier d'essai non relu : {e}"))?;
    }
    ecrire_png(sortie, &image)?;
    journal::info(format_args!(
        "Image écrite : {} ({} × {} px) en {} ms",
        sortie.display(),
        image.largeur,
        image.hauteur,
        debut.elapsed().as_millis()
    ));
    Ok(())
}

/// Une image dessinée : ses pixels, ligne par ligne.
struct Image {
    largeur: u32,
    hauteur: u32,
    pixels: Vec<Rgb8Pixel>,
}

/// Compose la fenêtre sur `dossier`, fait les gestes et rend l'image, après avoir vérifié
/// qu'aucune fenêtre du processus n'est visible. La fenêtre et sa liaison sont lâchées au
/// retour : plus rien ne tient le dossier d'essai ouvert.
fn dessiner(
    lu: &Scenario,
    dossier: &Path,
    sortie: &Path,
    commandes: &Commandes,
) -> Result<Image, String> {
    regler_le_fictif(lu, dossier)?;
    let (demandees, changements) = fenetres::brancher_le_relais();
    let premiere = Montree::nouvelle(lu, &lu.depart(dossier), commandes)?.sur_son_ecran(lu);
    let taille = premiere.fenetre.size();
    let mut rendu = Rendu {
        commandes,
        scenario: lu,
        numero: premiere.numero,
        dossier,
        sortie,
        ui: premiere.ui.clone_strong(),
        fenetre: premiere.fenetre.clone(),
        premiere,
        seconde: None,
        partantes: Vec::new(),
        demandees,
        pointeur: None,
        echelle: lu.echelle,
        image: Image {
            largeur: taille.width,
            hauteur: taille.height,
            pixels: vec![Rgb8Pixel::default(); taille.width as usize * taille.height as usize],
        },
    };
    rendu.pomper()?;
    rendu.stabiliser()?;
    for (rang, geste) in lu.gestes.iter().enumerate() {
        rendu
            .faire(geste)
            .map_err(|e| format!("Geste {} : {e}", rang + 1))?;
        // Un geste « aussitot » suit celui-ci dans le même tour de boucle : ni pompe ni dessin
        // entre eux.
        if lu.gestes.get(rang + 1).is_some_and(Geste::aussitot) {
            continue;
        }
        rendu.pomper()?;
        rendu.stabiliser()?;
    }
    rendu.finir_l_image()?;
    noter_les_onglets(rendu.numero);
    journal::info(format_args!(
        "Session : {} changements annoncés",
        changements.get()
    ));
    let avis = rendu.ui.get_etat_avis().texte;
    if !avis.is_empty() {
        journal::info(format_args!("Avis : {avis}"));
    }
    let garde = rendu.ui.global::<Panneaux>().get_avis_garde().avis.texte;
    if !garde.is_empty() {
        journal::info(format_args!("Avis gardé : {garde}"));
    }
    let bilan = rendu.ui.global::<ComparaisonProfonde>().get_bilan();
    if !bilan.is_empty() {
        journal::info(format_args!("Comparaison : {bilan}"));
    }
    // Compté tant que la fenêtre et sa liaison vivent : c'est là qu'une fenêtre montrée par
    // erreur se verrait.
    verifier_aucune_fenetre_visible()?;
    journal::info(format_args!(
        "Mémoire privée : {}, {} au plus haut",
        journal::mo(systeme::memoire_privee()),
        journal::mo(systeme::memoire_au_plus_haut())
    ));
    Ok(rendu.image)
}

/// La fenêtre hors écran en cours de rendu.
struct Rendu<'a> {
    commandes: &'a Commandes,
    scenario: &'a Scenario,
    premiere: Montree,
    seconde: Option<Montree>,
    /// Celles qui, fermées, attendent encore leur vidéo ou leur document.
    partantes: Vec<Montree>,
    /// Les fenêtres demandées par un onglet lâché dehors, à ouvrir.
    demandees: Demandees,
    /// Celle qui reçoit les gestes et se dessine.
    numero: u64,
    /// Le dossier d'essai : les chemins des gestes y sont relatifs.
    dossier: &'a Path,
    /// L'image du rendu ; les photos vont à côté.
    sortie: &'a Path,
    ui: FenetrePrincipale,
    fenetre: Rc<MinimalSoftwareWindow>,
    /// Le point du dernier `survol`, en pixels physiques : celui d'un bouton de la souris.
    pointeur: Option<(i32, i32)>,
    /// L'échelle du rendu : les gestes `taille` et `survol` en ont besoin.
    echelle: f32,
    image: Image,
}

impl Rendu<'_> {
    /// Fait tourner la boucle jusqu'au repos : la file vide, aucune minuterie due à l'heure du
    /// rendu, et aucun ouvrier attendu par la fenêtre. L'horloge du rendu ne bouge pas.
    fn pomper(&self) -> Result<(), String> {
        self.pomper_pour(self.numero)
    }

    /// [`Self::pomper`], pour la fenêtre `numero`.
    fn pomper_pour(&self, numero: u64) -> Result<(), String> {
        let limite = Instant::now() + GARDE_FOU;
        loop {
            let travaux = self.commandes.file.prendre();
            let actif = !travaux.is_empty();
            for travail in travaux {
                travail();
            }
            slint::platform::update_timers_and_animations();
            if self.commandes.file.arret_demande() {
                return Err("Récif a demandé l'arrêt de sa boucle pendant le rendu".into());
            }
            let minuterie_due =
                slint::platform::duration_until_next_timer_update() == Some(Duration::ZERO);
            let tourne = actif || minuterie_due || !self.commandes.file.vide();
            if !tourne && liaison::au_repos(numero) && !operation_reelle_en_cours()? {
                return Ok(());
            }
            if Instant::now() > limite {
                let attentes = if tourne {
                    "la boucle d'événements tourne encore".to_owned()
                } else {
                    liaison::ce_qui_la_retient(numero)
                };
                // L'erreur va au journal avec l'arrêt de Récif (`main`).
                return Err(format!(
                    "Le rendu attend encore au bout de {} s : {attentes}",
                    GARDE_FOU.as_secs()
                ));
            }
            if !tourne {
                // Un ouvrier travaille : sa réponse arrivera par la file.
                self.commandes.file.attendre(ATTENTE);
            }
        }
    }

    /// Dessine tant que l'image le demande (un dessin peut lancer des mesures qui la changent,
    /// barre d'adresse comprise), en pompant entre deux dessins.
    fn stabiliser(&mut self) -> Result<(), String> {
        for _ in 0..DESSINS_MAX {
            let largeur = self.image.largeur as usize;
            let pixels = &mut self.image.pixels;
            let dessine = self.fenetre.draw_if_needed(|moteur| {
                moteur.render(pixels, largeur);
            });
            if !dessine {
                return Ok(());
            }
            self.pomper()?;
        }
        Err(format!(
            "L'image change encore après {DESSINS_MAX} dessins (une animation sans fin ?)"
        ))
    }

    /// Laisse finir les animations, puis dessine l'image du moment.
    fn finir_l_image(&mut self) -> Result<(), String> {
        // Sans animations, l'image d'après le dernier geste est déjà la dernière.
        if self.scenario.animations {
            self.commandes.horloge.avancer(FIN_DES_ANIMATIONS);
        }
        self.pomper()?;
        self.fenetre.request_redraw();
        self.stabiliser()?;
        verifier_le_repos(&self.fenetre)
    }

    /// Fait `geste` sur la fenêtre hors écran, et sur elle seule.
    fn faire(&mut self, geste: &Geste) -> Result<(), String> {
        match geste {
            Geste::Choisir { nom, .. } => return self.cliquer_ligne(nom, false),
            Geste::Ajouter { nom, .. } => return self.cliquer_ligne(nom, true),
            &Geste::Touche {
                texte,
                ctrl,
                maj,
                alt,
                repetitions,
                ..
            } => return self.presser(texte, [ctrl, maj, alt], repetitions),
            Geste::Saisie { texte, .. } => texte.chars().for_each(|c| self.taper(c)),
            Geste::Partout(texte) => {
                let recherche = Recherche {
                    texte: texte.clone(),
                    portee: Portee::Partout,
                    ..Recherche::default()
                };
                liaison::recherche::chercher(self.numero, recherche);
            }
            &Geste::Clic { x, y, bouton, maj } => self.cliquer(x, y, bouton, maj),
            &Geste::Survol { x, y, ctrl } => self.survoler(x, y, ctrl),
            Geste::Appui(appui) => self.appuyer(appui),
            &Geste::Relache { x, y, bouton } => return self.relacher(x, y, bouton),
            &Geste::Molette {
                x,
                y,
                pas,
                maj,
                ctrl,
            } => self.tourner_la_molette(x, y, pas, maj, ctrl),
            &Geste::Taille { largeur, hauteur } => {
                let physique = |l: f32| (l * self.echelle).round().max(1.0) as u32;
                self.fenetre
                    .set_size(PhysicalSize::new(physique(largeur), physique(hauteur)));
                let taille = self.fenetre.size();
                self.image = Image {
                    largeur: taille.width,
                    hauteur: taille.height,
                    pixels: vec![
                        Rgb8Pixel::default();
                        taille.width as usize * taille.height as usize
                    ],
                };
            }
            Geste::Photo(nom) => {
                self.pomper()?;
                self.finir_l_image()?;
                ecrire_png(&self.sortie.with_file_name(nom), &self.image)?;
            }
            &Geste::Attendre(duree) => {
                self.commandes.horloge.avancer(duree);
                journal::info(format_args!("Attendu : {} ms", duree.as_millis()));
            }
            &Geste::Fenetre(quelle) => return self.passer_a(quelle),
            Geste::PressePapiers { chemins, coupes } => {
                let fictif = fictif()?;
                let chemins = chemins
                    .iter()
                    .map(|c| {
                        c.components()
                            .fold(self.dossier.to_path_buf(), |p, c| p.join(c))
                    })
                    .collect();
                fictif.presse_papiers.replace(Some(Fichiers {
                    chemins,
                    coupes: *coupes,
                    d_ailleurs: false,
                }));
                // Comme le `WM_CLIPBOARDUPDATE` que Windows enverrait.
                liaison::actions::presse_papiers_change();
            }
            Geste::Operation {
                libelle,
                genre,
                part,
                autres,
            } => {
                // Lancée il y a plus de 400 ms : sa ligne se montre, comme dans la liaison.
                let depuis = Instant::now()
                    .checked_sub(DELAI_PROGRESSION + FIN_DES_ANIMATIONS)
                    .ok_or("horloge trop jeune pour une opération déjà en cours")?;
                let en_cours = EnCours {
                    id: 0,
                    genre: *genre,
                    libelle: libelle.clone(),
                    part: *part,
                    autres: *autres,
                    depuis,
                };
                if !liaison::actions::montrer_operation(&self.ui, Some(&en_cours)) {
                    return Err("la ligne de l'opération ne s'est pas montrée".into());
                }
            }
            Geste::Apparait(element) => return self.faire_apparaitre(element),
            Geste::Disparait(nom) => return self.faire_disparaitre(nom),
            Geste::Renomme { nom, en } => return self.renommer(nom, en),
            Geste::Remplace { nom, par } => return self.remplacer(nom, par),
            Geste::Jonction { nom, cible } => return self.poser_une_jonction(nom, cible),
            Geste::Montre(nom) => return self.attendre_l_onglet_sur(nom),
            Geste::Range { page, element } => {
                let (page, element) = (page_de(page)?, element_de(element, self.dossier)?);
                pages::changer(|pages| pages.ajouter(&page, [element]))
                    .map_err(|_| "les pages ne sont pas lues")?;
            }
            &Geste::DoublonsEnCours(part) => {
                if !liaison::outils::doublons::montrer_en_cours(self.numero, part) {
                    return Err("la boîte des doublons n'est pas ouverte".into());
                }
            }
            &Geste::Action(action) => self.ui.invoke_choisir_action(action),
            Geste::Archive(bilan) => fictif()?.archives.borrow_mut().push_back(bilan.clone()),
            &Geste::ComparaisonEnCours(part) => {
                if !liaison::outils::profondeur::montrer_en_cours(self.numero, part) {
                    return Err("aucune comparaison de tout n'est allumée".into());
                }
            }
            Geste::Avis(texte) => liaison::dire(self.numero, texte.clone()),
            Geste::Manque(manque) => liaison::garder(self.numero, manque.clone()),
            Geste::MenuDeWindows(choix) => {
                fictif()?.choix_du_menu.replace(Some(choix.clone()));
            }
            Geste::Repond => drop(fictif()?.muet.take()),
            Geste::NeRepondPlus(dossier) => {
                let muet = Muet::sans_reponse(dans(self.dossier, dossier));
                fictif()?.muet.replace(Some(muet));
            }
            Geste::SeTait(nom) => {
                let lieux = &fictif()?.lieux;
                let hote = lieux.nomme(nom).ok_or("se_tait : aucun hôte de ce nom")?;
                lieux.taire(&hote, true);
            }
            Geste::Docker(alias) => {
                let section = self.ui.global::<SectionAilleurs>();
                let hotes = section.get_hotes();
                let est_lui = |hote: HoteDeLaBarre| !hote.docker && hote.nom == alias.as_str();
                let serveur = hotes.iter().position(est_lui);
                let serveur = serveur.ok_or("docker : aucun serveur de ce nom")?;
                section.invoke_ouvrir(serveur as i32 + 1, false);
            }
            &Geste::Theme(theme) => {
                // Comme l'annonce de Windows, que chaque vraie fenêtre relaie.
                let clair = theme == Theme::Clair;
                fictif()?.applis_en_clair.set(clair);
                theme::windows_a_change(clair);
            }
            &Geste::Relus(faites) => fictif()?.finir_les_relectures(faites),
            &Geste::EverythingLance(repond) => fictif()?.finir_le_lancement(repond),
            &Geste::LancementsEnPanne(oui) => fictif()?.lancements_en_panne.set(oui),
            &Geste::VideoSansFenetre(oui) => {
                fictif()?.video_sans_fenetre.set(oui);
            }
            &Geste::CibleDepot { x, y } => {
                if liaison::depot::essayer_un_glisse(self.numero, x, y, None) == EffetsDepot::AUCUN
                {
                    return Err(format!(
                        "cible_depot : rien ne reçoit un dépôt en ({x}, {y})"
                    ));
                }
            }
            &Geste::Depot { x, y, droit } => {
                liaison::depot::essayer_un_glisse(self.numero, x, y, Some(droit));
            }
            &Geste::Lache(lache) => fictif()?.lache.set(Some(lache)),
            &Geste::Souris(sens) => liaison::geste(self.numero, sens, self.pointeur),
            Geste::Office(evenement) => liaison::nouvelle_d_office(self.numero, evenement.clone()),
            &Geste::Lecteur(evenement) => liaison::nouvelle_du_lecteur(self.numero, evenement),
            Geste::Suspendre { .. } => liaison::suspendre(self.numero),
            &Geste::Active(active) => {
                self.fenetre
                    .dispatch_event(WindowEvent::WindowActiveChanged(active));
                // Comme le `WM_SETFOCUS` ou le `WM_KILLFOCUS` que Windows enverrait à la vraie
                // fenêtre.
                if active {
                    fenetre::clavier_revenu(self.ui.as_weak(), self.numero);
                } else {
                    fenetre::clavier_parti(self.numero);
                }
            }
        }
        Ok(())
    }

    /// Crée `element` dans le dossier d'essai, puis pompe jusqu'à ce que la surveillance l'ait
    /// apporté à la liste (son premier composant : le dossier créé en route, s'il y en a un).
    fn faire_apparaitre(&self, element: &Element) -> Result<(), String> {
        essai::ajouter(self.dossier, std::slice::from_ref(element), &[])?;
        let nom = element
            .chemin
            .components()
            .next()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .unwrap_or_default();
        self.attendre_la_liste(&nom, true)
    }

    /// Supprime `nom` du dossier d'essai, puis pompe jusqu'à ce que la surveillance l'ait retiré de la
    /// liste ou, si c'est le dossier montré, jusqu'à ce que l'onglet le dise parti.
    fn faire_disparaitre(&self, nom: &str) -> Result<(), String> {
        let chemin = self.dossier.join(nom);
        let montre = self.dossier_montre().as_ref() == Some(&chemin);
        let fait = if chemin.is_dir() {
            std::fs::remove_dir_all(&chemin)
        } else {
            std::fs::remove_file(&chemin)
        };
        fait.map_err(|e| format!("« {nom} » n'a pas pu être supprimé : {e}"))?;
        if montre {
            let parti = || liaison::dossier_en_erreur(self.numero) == Some(true);
            return self.attendre(parti, || format!("l'onglet montre encore « {nom} »"));
        }
        self.attendre_la_liste(nom, false)
    }

    /// Renomme `nom` en `en` dans le dossier d'essai, comme un autre programme. S'il était dans
    /// la liste, pompe jusqu'à ce que la surveillance y ait apporté son nouveau nom.
    fn renommer(&self, nom: &str, en: &str) -> Result<(), String> {
        let liste = self.rang_de(nom).is_some();
        std::fs::rename(self.dossier.join(nom), self.dossier.join(en))
            .map_err(|e| format!("« {nom} » n'a pas pu être renommé « {en} » : {e}"))?;
        if liste {
            self.attendre_la_liste(en, true)
        } else {
            Ok(())
        }
    }

    /// Réécrit `nom` avec le contenu de `par`, dans le dossier d'essai, comme un autre programme,
    /// puis pompe jusqu'à ce que la liste montre sa nouvelle taille.
    fn remplacer(&self, nom: &str, par: &str) -> Result<(), String> {
        let taille = || {
            let mut lignes = liaison::lignes_du_panneau_actif(self.numero).into_iter();
            lignes.find(|l| l.nom == nom).map(|l| l.taille)
        };
        let avant = taille().ok_or_else(|| format!("« {nom} » n'est pas dans la liste"))?;
        std::fs::read(self.dossier.join(par))
            .and_then(|contenu| std::fs::write(self.dossier.join(nom), contenu))
            .map_err(|e| format!("« {nom} » n'a pas pu être réécrit : {e}"))?;
        let change = || taille().is_some_and(|t| t != avant);
        self.attendre(change, || {
            format!("« {nom} » n'a pas changé de taille dans la liste")
        })
    }

    /// Crée dans le dossier d'essai la jonction `nom` vers son dossier `cible`, comme un autre
    /// programme, puis pompe jusqu'à ce que la surveillance l'ait apportée à la liste.
    fn poser_une_jonction(&self, nom: &str, cible: &str) -> Result<(), String> {
        recif_sys::jonction::creer(&self.dossier.join(nom), &self.dossier.join(cible))
            .map_err(|e| format!("la jonction « {nom} » vers « {cible} » : {e}"))?;
        // Dans un sous-dossier, aucune liste ne la montre encore.
        if nom.contains(['/', '\\']) {
            return Ok(());
        }
        self.attendre_la_liste(nom, true)
    }

    /// Le dossier de l'onglet montré.
    fn dossier_montre(&self) -> Option<PathBuf> {
        let panneaux = liaison::emplacements(self.numero)?;
        let actif = panneaux.into_iter().find(|p| p.actif)?;
        let montre = actif.onglets.into_iter().nth(actif.montre)?;
        Some(montre.chemin)
    }

    /// Pompe jusqu'à ce que l'onglet montré soit sur un dossier nommé `nom`.
    fn attendre_l_onglet_sur(&self, nom: &str) -> Result<(), String> {
        let montre = || self.dossier_montre();
        let y_est = || montre().is_some_and(|chemin| chemin.file_name() == Some(nom.as_ref()));
        self.attendre(y_est, || {
            let montre = montre();
            format!("l'onglet montré n'est pas allé sur « {nom} » (il montre {montre:?})")
        })
    }

    /// Pompe jusqu'à ce que la liste montre la ligne `nom` (`montree`), ou ne la montre plus.
    fn attendre_la_liste(&self, nom: &str, montree: bool) -> Result<(), String> {
        let quoi = if montree { "apparu dans" } else { "parti de" };
        self.attendre(
            || self.rang_de(nom).is_some() == montree,
            || format!("« {nom} » n'est pas {quoi} la liste"),
        )
    }

    /// Pompe jusqu'à ce que `arrive` soit vrai ; trop tard, l'erreur dit `manque`.
    fn attendre(
        &self,
        arrive: impl Fn() -> bool,
        manque: impl Fn() -> String,
    ) -> Result<(), String> {
        let limite = Instant::now() + GARDE_FOU;
        loop {
            self.pomper()?;
            if arrive() {
                return Ok(());
            }
            if Instant::now() > limite {
                let secondes = GARDE_FOU.as_secs();
                return Err(format!("{} au bout de {secondes} s", manque()));
            }
            // La surveillance répond sur un ouvrier : sa nouvelle arrivera par la file.
            self.commandes.file.attendre(ATTENTE);
        }
    }

    /// Le rang de l'élément `nom` (à plat, son chemin) dans la liste du panneau actif, qu'il se voie ou non.
    fn rang_de(&self, nom: &str) -> Option<usize> {
        let mut lignes = liaison::lignes_du_panneau_actif(self.numero).into_iter();
        lignes.position(|ligne| match nom.rsplit_once('\\') {
            Some((dossier, nom)) => {
                let debut = dossier.strip_suffix(ligne.dernier_dossier.as_str());
                debut == Some(ligne.sous_dossier.as_str()) && ligne.nom == nom
            }
            None => ligne.sous_dossier.is_empty() && ligne.nom == nom,
        })
    }

    /// Comme un clic sur la ligne `nom` (un Ctrl+clic avec `ctrl`) : une cellule donne à Slint ce
    /// même rang, quel que soit le défilement.
    fn cliquer_ligne(&self, nom: &str, ctrl: bool) -> Result<(), String> {
        // Une fiche peut porter un autre nom que son dossier. Chercher son libellé tel qu'il
        // s'écrit dans la liste avant de chercher le fichier par son chemin réel.
        let chemin = dans(self.dossier, Path::new(nom));
        let affiche = || {
            let montre = crate::exterieur::avec(|e| e.chemin_montre(&chemin));
            self.rang_de(montre.to_str()?)
        };
        let rang = if let Some(rang) = self.rang_de(nom).or_else(affiche) {
            i32::try_from(rang).map_err(|_| format!("« {nom} » : rang {rang} trop grand"))?
        } else {
            liaison::rang_du_chemin(self.numero, &chemin)
                .ok_or_else(|| format!("« {nom} » n'est pas dans la liste"))?
        };
        let panneaux = self.ui.global::<Panneaux>();
        panneaux.invoke_cliquer_ligne(panneaux.get_actif(), rang, ctrl, false);
        Ok(())
    }
}

/// Écrit `image` en PNG, RGB 8 bits ; l'erreur nomme le fichier.
fn ecrire_png(sortie: &Path, image: &Image) -> Result<(), String> {
    essayer_d_ecrire(sortie, image)
        .map_err(|e| format!("Image {} non écrite : {e}", sortie.display()))
}

fn essayer_d_ecrire(sortie: &Path, image: &Image) -> Result<(), Box<dyn Error>> {
    if let Some(dossier) = sortie.parent() {
        std::fs::create_dir_all(dossier)?;
    }
    let mut encodeur = png::Encoder::new(
        BufWriter::new(File::create(sortie)?),
        image.largeur,
        image.hauteur,
    );
    encodeur.set_color(png::ColorType::Rgb);
    encodeur.set_depth(png::BitDepth::Eight);
    let mut ecrivain = encodeur.write_header()?;
    let octets: Vec<u8> = image.pixels.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    ecrivain.write_image_data(&octets)?;
    ecrivain.finish()?;
    Ok(())
}
