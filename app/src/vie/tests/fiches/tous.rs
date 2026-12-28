//! L'essai décisif de R1201 : chaque action, chaque raccourci, chaque glisser et chaque verbe du menu de
//! Windows, un par un puis par suites tirées au sort. Un geste commencé sur la page n'envoie à l'extérieur
//! aucune opération qui toucherait au vrai dossier, et la dernière garde du chantier n'a jamais à servir : la
//! règle a déjà répondu.

use recif_sys::clavier::touche_du_signe;
use recif_sys::donnees::Fichiers;
use recif_ui::{ActionUi, BoutonDeJeu};

use super::revue::{Frappe, Geste, Revue};
use super::*;
use crate::actions::TOUTES;
use crate::clavier::{self, Touche};
use crate::raccourcis;

const VERBES: [&str; 15] = [
    "rename",
    "delete",
    "cut",
    "copy",
    "paste",
    "moveto",
    "format",
    "windows.rename",
    "windows.delete",
    "windows.recycle",
    "windows.permanentdelete",
    "windows.cut",
    "windows.moveto",
    "properties",
    "",
];

/// Tout ce que le clavier fait, tiré de la table des raccourcis elle-même : chaque caractère et chaque touche
/// de Slint, avec chaque modificateur. Des caractères qui s'écrivent dans la recherche, un seul reste.
fn frappes() -> Vec<Frappe> {
    let touches = (0..0x80_u32)
        .chain(0xE000..=0xF8FF)
        .filter_map(char::from_u32);
    let mut frappes = Vec::new();
    for c in touches {
        for n in 0..8 {
            let f = Frappe {
                texte: c.to_string(),
                ctrl: n & 1 != 0,
                maj: n & 2 != 0,
                alt: n & 4 != 0,
            };
            let frappe = raccourcis::Frappe {
                texte: &f.texte,
                ctrl: f.ctrl,
                maj: f.maj,
                alt: f.alt,
            };
            match clavier::touche(frappe, false, &raccourcis::en_cours(), touche_du_signe) {
                None => {}
                Some(Touche::Ecrire(c)) if c != 'e' => {}
                Some(_) => frappes.push(f),
            }
        }
    }
    frappes
}

fn touches() -> Vec<Touches> {
    (0..16)
        .map(|n| Touches {
            ctrl: n & 1 != 0,
            maj: n & 2 != 0,
            alt: n & 4 != 0,
            droit: n & 8 != 0,
        })
        .collect()
}

/// Chaque glisser : de chaque fiche, vers une grille de points de toute la fenêtre, avec chaque combinaison de
/// touches, et chaque choix du menu.
fn glisser(essai: &Essai) -> Vec<Geste> {
    let mut points: Vec<(f32, f32)> = (0..12)
        .flat_map(|x| (0..8).map(move |y| (20.0 + 140.0 * x as f32, 15.0 + 120.0 * y as f32)))
        .collect();
    points.extend((0..4).map(|rang| centre_de(essai.numero, Cote::Premier, rang)));
    points.push(vide_de(essai.numero, Cote::Premier));
    points.push(vide_de(essai.numero, Cote::Second));
    let mut gestes = Vec::new();
    for &point in &points {
        for touches in touches() {
            let choix: &[Option<ActionUi>] = match touches.droit {
                true => &[Some(ActionUi::DeplacerIci), Some(ActionUi::CopierIci)],
                false => &[None],
            };
            // Une fiche par point suffit : la cible, pas la source, décide.
            let rang = gestes.len() as i32 % 3;
            gestes.extend(
                choix
                    .iter()
                    .map(|&c| Geste::Glisser(rang, point, touches, c)),
            );
        }
    }
    gestes
}

/// Ce qui remplit, crée, modifie ou supprime une page : Projets, Jeux, et une troisième.
fn des_pages() -> Vec<Geste> {
    let mut gestes = Vec::from([false, true].map(|avec| Geste::NouvellePage { avec }));
    for page in 0..3 {
        gestes.push(Geste::Cocher(page));
        let choix = [
            ActionUi::OuvrirLaPage,
            ActionUi::OuvrirLaPageDansUnOnglet,
            ActionUi::ModifierLaPage,
            ActionUi::SupprimerLaPage,
        ];
        gestes.extend(choix.map(|choix| Geste::MenuDeLaPage(page, choix)));
    }
    gestes
}

const BOUTONS: [BoutonDeJeu; 4] = [
    BoutonDeJeu::Lancer,
    BoutonDeJeu::Programme,
    BoutonDeJeu::Dossier,
    BoutonDeJeu::Sauvegardes,
];

#[test]
fn aucun_geste_sur_une_fiche_ne_touche_au_disque() {
    chaque_geste(Revue::neuve(IdPage::projets()));
}

/// De même sur la page Jeux : un jeu trouvé, et trois ajoutés à la main.
#[test]
fn aucun_geste_sur_un_jeu_ne_touche_au_disque() {
    chaque_geste(Revue::neuve(IdPage::jeux()));
}

fn chaque_geste(mut revue: Revue) {
    let mut gestes: Vec<Geste> = TOUTES.map(Geste::Action).into();
    if revue.aux_jeux() {
        let boutons = (0..4).flat_map(|rang| BOUTONS.map(|b| Geste::BoutonDeJeu(rang, b)));
        gestes.extend(boutons);
    }
    gestes.extend(frappes().into_iter().map(Geste::Frappe));
    for verbe in VERBES {
        gestes.extend([false, true].map(|maj| Geste::Verbe(verbe, maj)));
    }
    let ailleurs = Fichiers {
        chemins: vec![revue.e.banc.chemin(r"e\x")],
        coupes: true,
        d_ailleurs: false,
    };
    let choix = [vec![0], vec![2], vec![3], vec![0, 2, 3], vec![0, 1, 2, 3]];
    for geste in &gestes {
        for rangs in &choix {
            revue.remettre();
            let presse_papiers = &revue.e.fictif.presse_papiers;
            presse_papiers.replace(Some(ailleurs.clone()));
            revue.faire(&Geste::Choisir(rangs.clone()));
            revue.faire(geste);
            // Ce que le geste a pu ouvrir : le champ d'un nom, la boîte de confirmation.
            revue.faire(&Geste::Nommer("un autre nom"));
            revue.faire(&Geste::Confirmer);
        }
    }
    revue.remettre();
    for geste in glisser(&revue.e) {
        revue.remettre();
        revue.faire(&geste);
        if let Geste::Glisser(_, ou, touches, None) = geste {
            revue.remettre();
            revue.faire(&Geste::Deposer(ou, touches));
        }
    }
    // Les pages entières : chaque geste, puis chaque réponse à ce qu'il a pu ouvrir.
    for geste in des_pages() {
        for reponse in [
            Geste::Valider("Neuve"),
            Geste::Valider("Projets"),
            Geste::Confirmer,
        ] {
            revue.remettre();
            revue.faire(&Geste::NouvellePage { avec: true });
            revue.faire(&Geste::Valider("Une page"));
            revue.faire(&geste);
            revue.faire(&reponse);
            revue.faire(&Geste::Action(Action::Annuler));
        }
    }
    revue.finir(3, false);
}

/// Un xorshift : le tirage ne dépend que de la graine.
struct Hasard(u64);

impl Hasard {
    fn sous(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn un<'a, T>(&mut self, liste: &'a [T]) -> &'a T {
        &liste[self.sous(liste.len())]
    }
}

#[test]
fn aucune_suite_de_gestes_ne_touche_au_disque() {
    des_suites(Revue::neuve(IdPage::projets()));
}

#[test]
fn aucune_suite_de_gestes_sur_les_jeux_ne_touche_au_disque() {
    des_suites(Revue::neuve(IdPage::jeux()));
}

fn des_suites(mut revue: Revue) {
    let (frappes, glisser, des_pages) = (frappes(), glisser(&revue.e), des_pages());
    for graine in 1..=100_u64 {
        let mut hasard = Hasard(graine * 0x9E37_79B9);
        revue.remettre();
        for _ in 0..30 {
            let rang = |hasard: &mut Hasard| hasard.sous(4) as i32;
            let cote = *hasard.un(&[UN, CoteUi::Second]);
            let geste = match hasard.sous(22) {
                0 if revue.aux_jeux() => {
                    Geste::BoutonDeJeu(rang(&mut hasard), *hasard.un(&BOUTONS))
                }
                0..3 => Geste::Action(*hasard.un(&TOUTES)),
                3..5 => Geste::Frappe(hasard.un(&frappes).clone()),
                5..8 => hasard.un(&glisser).clone(),
                8 => Geste::Verbe(hasard.un(&VERBES), hasard.sous(2) == 0),
                9 => {
                    // Sans le champ ouvert, rien ne se nomme.
                    revue.faire(&Geste::Choisir(vec![rang(&mut hasard)]));
                    revue.faire(&Geste::Action(Action::Renommer));
                    Geste::Nommer(hasard.un(&["", "a/b", "neuf"]))
                }
                10 => Geste::Confirmer,
                11 | 12 => {
                    Geste::Choisir((0..=hasard.sous(3)).map(|_| rang(&mut hasard)).collect())
                }
                13 => Geste::Ouvrir(rang(&mut hasard)),
                14 => Geste::Prendre(cote),
                15 | 16 => Geste::Partout,
                17 | 18 => {
                    revue.faire(hasard.un(&des_pages));
                    match hasard.sous(2) {
                        0 => Geste::Valider(hasard.un(&["Neuve", "Autre", ""])),
                        _ => Geste::Confirmer,
                    }
                }
                19 => match hasard.un(&glisser) {
                    Geste::Glisser(_, ou, touches, _) => Geste::Deposer(*ou, *touches),
                    autre => autre.clone(),
                },
                _ if hasard.sous(2) == 0 => Geste::Precedent,
                _ => Geste::Onglet(cote, hasard.sous(2) as i32),
            };
            revue.faire(&geste);
            // Le temps passé dans un vrai dossier ne prouve rien, et « Partout » a son tour.
            if !revue.e.sur_la_page() && hasard.sous(3) == 0 {
                revue.faire(&Geste::Prendre(UN));
                revue.faire(&Geste::Onglet(UN, 0));
                revue.faire(&Geste::FinDeLaRecherche);
            }
            if revue.contenu().is_none_or(|(fiches, _)| fiches.is_empty()) {
                revue.remettre();
            }
        }
    }
    revue.finir(10, true);
}
