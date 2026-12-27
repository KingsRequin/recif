//! La forme d'onde d'un son (R273) : le pic de chaque colonne, réduit au fil du décodage. La durée
//! qu'annonce un fichier peut être fausse : rien ici n'en dépend (R458).

/// Les cases tenues par colonne rendue, au plus : la fin d'un son tombe à un huitième de colonne près.
const CASES_PAR_COLONNE: usize = 16;

/// Une onde qui se réduit à mesure que les échantillons arrivent, quel que soit leur nombre.
pub struct Onde {
    colonnes: usize,
    /// Le pic de chaque case pleine ; pleines toutes, elles fusionnent deux à deux.
    pics: Vec<f32>,
    /// Les échantillons d'une case.
    par_case: usize,
    /// La case en cours : son pic, et les échantillons qu'elle a.
    pic: f32,
    dedans: usize,
}

impl Onde {
    pub fn nouvelle(colonnes: usize) -> Self {
        Self {
            colonnes,
            pics: Vec::new(),
            par_case: 1,
            pic: 0.0,
            dedans: 0,
        }
    }

    /// La suite des échantillons, dans l'ordre. Un échantillon qui n'est pas un nombre ne compte pas.
    pub fn ajouter(&mut self, mut bloc: &[f32]) {
        if self.colonnes == 0 {
            return;
        }
        while !bloc.is_empty() {
            let (ici, suite) = bloc.split_at(bloc.len().min(self.par_case - self.dedans));
            self.pic = ici
                .iter()
                .map(|v| v.abs())
                .filter(|v| v.is_finite())
                .fold(self.pic, f32::max);
            self.dedans += ici.len();
            bloc = suite;
            if self.dedans == self.par_case {
                self.pics.push(std::mem::take(&mut self.pic));
                self.dedans = 0;
                if self.pics.len() == self.colonnes * CASES_PAR_COLONNE {
                    self.fusionner();
                }
            }
        }
    }

    /// Des cases deux fois plus longues, deux fois moins nombreuses.
    fn fusionner(&mut self) {
        let moitie = self.pics.len() / 2;
        for i in 0..moitie {
            self.pics[i] = self.pics[2 * i].max(self.pics[2 * i + 1]);
        }
        self.pics.truncate(moitie);
        self.par_case *= 2;
    }

    /// Le pic de chaque colonne, le plus grand à 255 ; des zéros pour un silence.
    pub fn finir(mut self) -> Vec<u8> {
        if self.dedans > 0 {
            self.pics.push(self.pic);
        }
        let cases = self.pics.len();
        let sommet = self.pics.iter().copied().fold(0.0, f32::max);
        if sommet == 0.0 {
            return vec![0; self.colonnes];
        }
        (0..self.colonnes)
            .map(|colonne| {
                let debut = colonne * cases / self.colonnes;
                let fin = ((colonne + 1) * cases / self.colonnes).max(debut + 1);
                let pic = self.pics[debut..fin].iter().copied().fold(0.0, f32::max);
                (pic / sommet * 255.0).round() as u8
            })
            .collect()
    }
}

/// Le pic de chacune des `colonnes` parts égales de `echantillons`, le plus grand à 255.
pub fn reduire(echantillons: &[f32], colonnes: usize) -> Vec<u8> {
    let mut onde = Onde::nouvelle(colonnes);
    onde.ajouter(echantillons);
    onde.finir()
}

#[cfg(test)]
mod tests;
