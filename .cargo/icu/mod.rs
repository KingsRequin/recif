// Les données que les paquets `icu_*_data` embarquent quand `ICU4X_DATA_DIR` désigne ce dossier (.cargo/config.toml) :
// c'est la porte qu'ICU4X prévoit pour choisir les siennes. Chacun inclut ce fichier, et y retrouve ses propres données,
// sauf une : le dictionnaire chinois et japonais, 2 Mo (R3089).
//
// Ce dictionnaire ne sert qu'à dire où un mot commence dans une suite d'idéogrammes. Les lignes se coupent sans lui, entre
// deux idéogrammes, et Slint ne choisit pas un mot au double-clic avec lui. Seul un lecteur d'écran, mot à mot, y perd.
// Ceux du thaï, du lao, du khmer et du birman restent : là, les lignes se coupent entre les mots.
//
// Cargo ne surveille pas ce fichier : après un changement, `cargo clean -p icu_segmenter_data`.
// Essais : crates/recif-porte/tests/coupures.rs.

// `data/mod.rs` inclut chaque donnée par son nom. Ce `include` passe devant celui du langage et écarte l'une d'elles.
macro_rules! include {
    ("segmenter_dictionary_auto_v2.rs.data") => {
        #[doc(hidden)]
        #[macro_export]
        macro_rules! __impl_segmenter_dictionary_auto_v2 {
            ($provider:ty) => {
                impl icu_provider::DataProvider<icu::segmenter::provider::SegmenterDictionaryAutoV2>
                    for $provider
                {
                    fn load(
                        &self,
                        demande: icu_provider::DataRequest,
                    ) -> Result<
                        icu_provider::DataResponse<
                            icu::segmenter::provider::SegmenterDictionaryAutoV2,
                        >,
                        icu_provider::DataError,
                    > {
                        Err(icu_provider::DataErrorKind::IdentifierNotFound.with_req(
                            <icu::segmenter::provider::SegmenterDictionaryAutoV2 as icu_provider::DataMarker>::INFO,
                            demande,
                        ))
                    }
                }
            };
        }
        #[doc(inline)]
        pub use __impl_segmenter_dictionary_auto_v2 as impl_segmenter_dictionary_auto_v2;
    };
    ($donnee:literal) => {
        core::include!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/", $donnee));
    };
}
core::include!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/mod.rs"));
