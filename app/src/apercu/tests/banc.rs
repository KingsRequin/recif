//! Le banc du pilote : un aperçu, son lecteur d'essai à retenues, et ce qu'il fait lire.

use recif_apercu::animation::Bornes;
use recif_apercu::com::ComDuFil;
use recif_apercu::pdf::Atelier;
use recif_apercu::pdf::essais::processus_en_fil;
use recif_apercu::processus::Controle;
use recif_apercu::proprietes::Film;
use recif_apercu::son::Etiquettes;
use recif_sys::images::GenreImage;

use super::modele3d::{TEINTES, modele_lu};
use super::*;
use crate::apercu::animation;
use crate::apercu::son::SonLu;
use crate::pixels::{ImagePrete, preparer};

/// Ce que le lecteur d'essai fait d'une demande, une fois inscrite et annoncée.
#[derive(Clone, Copy)]
pub(super) enum Conduite {
    /// Attendre le feu vert du test, puis rendre la fiche et une info lue.
    Retenue,
    /// Tourner tant que le jeton n'est pas périmé, annoncer la fin, puis rendre `Annule`.
    JusquAuJeton,
    /// Paniquer, comme un lecteur pris en défaut par un fichier malformé.
    Panique,
    /// Attendre le feu vert, puis rendre `Illisible`, comme un fichier en cours d'écriture.
    RetenueEnEchec,
    /// Attendre le feu vert, puis rendre une image de ces pixels réels, décodée à la taille du
    /// cadre demandé, ou la région demandée, à sa taille de sortie.
    Image((u32, u32)),
    /// Attendre le feu vert, puis rendre la vignette de Windows d'une image trop lourde de ces
    /// pixels réels, faite pour le cadre demandé (R342).
    Vignette((u32, u32)),
    /// Attendre le feu vert, puis rendre un GIF animé de ce nombre d'images de ce délai (en ms),
    /// sa toile de [`TOILE`] pixels réduite au cadre demandé (voir [`animation_lue`]).
    Animation(usize, u32),
    /// Attendre le feu vert, puis lire pour de vrai le GIF, sous des bornes que tout GIF animé dépasse : il
    /// se compose au fil de l'eau.
    AuFil,
    /// Attendre le feu vert, puis rendre la fiche d'un dossier de ces images (R395) : sans sa
    /// taille d'abord, puis de 2 Mo.
    Dossier(&'static [&'static str]),
    /// Attendre le feu vert, puis rendre un programme sans version.
    Programme,
    /// Attendre le feu vert, puis rendre l'échantillon d'une police : 200 px de haut, à la
    /// largeur du cadre demandé.
    Police,
    /// Attendre le feu vert, puis rendre une vidéo de cette taille, de 8 s.
    Video(Option<(u32, u32)>),
    /// Attendre le feu vert, puis rendre un son de 8 s, sans pochette, ou son onde ; aucune pour un nom
    /// qui commence par « muet ».
    Son,
    /// Attendre le feu vert, puis rendre un document Office, venu d'Internet pour un nom qui commence par
    /// « internet ».
    Office,
    /// Attendre le feu vert, puis rendre un modèle, ou en dessiner l'angle demandé.
    Modele,
    /// Attendre le feu vert, puis lire pour de vrai.
    Vraie,
}

/// Une lecture commencée : sa demande, et le feu vert qui la laisse finir.
pub(super) struct Debut {
    pub(super) demande: DemandeApercu,
    pub(super) feu: Sender<()>,
}

impl Debut {
    pub(super) fn lacher(&self) {
        self.feu.send(()).expect("la lecture n'attend plus");
    }
}

/// L'aperçu et son lecteur d'essai.
pub(super) struct Banc {
    pub(super) apercu: Apercu,
    pub(super) debuts: Receiver<Debut>,
    /// Les lectures `JusquAuJeton` finies, et si elles ont vu leur jeton périmé.
    pub(super) fins: Receiver<(DemandeApercu, bool)>,
    pub(super) reponses: Receiver<ReponseApercu>,
    pub(super) releve: Arc<Mutex<Vec<DemandeApercu>>>,
    /// Les images de Windows, d'un service d'essai (voir [`image_de_windows`]).
    pub(super) images: Receiver<ImagePrete>,
    pub(super) images_demandees: Arc<Mutex<Vec<DemandeImage>>>,
    /// Une image « bloque… » se calcule : son fil ne rend rien tant que le banc vit.
    pub(super) bloquees: Receiver<()>,
    /// Les processus des PDF nés, faux : des fils (voir [`processus_en_fil`]).
    processus: Arc<Mutex<Vec<Arc<dyn Controle>>>>,
    pub(super) _blocage: Sender<()>,
}

/// Ce que Windows rendrait : un carré blanc de la taille demandée ; rien pour un nom qui commence
/// par « sans ». Une affiche a la taille demandée, ou la
/// moitié de sa hauteur (« cinema »).
pub(super) fn image_de_windows(demande: &DemandeImage) -> Option<ImageRgba> {
    let nom = demande.chemin.file_name().unwrap().to_string_lossy();
    let (largeur, hauteur) = match demande.genre {
        GenreImage::Affiche { largeur, hauteur } if nom.starts_with("cinema") => {
            (largeur, hauteur / 2)
        }
        GenreImage::Affiche { largeur, hauteur } => (largeur, hauteur),
        _ => (demande.taille_px, demande.taille_px),
    };
    (!nom.starts_with("sans")).then(|| ImageRgba {
        largeur,
        hauteur,
        pixels: vec![255; (largeur * hauteur * 4) as usize],
    })
}

impl Banc {
    /// Un aperçu dont chaque lecture est retenue jusqu'au feu vert.
    pub(super) fn retenu() -> Self {
        Self::new(|_| Conduite::Retenue)
    }

    pub(super) fn new(
        conduite: impl Fn(&DemandeApercu) -> Conduite + Send + Sync + 'static,
    ) -> Self {
        let (annonce, debuts) = mpsc::channel();
        let (fin, fins) = mpsc::channel();
        let (envoi, reponses) = mpsc::channel();
        let releve = Arc::new(Mutex::new(Vec::new()));
        let processus = Arc::new(Mutex::new(Vec::new()));
        let lancer = Box::new({
            let processus = Arc::clone(&processus);
            move || {
                let ne = processus_en_fil()?;
                processus.lock().unwrap().push(Arc::clone(&ne.controle));
                Ok(ne)
            }
        });
        let atelier = Arc::new(Atelier::nouveau(lancer, Box::new(|_| ())));
        let vrais = crate::apercu::lecteurs::tous(Arc::clone(&atelier));
        let lire: Lire = {
            let releve = Arc::clone(&releve);
            Arc::new(move |demande: &DemandeApercu, jeton: &Jeton| {
                releve.lock().unwrap().push(demande.clone());
                let (feu, attente) = mpsc::channel();
                let _ = annonce.send(Debut {
                    demande: demande.clone(),
                    feu,
                });
                match conduite(demande) {
                    Conduite::Retenue => {
                        // Un test fini (feu lâché) laisse aussi finir.
                        let _ = attente.recv_timeout(GARDE_FOU);
                        (Ok(Lu::Rien), vec![info_lue()])
                    }
                    Conduite::JusquAuJeton => {
                        let debut = Instant::now();
                        while !jeton.perime() && debut.elapsed() < GARDE_FOU {
                            thread::yield_now();
                        }
                        let _ = fin.send((demande.clone(), jeton.perime()));
                        (Err(Echec::Annule), Vec::new())
                    }
                    Conduite::Panique => panic!("panique voulue du lecteur d'essai"),
                    Conduite::RetenueEnEchec => {
                        let _ = attente.recv_timeout(GARDE_FOU);
                        (Err(Echec::Illisible), Vec::new())
                    }
                    Conduite::Image(taille_reelle) => {
                        let _ = attente.recv_timeout(GARDE_FOU);
                        (Ok(image_lue(demande, taille_reelle)), Vec::new())
                    }
                    Conduite::Vignette(taille_reelle) => {
                        let _ = attente.recv_timeout(GARDE_FOU);
                        let Lu::Image { image, .. } = image_lue(demande, taille_reelle) else {
                            panic!("une vignette se fait pour un cadre : {demande:?}");
                        };
                        let Quoi::Contenu { cadre, .. } = demande.quoi else {
                            unreachable!()
                        };
                        let cadre = cadre.voulu;
                        (Ok(Lu::Vignette { image, cadre }), Vec::new())
                    }
                    Conduite::AuFil => {
                        let _ = attente.recv_timeout(GARDE_FOU);
                        let Quoi::Contenu { cadre, echelle } = &demande.quoi else {
                            panic!("un GIF se lit pour un cadre : {demande:?}");
                        };
                        let bornes = Bornes {
                            images: 1,
                            ..Bornes::default()
                        };
                        let _com = ComDuFil::initialiser().unwrap();
                        let (cadre, echelle) = (cadre.voulu, echelle.valeur());
                        animation::lire(&demande.chemin, cadre, echelle, &bornes, jeton)
                    }
                    Conduite::Animation(nombre, delai_ms) => {
                        let _ = attente.recv_timeout(GARDE_FOU);
                        (Ok(animation_lue(demande, nombre, delai_ms)), Vec::new())
                    }
                    Conduite::Video(taille) => {
                        let _ = attente.recv_timeout(GARDE_FOU);
                        let connue = !demande.chemin.ends_with("direct.mkv");
                        let duree = if connue { 8.0 } else { 0.0 };
                        let film = Film { taille, duree };
                        (Ok(Lu::Video(film)), vec![info_lue()])
                    }
                    Conduite::Son => {
                        let _ = attente.recv_timeout(GARDE_FOU);
                        let Quoi::Contenu { echelle, .. } = demande.quoi else {
                            return (onde_lue(demande), Vec::new());
                        };
                        let son = SonLu::nouveau(Etiquettes::default(), 8.0, echelle);
                        (Ok(Lu::Son(son)), vec![info_lue()])
                    }
                    Conduite::Office => {
                        let _ = attente.recv_timeout(GARDE_FOU);
                        let nom = demande.chemin.file_name().unwrap().to_string_lossy();
                        let d_internet = nom.starts_with("internet");
                        (Ok(Lu::Office { d_internet }), Vec::new())
                    }
                    Conduite::Programme => {
                        let _ = attente.recv_timeout(GARDE_FOU);
                        (Ok(Lu::Programme(None)), Vec::new())
                    }
                    Conduite::Police => {
                        let _ = attente.recv_timeout(GARDE_FOU);
                        let Quoi::Contenu { cadre, echelle } = demande.quoi else {
                            panic!("une police se lit pour un cadre : {demande:?}");
                        };
                        let largeur = cadre.voulu.0;
                        let pixels = vec![255; largeur as usize * 200 * 4];
                        let lu = Lu::Police {
                            masque: SharedPixelBuffer::clone_from_slice(&pixels, largeur, 200),
                            echelle: echelle.valeur(),
                        };
                        (Ok(lu), Vec::new())
                    }
                    Conduite::Modele => {
                        let _ = attente.recv_timeout(GARDE_FOU);
                        (modele_lu(demande, jeton), vec![info_lue()])
                    }
                    Conduite::Vraie => {
                        let _ = attente.recv_timeout(GARDE_FOU);
                        vrais(demande, jeton)
                    }
                    Conduite::Dossier(images) => {
                        let _ = attente.recv_timeout(GARDE_FOU);
                        let fiche = FicheDossier {
                            dossiers: 2,
                            fichiers: images.len() as u64,
                            taille: (demande.quoi == Quoi::Taille).then_some(2 << 20),
                            a_montrer: images.iter().map(|n| demande.chemin.join(n)).collect(),
                            ..FicheDossier::default()
                        };
                        (Ok(Lu::Dossier(fiche)), Vec::new())
                    }
                }
            })
        };
        let retour = Arc::new(move |reponse| {
            let _ = envoi.send(reponse);
        });
        let (envoi_images, images) = mpsc::channel();
        let images_demandees = Arc::new(Mutex::new(Vec::new()));
        let (blocage, attente) = mpsc::channel();
        let (annonce, bloquees) = mpsc::channel();
        let service = {
            let demandees = Arc::clone(&images_demandees);
            let attente = Mutex::new(attente);
            ServiceImages::avec_calcul(
                FILS_IMAGES,
                Arc::new(move |demande: &DemandeImage| {
                    demandees.lock().unwrap().push(demande.clone());
                    let nom = demande.chemin.file_name().unwrap().to_string_lossy();
                    if nom.starts_with("bloque") {
                        let _ = annonce.send(());
                        // Comme un partage absent : rien ne l'arrête que la fin du banc.
                        let _ = attente.lock().unwrap().recv_timeout(GARDE_FOU);
                    }
                    image_de_windows(demande)
                }),
                preparer(Arc::new(move |prete| {
                    let _ = envoi_images.send(prete);
                })),
            )
        };
        let mut apercu = Apercu::avec_lecteur(retour, lire, service, atelier);
        // La carte de la liaison, connue avant le premier sujet.
        apercu.carte(Some(carte(CADRE)), EN_GRAND, 1.0);
        apercu.teindre(TEINTES);
        Self {
            apercu,
            debuts,
            fins,
            reponses,
            releve,
            images,
            images_demandees,
            bloquees,
            processus,
            _blocage: blocage,
        }
    }

    pub(super) fn debut(&self) -> Debut {
        self.debuts
            .recv_timeout(GARDE_FOU)
            .expect("aucune lecture n'a commencé")
    }

    pub(super) fn fin(&self) -> (DemandeApercu, bool) {
        self.fins
            .recv_timeout(GARDE_FOU)
            .expect("la lecture ne s'est pas arrêtée")
    }

    /// La prochaine réponse d'un ouvrier, pas encore remise à l'aperçu.
    pub(super) fn reponse(&self) -> ReponseApercu {
        self.reponses
            .recv_timeout(GARDE_FOU)
            .expect("aucune réponse")
    }

    /// Reçoit les images de Windows jusqu'à ce que l'aperçu n'en attende plus.
    pub(super) fn recevoir_les_images(&mut self) {
        while self.apercu.attend_des_illustrations() {
            let reponse = self.images.recv_timeout(GARDE_FOU).expect("aucune image");
            self.apercu.recevoir_image(reponse);
        }
    }

    /// Laisse finir la prochaine lecture et reçoit sa réponse ; rend sa demande.
    pub(super) fn finir_une_lecture(&mut self) -> DemandeApercu {
        let debut = self.debut();
        debut.lacher();
        let reponse = self.reponse();
        self.apercu.recevoir(reponse);
        debut.demande
    }

    pub(super) fn processus_nes(&self) -> usize {
        self.processus.lock().unwrap().len()
    }

    /// Vrai si aucun processus des PDF ne sert plus.
    pub(super) fn processus_finis(&self) -> bool {
        self.processus.lock().unwrap().iter().all(|p| p.fini())
    }

    pub(super) fn releve(&self) -> Vec<DemandeApercu> {
        self.releve.lock().unwrap().clone()
    }

    pub(super) fn montrer(&mut self, sujet: &Sujet) {
        self.apercu.montrer(sujet.clone(), None, TYPE_JPEG);
    }
}

/// L'onde du son de `demande` : une rampe.
fn onde_lue(demande: &DemandeApercu) -> Result<Lu, Echec> {
    let nom = demande.chemin.file_name().unwrap().to_string_lossy();
    if nom.starts_with("muet") {
        return Err(Echec::TropGros);
    }
    let pics: Vec<u8> = (0..=255).collect();
    Ok(Lu::Onde(pics.into()))
}

/// L'info que rend chaque lecture retenue.
pub(super) fn info_lue() -> Info {
    Info::new("Dimensions", "1200 × 800".to_owned())
}

/// Ce que rend la lecture `demande` d'une image de `taille_reelle` pixels réels (ou unités d'un
/// dessin) : l'image décodée à la taille du cadre (un dessin vectoriel le remplit), ou la région
/// à sa taille de sortie, en pixels gris.
pub(super) fn image_lue(demande: &DemandeApercu, taille_reelle: (u32, u32)) -> Lu {
    let pixels = |(l, h): (u32, u32)| {
        SharedPixelBuffer::clone_from_slice(&vec![128; (l * h * 4) as usize], l, h)
    };
    match &demande.quoi {
        Quoi::Contenu { cadre, echelle } => {
            let decodee = if demande.genre == Genre::Vectoriel {
                taille_dessinee(taille_reelle, cadre.voulu)
            } else {
                taille_decodee(taille_reelle, cadre.voulu, echelle.valeur())
            };
            Lu::Image {
                image: pixels(decodee),
                taille_reelle,
                voulue: decodee,
                decodee,
            }
        }
        Quoi::Region { region, sortie } => Lu::Region {
            image: pixels(*sortie),
            region: *region,
        },
        Quoi::Parcours | Quoi::Taille | Quoi::Onde | Quoi::Page { .. } | Quoi::Vue3d(_) => Lu::Rien,
    }
}

/// La toile des GIF animés du lecteur d'essai, en pixels réels.
pub(super) const TOILE: (u32, u32) = (1200, 800);

/// Un GIF animé de `nombre` images de `delai_ms` ms, lu pour le cadre de `demande` : l'image de
/// rang `r` a tous ses octets à `r` (on la reconnaît à son premier).
pub(super) fn animation_lue(demande: &DemandeApercu, nombre: usize, delai_ms: u32) -> Lu {
    let Quoi::Contenu { cadre, echelle } = demande.quoi else {
        panic!("une animation se lit pour un cadre : {demande:?}");
    };
    let (l, h) = taille_decodee(TOILE, cadre.voulu, echelle.valeur());
    let image = |rang: usize| {
        SharedPixelBuffer::clone_from_slice(&vec![rang as u8; (l * h * 4) as usize], l, h)
    };
    Lu::Animation {
        images: (0..nombre).map(image).collect(),
        delais_ms: vec![delai_ms; nombre],
        taille_reelle: TOILE,
        voulue: (l, h),
        complete: true,
        suite: None,
    }
}
