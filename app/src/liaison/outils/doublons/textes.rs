//! Ce que dit la boîte des doublons.

use recif_core::doublons::Somme;
use recif_core::format::{accorder, nombre, taille_lisible};
use recif_sys::corbeille::PasDAccueil;

use crate::ouvriers::doublons::rangement::Rangement;
use crate::ouvriers::doublons::relecture::Refus;
use crate::ouvriers::doublons::{Bilan, Sautes};

pub const OCCUPE: &str = "Une opération est en cours : attends sa fin, puis recommence.";
pub const DEJA: &str = "Une autre fenêtre vérifie déjà des doublons : attends sa fin.";
pub const LE_DERNIER: &str = "C'est le dernier de son groupe : il en reste toujours un.";
pub const SANS_GAIN: &str =
    "Ce fichier a un autre nom, hors de la recherche : le jeter ne libère aucune place.";
pub const ARRETEE: &str = "Vérification arrêtée : rien n'a été jeté.";
pub const EN_ROUTE: &str = "Mise à la corbeille…";
pub const PAS_COMPTES: &str =
    "L'opération est finie, mais Récif n'a pas pu compter ce qui est parti : relance la recherche.";
/// Ce que la comparaison ne regarde pas (R1723) : rien ne le montre dans la liste.
pub const PORTEE: &str = "Seuls les contenus sont comparés : ni les noms, ni les dates, ni ce que Windows note à \
                          côté (d'où vient un téléchargement).";

/// « 1 fichier », « 12 fichiers », ou « 1 fichier (2 noms) » : tous partent, et Windows les compte un à un.
pub fn fichiers(n: usize, noms: usize) -> String {
    let combien = compte(n, "fichier", "fichiers");
    match noms > n {
        true => format!("{combien} ({} noms)", nombre(noms as u64)),
        false => combien,
    }
}

fn seuls(n: usize) -> String {
    fichiers(n, n)
}

fn groupes(n: usize) -> String {
    compte(n, "groupe", "groupes")
}

fn compte(n: usize, un: &str, plusieurs: &str) -> String {
    let n = n as u64;
    format!("{} {}", nombre(n), accorder(n, un, plusieurs))
}

/// « 14 groupes, 3,2 Go à gagner ».
pub fn trouves(combien: usize, a_gagner: u64) -> String {
    let a_gagner = taille_lisible(a_gagner);
    format!("{}, {a_gagner} à gagner", groupes(combien))
}

pub fn parcours(vus: usize) -> String {
    format!("Recherche… {}", compte(vus, "fichier vu", "fichiers vus"))
}

pub fn lecture(faits: u64, total: u64) -> String {
    format!("{} sur {}", taille_lisible(faits), taille_lisible(total))
}

pub fn controle(faits: usize, total: usize) -> String {
    let faits = nombre(faits as u64);
    format!("Dernier contrôle… {faits} sur {}", seuls(total))
}

pub fn aucun(vus: usize) -> String {
    match vus {
        0 => "Aucun fichier dans ce dossier.".into(),
        _ => format!("Aucun doublon parmi {}.", seuls(vus)),
    }
}

/// « Mettre 12 fichiers à la corbeille (1,4 Go) ».
pub fn bouton(coches: Somme) -> String {
    match coches.fichiers {
        0 => "Mettre à la corbeille".into(),
        n => format!(
            "Mettre {} à la corbeille ({})",
            fichiers(n, coches.noms),
            taille_lisible(coches.octets)
        ),
    }
}

/// Ce qui n'a pas été comparé, le plus inquiétant d'abord : la ligne s'abrège. Vide si tout l'a été.
pub fn sautes(bilan: &Bilan) -> String {
    let Sautes {
        nuage,
        illisibles,
        changes,
        sans_numero,
        corriges,
        proteges,
        caches,
        dossiers_techniques,
        dossiers_illisibles,
    } = bilan.sautes;
    let mut phrases = Vec::new();
    if bilan.incomplet {
        phrases.push("Trop de fichiers : les derniers n'ont pas été comparés.".to_owned());
    }
    if dossiers_illisibles > 0 {
        let pas_lus = accorder(
            dossiers_illisibles as u64,
            "dossier n'a pas pu être lu",
            "dossiers n'ont pas pu être lus",
        );
        phrases.push(format!("{} {pas_lus}.", nombre(dossiers_illisibles as u64)));
    }
    let douteux = illisibles + changes + sans_numero + corriges;
    if douteux > 0 {
        let pas_compares = "n'a pas pu être comparé";
        let pas_compares = accorder(douteux as u64, pas_compares, "n'ont pas pu être comparés");
        phrases.push(format!("{} {pas_compares}.", seuls(douteux)));
    }
    if nuage > 0 {
        let pas_lus = accorder(
            nuage as u64,
            "fichier OneDrive pas encore téléchargé n'a pas été lu",
            "fichiers OneDrive pas encore téléchargés n'ont pas été lus",
        );
        phrases.push(format!("{} {pas_lus}.", nombre(nuage as u64)));
    }
    match (caches + proteges > 0, dossiers_techniques > 0) {
        (true, true) => phrases.push("Fichiers cachés et dossiers techniques laissés.".into()),
        (true, false) => phrases.push("Fichiers cachés laissés.".into()),
        (false, true) => phrases.push("Dossiers techniques laissés (node_modules…).".into()),
        (false, false) => {}
    }
    phrases.join(" ")
}

/// Pourquoi rien ne se jette d'ici, avant qu'on l'ait demandé.
pub fn sans_accueil(refus: PasDAccueil) -> &'static str {
    match refus {
        PasDAccueil::SansCorbeille => "Ce disque n'a pas de corbeille : rien ne s'y jette d'ici.",
        PasDAccueil::Coupee => {
            "La corbeille de ce disque est coupée dans Windows : rien ne s'y jette d'ici."
        }
        PasDAccueil::Illisible => "Ce disque ne répond pas : rien ne s'y jette pour l'instant.",
    }
}

/// Pourquoi ce qui était demandé n'est pas parti.
pub fn refus(refus: Refus) -> String {
    match refus {
        Refus::Corbeille(PasDAccueil::Illisible) => {
            "Ce disque ne répond pas : rien n'a été jeté.".into()
        }
        Refus::Corbeille(refus) => sans_accueil(refus).into(),
        Refus::PresquePleine => {
            "La corbeille est presque pleine : Windows en effacera les plus anciens. Clique \
                                 encore pour continuer."
                .into()
        }
        Refus::TropPetite { place } => format!(
            "Trop pour la corbeille de ce disque, qui garde {} au plus : coches-en moins.",
            taille_lisible(place)
        ),
        Refus::Interne => "La vérification n'a pas pu se faire : rien n'a été jeté.".into(),
    }
}

/// La fin de ce que le bouton a demandé.
#[derive(Debug, Clone, Default)]
pub struct Fin {
    pub rangement: Rangement,
    /// Les groupes que la relecture a écartés, et les fichiers au chemin trop long.
    pub ecartes: usize,
    pub trop_longs: usize,
    /// Pourquoi un premier fichier n'est pas parti.
    pub erreur: Option<String>,
    /// Ce que la barre d'état en dit.
    pub avis: Option<String>,
    /// L'utilisateur l'a arrêtée.
    pub arretee: bool,
}

impl Fin {
    /// Tout ce qui était coché n'est pas parti, sans que l'utilisateur l'ait voulu.
    pub fn est_grave(&self) -> bool {
        let Rangement {
            a_moitie,
            restes,
            perdus,
            ..
        } = self.rangement;
        (a_moitie + restes > 0 && !self.arretee) || perdus + self.ecartes + self.trop_longs > 0
    }

    /// Ce qui est à la corbeille et comment le reprendre, puis ce qui n'y est pas et pourquoi. `ctrl_z` : il la défera.
    pub fn texte(&self, ctrl_z: bool) -> String {
        let Rangement {
            jetes,
            a_moitie,
            restes,
            perdus,
            ..
        } = self.rangement;
        let mut phrases = Vec::new();
        if jetes.fichiers > 0 {
            let jetes = fichiers(jetes.fichiers, jetes.noms);
            phrases.push(format!("{jetes} mis à la corbeille."));
        }
        if a_moitie > 0 {
            let partis = match a_moitie {
                1 => "n'est à la corbeille que sous une partie de ses noms",
                _ => "ne sont à la corbeille que sous une partie de leurs noms",
            };
            phrases.push(format!("{} {partis}.", seuls(a_moitie)));
        }
        if phrases.is_empty() {
            phrases.push("Rien n'est parti à la corbeille.".to_owned());
        } else if ctrl_z {
            let les = accorder((jetes.fichiers + a_moitie) as u64, "le", "les");
            phrases.push(format!("Ferme cette boîte, et Ctrl+Z {les} rend."));
        }
        let sont_restes = |n: usize| {
            let restes = accorder(n as u64, "est resté", "sont restés");
            format!("{} {restes}", seuls(n))
        };
        let n_ont_pas_pu = || {
            let pas_pu = accorder(restes as u64, "n'a pas pu", "n'ont pas pu");
            format!("{} {pas_pu} partir", seuls(restes))
        };
        match (restes, self.erreur.as_deref(), self.avis.as_deref()) {
            (0, erreur, _) => phrases.extend(erreur.map(str::to_owned)),
            _ if self.arretee => phrases.push(format!("Arrêté : {}.", sont_restes(restes))),
            (_, Some(erreur), _) => phrases.push(format!("{} : {erreur}", n_ont_pas_pu())),
            (_, None, Some(avis)) if jetes.fichiers + a_moitie == 0 => {
                phrases.push(avis.to_owned())
            }
            _ => phrases.push(format!("{}.", n_ont_pas_pu())),
        }
        if perdus > 0 {
            let partis = match perdus {
                1 => "n'est plus là, et n'est pas dans la corbeille",
                _ => "ne sont plus là, et ne sont pas dans la corbeille",
            };
            phrases.push(format!("{} {partis}.", seuls(perdus)));
        }
        if self.trop_longs > 0 {
            let trop_long = match self.trop_longs {
                1 => "son chemin est trop long",
                _ => "leurs chemins sont trop longs",
            };
            let restes = sont_restes(self.trop_longs);
            phrases.push(format!("{restes} : {trop_long} pour la corbeille."));
        }
        if self.ecartes > 0 {
            let (retires, eux) = match self.ecartes {
                1 => ("retiré", "un de ses fichiers"),
                _ => ("retirés", "un fichier de chacun"),
            };
            phrases.push(format!(
                "{} {retires} de la liste : {eux} a changé ou ne se lit plus.",
                groupes(self.ecartes)
            ));
        }
        phrases.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ouvriers::doublons::rangement::Compte;

    #[test]
    fn ce_qui_a_ete_saute_se_dit_sur_une_ligne() {
        let dit = |sautes| {
            super::sautes(&Bilan {
                sautes,
                ..Bilan::default()
            })
        };
        let rien = Sautes::default();
        assert_eq!(dit(rien), "");
        assert_eq!(
            dit(Sautes { nuage: 14, ..rien }),
            "14 fichiers OneDrive pas encore téléchargés n'ont pas été lus."
        );
        assert_eq!(
            dit(Sautes {
                nuage: 1,
                illisibles: 1,
                changes: 2,
                sans_numero: 3,
                corriges: 4,
                proteges: 1,
                dossiers_techniques: 1,
                dossiers_illisibles: 1,
                ..rien
            }),
            "1 dossier n'a pas pu être lu. 10 fichiers n'ont pas pu être comparés. 1 fichier OneDrive pas encore \
             téléchargé n'a pas été lu. Fichiers cachés et dossiers techniques laissés."
        );
    }

    #[test]
    fn la_fin_dit_ce_qui_part_et_ce_qui_reste() {
        let fin = |jetes, restes, perdus| Fin {
            rangement: Rangement {
                jetes: Compte {
                    fichiers: jetes,
                    noms: jetes,
                },
                restes,
                perdus,
                ..Rangement::default()
            },
            ..Fin::default()
        };
        let tout = Fin {
            ecartes: 2,
            trop_longs: 2,
            erreur: Some("« a » : Accès refusé.".into()),
            ..fin(10, 3, 2)
        };
        assert_eq!(
            tout.texte(true),
            "10 fichiers mis à la corbeille. Ferme cette boîte, et Ctrl+Z les rend. 3 fichiers n'ont pas pu partir : « a » : Accès refusé. 2 fichiers ne sont \
             plus là, et ne sont pas dans la corbeille. 2 fichiers sont restés : leurs chemins sont trop longs pour \
             la corbeille. 2 groupes retirés de la liste : un fichier de chacun a changé ou ne se lit plus."
        );
        assert!(tout.est_grave());
        // Une autre opération l'a suivie : Ctrl+Z déferait l'autre.
        let suivie = fin(1, 0, 0);
        assert_eq!(suivie.texte(false), "1 fichier mis à la corbeille.");
        assert!(!suivie.est_grave());
        // Rien à la corbeille : rien à reprendre.
        let rien = Fin {
            ecartes: 1,
            ..fin(0, 0, 0)
        };
        assert_eq!(
            rien.texte(true),
            "Rien n'est parti à la corbeille. 1 groupe retiré de la liste : un de ses fichiers a changé ou ne se lit \
             plus."
        );
        let arretee = Fin {
            arretee: true,
            ..fin(4, 1, 0)
        };
        assert_eq!(
            arretee.texte(true),
            "4 fichiers mis à la corbeille. Ferme cette boîte, et Ctrl+Z les rend. Arrêté : 1 fichier est resté."
        );
        assert!(!arretee.est_grave());
    }

    #[test]
    fn un_disque_muet_ne_dit_rien_jete_que_si_on_l_a_demande() {
        assert!(!sans_accueil(PasDAccueil::Illisible).contains("rien n'a été jeté"));
        let demande = refus(Refus::Corbeille(PasDAccueil::Illisible));
        assert!(demande.contains("rien n'a été jeté"));
    }
}
