//! Le tableau « Ce qui marche ailleurs » du plan : ce que chaque action fait, chez un serveur et sur un téléphone, telle que la
//! barre, « Plus », le clic droit et le clavier la reçoivent.

use recif_core::depot::Touches;
use recif_core::distant::Serie;
use recif_ui::ApercuUi;
use slint::Model;

use super::rapporter::{Copie, contient};
use super::*;
use crate::actions::{CibleMenu, ligne, lignes_de_la_barre, lignes_du_menu, lignes_du_plus};
use crate::liaison::depot::Lache;
use crate::liaison::essais::{contexte, vide_de};

/// Ce que le tableau dit d'une action.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Dit {
    Oui,
    /// Non, et la raison qui se lit la contient.
    Non(&'static str),
    /// Aucun menu ne la montre ; demandée quand même, elle ne fait rien.
    Cachee,
}

const ICI: &str = "sur les disques de ce PC";
const SANS_OBJET: &str = "Pas dans un lieu distant";

/// `un_dossier` : ce qui est choisi, seul.
fn du_tableau(action: Action, telephone: bool, un_dossier: bool) -> Dit {
    match action {
        Action::Couper
        | Action::Copier
        | Action::Coller
        | Action::CopierEnFace
        | Action::DeplacerEnFace
        | Action::Renommer
        | Action::NouveauDossier
        | Action::NouveauFichier
        | Action::Supprimer
        | Action::SupprimerDefinitivement
        | Action::CopierChemin
        | Action::Ouvrir
        | Action::Annuler => Dit::Oui,
        Action::OuvrirNouvelOnglet | Action::OuvrirEnFace if un_dossier => Dit::Oui,
        // Sans objet sur un fichier, comme sur ce PC : le menu ne les montre pas.
        Action::OuvrirNouvelOnglet | Action::OuvrirEnFace => Dit::Cachee,
        Action::Terminal | Action::ClaudeCode | Action::Codex if !telephone => Dit::Oui,
        Action::Terminal | Action::ClaudeCode | Action::Codex => Dit::Non("téléphone"),
        Action::EpinglerAuxFavoris | Action::RetirerDesFavoris | Action::AjouterALaSoundboard => {
            Dit::Cachee
        }
        Action::PlusDOptions => Dit::Non("menu de Windows"),
        Action::Proprietes
        | Action::OuvrirAvec
        | Action::AjouterAUnePage
        | Action::VsCode
        | Action::RenommerEnLot
        | Action::Compresser
        | Action::ExtraireIci
        | Action::Etiqueter
        | Action::TrouverLesDoublons => Dit::Non(ICI),
        Action::ComparerEnProfondeur | Action::ToutLire => Dit::Non("à travers le réseau"),
        Action::OuvrirEmplacement
        | Action::Restaurer
        | Action::ViderLaCorbeille
        | Action::EffacerLesRecents
        | Action::Remontrer
        | Action::MontrerLesMasques
        | Action::TrierLesJeux
        | Action::LancerLeJeu
        | Action::OuvrirLesSauvegardes
        | Action::AjouterUnJeu
        | Action::ChoisirLeProgramme
        | Action::ChoisirLesSauvegardes
        | Action::ChoisirUneImage => Dit::Non(SANS_OBJET),
    }
}

#[test]
fn un_serveur_multimedia_se_copie_vers_ce_pc_sans_pouvoir_etre_modifie() {
    let c = Copie::nouvelle();
    let lieux = &c.e.fictif.lieux;
    let hote = lieux.multimedia("Maison");
    lieux.fichier(&hote, "/Fichiers/été.md", "abc");
    aller(c.e.numero, Lieu::ailleurs(lieu(hote.clone(), "/Fichiers")));
    c.tourner();
    c.e.choisir(0);
    let ici = contexte(c.e.numero);
    let avant = lieux.tout(&hote);
    for action in [
        Action::Couper,
        Action::Coller,
        Action::Renommer,
        Action::Supprimer,
        Action::SupprimerDefinitivement,
        Action::NouveauDossier,
        Action::NouveauFichier,
        Action::DeplacerEnFace,
        Action::Terminal,
        Action::ClaudeCode,
        Action::Codex,
    ] {
        assert!(!ligne(action, &ici).active, "{action:?}");
        c.agir(action);
    }
    for cible in [CibleMenu::Lignes, CibleMenu::Fond] {
        assert!(
            lignes_du_menu(cible, &ici)
                .into_iter()
                .flatten()
                .all(|l| l.active)
        );
    }
    c.e.texte("x", true, false);
    c.presser(Key::Delete);
    assert!(c.question().is_none());
    assert!(c.e.fictif.lances.borrow().is_empty());
    assert!(ligne(Action::Copier, &ici).active);
    assert!(ligne(Action::CopierChemin, &ici).active);
    c.f7();
    assert_eq!(c.arrives()["été.md"], "abc");
    assert_eq!(lieux.tout(&hote), avant);
    c.choisir_en_face(0);
    let face = contexte(c.e.numero);
    assert!(face.lecture_seule_en_face);
    assert!(!ligne(Action::CopierEnFace, &face).active);
}

#[test]
fn le_tableau_du_plan_est_vrai_chez_un_serveur() {
    le_tableau_du_plan_est_vrai(false);
}

#[test]
fn le_tableau_du_plan_est_vrai_sur_un_telephone() {
    le_tableau_du_plan_est_vrai(true);
}

fn onglets(c: &Copie) -> usize {
    let onglets = c.e.ui.global::<Panneaux>().get_onglets_1().onglets;
    onglets.row_count()
}

/// Le lieu distant de ces essais : `/srv/app` chez un serveur, ou `/sdcard`.
fn le_lieu(telephone: bool) -> LieuDistant {
    match telephone {
        false => app(),
        true => lieu(Hote::Telephone(Serie::new("SERIE-1").unwrap()), "/sdcard"),
    }
}

fn le_tableau_du_plan_est_vrai(telephone: bool) {
    let ici = le_lieu(telephone);
    let hote = ici.hote.clone();
    let c = Copie::depuis(ici.clone());
    if telephone {
        let lieux = &c.e.fictif.lieux;
        lieux.fichier(&ici.hote, "/sdcard/note.txt", "abc");
        aller(c.e.numero, Lieu::ailleurs(ici));
        c.e.texte(&char::from(Key::F5).to_string(), false, false);
    }
    // De quoi annuler, et de quoi coller.
    c.renommer(FICHIER, "renomme.txt");
    c.ctrl("c");
    for rang in [DOSSIER, FICHIER] {
        c.e.choisir(rang);
        let contexte = contexte(c.e.numero);
        let menus = [CibleMenu::Lignes, CibleMenu::Fond];
        let des_menus = (menus.iter()).flat_map(|m| lignes_du_menu(*m, &contexte));
        let montrees: Vec<Action> = (des_menus.chain(lignes_de_la_barre(&contexte)))
            .chain(lignes_du_plus(&contexte))
            .flatten()
            .map(|ligne| ligne.action)
            .collect();
        for action in TOUTES {
            let dit = du_tableau(action, telephone, rang == DOSSIER);
            let quoi = format!("{action:?}, téléphone {telephone}, rang {rang}");
            let ligne = ligne(action, &contexte);
            match dit {
                Dit::Oui => assert!(ligne.active, "{quoi} : {}", ligne.pourquoi),
                Dit::Cachee => {
                    assert!(!ligne.active, "{quoi}");
                    assert!(!montrees.contains(&action), "{quoi}");
                    let montre = || (onglets(&c), c.e.noms(Cote::Premier), c.e.noms(Cote::Second));
                    let avant = montre();
                    c.agir(action);
                    assert_eq!(montre(), avant, "{quoi}");
                }
                Dit::Non(raison) => {
                    assert!(!ligne.active, "{quoi}");
                    assert!(
                        ligne.pourquoi.contains(raison),
                        "{quoi} : {}",
                        ligne.pourquoi
                    );
                    // Demandée quand même (une touche), elle dit sa raison et ne fait rien.
                    let avant = c.e.fictif.lieux.tout(&hote);
                    c.agir(action);
                    assert!(c.passager().contains(raison), "{quoi} : {}", c.passager());
                    assert_eq!(c.e.fictif.lieux.tout(&hote), avant, "{quoi}");
                    assert!(c.arrives().is_empty(), "{quoi}");
                }
            }
        }
        // Le clic droit ne propose rien d'éteint ; la barre et « Plus » disent pourquoi.
        for ligne in menus
            .iter()
            .flat_map(|m| lignes_du_menu(*m, &contexte))
            .flatten()
        {
            assert!(ligne.active, "{:?}", ligne.action);
        }
        let barre = lignes_de_la_barre(&contexte).into_iter();
        for ligne in barre.chain(lignes_du_plus(&contexte)).flatten() {
            assert!(
                ligne.active || !ligne.pourquoi.is_empty(),
                "{:?}",
                ligne.action
            );
        }
    }
}

#[test]
fn chaque_oui_du_tableau_se_fait_chez_un_serveur() {
    chaque_oui_du_tableau_se_fait(false);
}

#[test]
fn chaque_oui_du_tableau_se_fait_sur_un_telephone() {
    chaque_oui_du_tableau_se_fait(true);
}

/// Chaque action permise, demandée par son vrai chemin sur un élément neuf, fait ce qu'elle dit.
fn chaque_oui_du_tableau_se_fait(telephone: bool) {
    let ici = le_lieu(telephone);
    let c = Copie::depuis(ici.clone());
    let b = Lieu::sur(c.e.banc.chemin("b"));
    for un_dossier in [true, false] {
        let permises = TOUTES
            .into_iter()
            .filter(|a| du_tableau(*a, telephone, un_dossier) == Dit::Oui);
        for (rang, action) in permises.enumerate() {
            let genre = if un_dossier { "dossier" } else { "fichier" };
            let nom = format!("{genre}-{rang}");
            let neuf = Neuf::choisi(&c, &ici, nom, un_dossier);
            neuf.eprouver(action);
            // Le panneau de droite revient au dossier de ce PC.
            c.a_droite();
            aller(c.e.numero, b.clone());
            c.e.tourner();
        }
    }
}

/// Un élément neuf d'un lieu distant, seul choisi.
struct Neuf<'a> {
    c: &'a Copie,
    ici: &'a LieuDistant,
    nom: String,
    un_dossier: bool,
}

impl<'a> Neuf<'a> {
    fn choisi(c: &'a Copie, ici: &'a LieuDistant, nom: String, un_dossier: bool) -> Self {
        let neuf = Self {
            c,
            ici,
            nom,
            un_dossier,
        };
        let chemin = neuf.chemin(&neuf.nom);
        let lieux = &c.e.fictif.lieux;
        if un_dossier {
            lieux.fichier(&ici.hote, format!("{chemin}/dedans.txt"), "abc");
        } else {
            lieux.fichier(&ici.hote, &chemin, "abc");
        }
        c.e.geste(|p| p.invoke_prendre(UN));
        aller(c.e.numero, Lieu::ailleurs(ici.clone()));
        c.e.tourner();
        c.touche(Key::F5, false);
        c.e.choisir(neuf.rang());
        neuf
    }

    fn rang(&self) -> usize {
        let noms = self.c.e.noms(Cote::Premier);
        let rang = noms.iter().position(|nom| *nom == self.nom);
        rang.unwrap_or_else(|| panic!("{} : {noms:?}", self.nom))
    }

    fn chemin(&self, nom: &str) -> String {
        let ici = String::from_utf8(self.ici.chemin.octets().to_vec()).unwrap();
        format!("{ici}/{nom}")
    }

    fn la_bas(&self, nom: &str) -> bool {
        let lieux = &self.c.e.fictif.lieux;
        lieux.voir(&self.ici.hote, self.chemin(nom)).is_some()
    }

    fn combien(&self) -> usize {
        self.c.e.fictif.lieux.tout(&self.ici.hote).len()
    }

    #[track_caller]
    fn eprouver(&self, action: Action) {
        let (c, nom) = (self.c, self.nom.as_str());
        let sur_ce_pc = || c.e.banc.chemin("b").join(nom).exists();
        let avant = (self.combien(), onglets(c));
        c.e.fictif.lances.take();
        if action == Action::Coller {
            let source = c.e.banc.chemin("a").join(format!("colle-{nom}"));
            std::fs::write(&source, "d'ici").unwrap();
            c.copier_ailleurs(vec![source], false);
        } else if action == Action::Annuler {
            c.renommer(self.rang(), "a-defaire");
            assert!(self.la_bas("a-defaire") && !self.la_bas(nom));
        }
        c.agir(action);
        let quoi = format!("{action:?} sur {nom} : {}", c.dits());
        let fait = match action {
            Action::Copier | Action::Couper => {
                let poses = c.e.fictif.poses.borrow();
                let poses = poses.as_ref().map(|octets| String::from_utf8_lossy(octets));
                let coupees = match action {
                    Action::Couper => vec![self.nom.clone()],
                    _ => Vec::new(),
                };
                poses.is_some_and(|poses| poses.contains(nom)) && c.coupees() == coupees
            }
            Action::Coller => self.la_bas(&format!("colle-{nom}")),
            Action::CopierEnFace => sur_ce_pc() && self.la_bas(nom),
            Action::DeplacerEnFace => {
                // R2212 : l'original attend qu'on demande de l'effacer.
                assert!(sur_ce_pc() && self.la_bas(nom), "{quoi}");
                c.proposer_les_originaux("Supprimer l'original…");
                c.repondre("Supprimer définitivement");
                !self.la_bas(nom)
            }
            Action::Renommer => {
                let nouveau = format!("neuf-{nom}");
                c.nommer(&nouveau);
                self.la_bas(&nouveau) && !self.la_bas(nom)
            }
            Action::NouveauDossier | Action::NouveauFichier => self.combien() == avant.0 + 1,
            Action::Supprimer | Action::SupprimerDefinitivement => {
                assert!(self.la_bas(nom), "rien avant la réponse");
                c.repondre("Supprimer définitivement");
                !self.la_bas(nom)
            }
            Action::CopierChemin => {
                let texte = c.e.fictif.texte.borrow();
                let texte = texte.as_ref().map(|texte| texte.to_string_lossy());
                texte.is_some_and(|texte| texte.contains(&self.chemin(nom)))
            }
            Action::Annuler => self.la_bas(nom) && !self.la_bas("a-defaire"),
            Action::Ouvrir if self.un_dossier => c.e.noms(Cote::Premier) == ["dedans.txt"],
            Action::Ouvrir => {
                c.jusqu_a("l'ouverture", |c| !c.e.fictif.lances.borrow().is_empty());
                let lances = c.e.fictif.lances.borrow();
                let [Programme::OuvrirTexte(copie)] = &lances[..] else {
                    panic!("{lances:?}");
                };
                copie.starts_with(c.e.banc.chemin(r"local\Recif\ailleurs"))
                    && copie.ends_with(nom)
                    && std::fs::read(copie).unwrap() == b"abc"
            }
            Action::OuvrirNouvelOnglet => onglets(c) == avant.1 + 1,
            Action::OuvrirEnFace => c.e.noms(Cote::Second) == ["dedans.txt"],
            Action::Terminal | Action::ClaudeCode | Action::Codex => {
                let lances = c.e.fictif.lances.borrow();
                matches!(&lances[..], [Programme::Distant { .. }])
            }
            _ => panic!("{action:?} n'a pas son épreuve"),
        };
        assert!(fait, "{quoi}");
        assert!(self.un_dossier || onglets(c) == avant.1, "{quoi}");
    }
}

/// Les lignes du tableau qui ne sont pas des actions : chercher, l'aperçu, les miniatures, glisser.
#[test]
fn chercher_et_montrer_ne_sortent_pas_du_dossier_d_un_serveur() {
    chercher_et_montrer_ne_sortent_pas_du_dossier(false);
}

#[test]
fn chercher_et_montrer_ne_sortent_pas_du_dossier_d_un_telephone() {
    chercher_et_montrer_ne_sortent_pas_du_dossier(true);
}

fn chercher_et_montrer_ne_sortent_pas_du_dossier(telephone: bool) {
    let ici = le_lieu(telephone);
    let c = Copie::depuis(ici.clone());
    let lieux = &c.e.fictif.lieux;
    let photo = Neuf::choisi(&c, &ici, "photo.jpg".to_owned(), false);
    let dossier = Neuf::choisi(&c, &ici, "dossier-x".to_owned(), true);
    c.e.choisir(photo.rang());
    // Chez un serveur, ni l'aperçu ni une miniature ne se lit sans qu'on le demande ; d'un téléphone, les deux viennent seuls.
    c.e.banc.vivre(Duration::from_secs(5));
    c.e.tourner();
    assert_eq!(lieux.compte(Geste::Lire), if telephone { 2 } else { 0 });
    let bouton = c.e.ui.global::<ApercuUi>().get_vue().bouton;
    assert_eq!(bouton, if telephone { "" } else { "Voir (3 o)" });

    // « Partout » ne sort pas du dossier montré, et ne lit aucun sous-dossier.
    let lus = lieux.compte(Geste::Lister);
    c.e.geste(|p| p.invoke_chercher(UN, true));
    c.e.geste(|p| p.invoke_filtrer(UN, "dedans".into()));
    assert!(c.e.noms(Cote::Premier).is_empty());
    c.e.geste(|p| p.invoke_filtrer(UN, "photo".into()));
    assert_eq!(c.e.noms(Cote::Premier), ["photo.jpg"]);
    assert_eq!(lieux.compte(Geste::Lister), lus);
    c.e.geste(|p| p.invoke_fermer_recherche(UN));

    // Glisser d'un panneau à l'autre copie ; la source reste.
    c.e.choisir(dossier.rang());
    let (x, y) = vide_de(c.e.numero, Cote::Second);
    let touches = Touches::default();
    c.e.fictif.lache.set(Some(Lache { x, y, touches }));
    c.e.geste(|p| p.invoke_glisser_ligne(UN, dossier.rang() as i32, false));
    c.tourner();
    let arrives = contient([(r"dossier-x\dedans.txt", "abc")]);
    assert_eq!(c.arrives(), arrives, "{}", c.dits());
    assert!(dossier.la_bas("dossier-x"));
}
