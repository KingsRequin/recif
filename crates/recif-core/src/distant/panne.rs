//! Pourquoi un hôte n'a pas fait ce qu'on lui demandait : une liste fermée, chaque cause avec sa phrase. Ce que l'hôte
//! ou `ssh.exe` a écrit n'y entre jamais : ni à l'écran, ni au journal.

macro_rules! pannes {
    ($($(#[$doc:meta])* $nom:ident => $phrase:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Panne {
            $($(#[$doc])* $nom,)*
        }

        impl Panne {
            pub const TOUTES: &[Self] = &[$(Self::$nom,)*];

            /// Ce que l'utilisateur en lit.
            pub fn phrase(self) -> &'static str {
                match self {
                    $(Self::$nom => $phrase,)*
                }
            }
        }
    };
}

pannes! {
    /// Sa clé n'est pas dans `known_hosts` (R2206).
    HoteInconnu => "Ce serveur n'est pas encore connu de ce PC.",
    CleChangee => "La clé de ce serveur a changé. Récif ne s'y connecte pas.",
    /// Aucune clé acceptée, ou une clé protégée par une phrase : Récif ne peut pas la demander.
    Refuse => "Ce serveur a refusé la connexion : aucune clé de ce PC ne lui convient.",
    Injoignable => "Ce lieu est injoignable : il est éteint, ou hors du réseau.",
    /// La cause ne s'est pas reconnue : ne rien en deviner.
    ConnexionEchouee => "La connexion a échoué.",
    Coupee => "La connexion s'est coupée.",
    /// Il ne répond plus dans le délai.
    Muet => "Ce lieu ne répond plus.",
    SshAbsent => "Le client OpenSSH de Windows n'est pas installé.",
    SansSftp => "Ce serveur ne propose pas l'accès aux fichiers (SFTP).",
    ReponseIllisible => "Ce lieu a donné une réponse que Récif ne comprend pas.",
    /// Un nom vide, `.`, `..`, ou avec `/` ou un zéro (R2219).
    NomImpossible => "Ce lieu a donné un nom de fichier impossible : la lecture s'arrête là.",

    AucunAppareil => "Aucun téléphone n'est joint à ce PC.",
    /// Son numéro n'est pas parmi les joints ; d'autres téléphones le sont peut-être.
    TelephoneParti => "Ce téléphone n'est plus joint de cette façon.",
    NonAutorise => "Accepte le débogage sur le téléphone, puis réessaie.",
    HorsLigne => "Le téléphone est hors ligne : rebranche-le, ou réveille-le.",
    SansSdk => "Récif n'a pas trouvé le SDK Android, qui joint le téléphone.",
    /// Sans `ls_v2`, les tailles au-delà de 4 Go seraient fausses (R2209).
    TelephoneTropAncien => "Ce téléphone est trop ancien pour Récif : mets Android à jour.",
    CheminTropLong => "Ce chemin est trop long pour le téléphone.",

    Introuvable => "L'élément n'existe plus.",
    DroitRefuse => "Ce lieu en refuse l'accès.",
    NomPris => "Un élément porte déjà ce nom.",
    NomRefuse => "Ce lieu refuse ce nom.",
    PasVide => "Le dossier n'est pas vide.",
    PasUnDossier => "Ce n'est pas un dossier.",
    /// Un dossier, un lien ou un élément spécial, là où il faut un fichier.
    PasUnFichier => "Ce n'est pas un fichier.",
    /// Le lien est là, mais rien au bout : sa cible manque, ou les liens tournent en rond ou sont trop nombreux.
    LienSansFin => "Ce lien ne mène nulle part.",
    PremierNiveau => "Un dossier de premier niveau ne se change pas depuis Récif.",
    PlacePleine => "Il n'y a plus de place.",
    /// Le remplaçant n'a pas pu recevoir les droits et les propriétaires de l'ancien : rien n'est remplacé (R2215).
    ProprietaireRefuse => "Ce lieu refuse de rendre le fichier à son propriétaire : rien n'est remplacé.",
    AutreVolume => "Les deux dossiers sont sur des volumes différents : copie-le plutôt.",
    /// Effacer le dossier viderait un autre disque, ou buterait sur lui.
    VolumeMonte => "Un autre volume est monté ici : Récif n'efface pas ce dossier.",
    /// Un geste est parti, et ce qui est là ensuite ne prouve ni qu'il s'est fait, ni le contraire.
    Incertaine => "Récif ne sait pas si c'est fait : relis le dossier avant de recommencer.",
    /// La taille ou la date n'est plus celle qu'on avait lue.
    AChange => "Le fichier a changé pendant ce temps.",
    /// Le fichier de ce PC qu'on envoyait ne se lit plus.
    SourceIllisible => "Le fichier de ce PC ne se lit pas.",
    /// L'hôte n'a pas ce qu'il faut pour le faire sans risque.
    NonPrisEnCharge => "Ce lieu ne sait pas le faire.",
    /// L'utilisateur, ou l'appelant, a arrêté : rien à lui apprendre.
    Arretee => "Arrêté.",
    Interne => "Erreur interne de Récif.",
    /// Un refus de l'hôte sans cause connue.
    Autre => "Ce lieu a refusé, sans dire pourquoi.",
}

impl Panne {
    /// La session ne sert plus : tout autre appel échouerait. D'un geste qui change l'hôte, elle ne dit pas s'il est fait.
    pub fn ferme_la_session(self) -> bool {
        matches!(
            self,
            Self::Coupee
                | Self::Muet
                | Self::ReponseIllisible
                | Self::NomImpossible
                | Self::Incertaine
        )
    }

    /// Une session neuve a une chance de mieux faire : pour relire une liste, elle se rouvre, une fois (R2207).
    pub fn se_retente(self) -> bool {
        matches!(self, Self::Coupee | Self::Muet)
    }

    /// L'hôte n'a jamais été joint : le dossier demandé n'y est pour rien.
    pub fn empeche_la_connexion(self) -> bool {
        matches!(
            self,
            Self::HoteInconnu
                | Self::CleChangee
                | Self::Refuse
                | Self::Injoignable
                | Self::ConnexionEchouee
                | Self::SshAbsent
                | Self::SansSftp
                | Self::AucunAppareil
                | Self::TelephoneParti
                | Self::NonAutorise
                | Self::HorsLigne
                | Self::SansSdk
                | Self::TelephoneTropAncien
        )
    }
}

impl std::fmt::Display for Panne {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.phrase())
    }
}

impl std::error::Error for Panne {}
