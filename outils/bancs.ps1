# Commun à comparer-variantes.ps1 et à ses essais (chargé par « . ») : ce que chaque banc dit au journal, et le jugement.
# Une mesure a un nom, une valeur (moins vaut mieux) et, si la conception en fixe un, son objectif. `Seuil` : la perte qui
# refuse, en %.
#Requires -Version 7

# Ce qui varie du simple au double d'un passage à l'autre ne se refuse qu'au-delà du double.
$DuDouble = 100

function New-Mesure([string]$Nom, [double]$Valeur, [double]$Objectif = 0, [double]$Seuil = 3) {
    [pscustomobject]@{ Nom = $Nom; Valeur = $Valeur; Objectif = $Objectif; Seuil = $Seuil }
}

$nombre = '(\d[\d\s]*(?:,\d+)?)'

# Le nombre que `$motif` prend dans `$texte`, virgule française et espaces des milliers compris.
function Get-Nombre([string]$texte, [string]$motif) {
    $m = [regex]::Match($texte, $motif)
    if (-not $m.Success) { throw "le journal ne dit plus « $motif »" }
    [double]::Parse(($m.Groups[1].Value -replace '\s', '' -replace ',', '.'), [cultureinfo]::InvariantCulture)
}

# L'heure de la première ligne du journal qui dit `$quoi`.
function Get-Heure([string]$texte, [string]$quoi) {
    $m = [regex]::Match($texte, "(?m)^(\S+ \S+) \S+ +$quoi")
    if (-not $m.Success) { throw "le journal ne dit plus « $quoi »" }
    [datetime]::ParseExact($m.Groups[1].Value, 'yyyy-MM-dd HH:mm:ss,fff', [cultureinfo]::InvariantCulture)
}

# Le rendu hors écran : de la fenêtre composée à l'image écrite, sans la fabrique des fichiers, qui mesurerait le disque.
function Read-Rendu([string]$texte, [string]$quoi) {
    New-Mesure "$quoi (ms)" ((Get-Heure $texte 'Image écrite') - (Get-Heure $texte 'Seuil du glisser')).TotalMilliseconds
    New-Mesure "$quoi, mémoire au plus haut (Mo)" (Get-Nombre $texte "$nombre Mo au plus haut")
}

function Read-Archives([string]$texte) {
    foreach ($source in 'petits fichiers', 'un gros fichier') {
        New-Mesure "Compresser, $source (ms)" (Get-Nombre $texte "$source, [^:]*: compresser $nombre ms")
        New-Mesure "Extraire, $source (ms)" (Get-Nombre $texte "$source : extraire $nombre ms")
    }
}

function Read-Lot([string]$texte) {
    foreach ($etape in 'le déplacement', "l'annulation") {
        New-Mesure "Lot, $etape (s)" (Get-Nombre $texte "ESSAI lot, $etape : $nombre s,")
        New-Mesure "Lot, $etape, arrêt le plus long (ms)" (Get-Nombre $texte "ESSAI lot, $etape : [^\n]*?plus long $nombre ms") 50 $DuDouble
    }
}

function Read-Fluidite([string]$ligne, [string]$quoi) {
    New-Mesure "$quoi, image médiane (ms)" (Get-Nombre $ligne "durée p50 $nombre /")
    New-Mesure "$quoi, 95 images sur 100 sous (ms)" (Get-Nombre $ligne "/ p95 $nombre /") (1000 / 60)
    New-Mesure "$quoi, images manquées à l'écran" (Get-Nombre $ligne "$nombre écart\(s\) au-delà de 25 ms") 0.5 $DuDouble
    New-Mesure "$quoi, mémoire (Mo)" (Get-Nombre $ligne "mémoire privée $nombre Mo") 200
}

function Read-Defilement([string]$texte, [string]$vue) {
    New-Mesure "Ouvrir, ${vue}, première ligne (ms)" (Get-Nombre $texte "ESSAI ouverture de [^\n]*première ligne après $nombre ms")
    New-Mesure "Ouvrir, ${vue}, dernière vignette (ms)" (Get-Nombre $texte "ESSAI ouverture de [^\n]*dernière vignette visible après $nombre ms")
    $ligne = [regex]::Match($texte, 'ESSAI défilement [^\n]*').Value
    Read-Fluidite $ligne "Défiler, $vue"
    New-Mesure "Défiler, $vue, processeur (ms)" (Get-Nombre $ligne "processeur $nombre ms")
}

function Read-Page([string]$texte) {
    New-Mesure 'Page Projets, à froid, complète (ms)' (Get-Nombre $texte "à froid : [^\n]*?complète $nombre ms")
    New-Mesure 'Page Projets, retenue, première image (ms)' (Get-Nombre $texte "retenue, [^\n]*?première image $nombre ms")
    New-Mesure 'Page Projets, retenue, complète (ms)' (Get-Nombre $texte "retenue, [^\n]*?complète $nombre ms")
    Read-Fluidite ([regex]::Match($texte, 'ESSAI page [^\n]*défilement de [^\n]*').Value) 'Page Projets'
}

# Ce que dit mesurer-repos.ps1.
function Read-Repos([string]$texte) {
    New-Mesure 'Au repos, mémoire (Mo)' (Get-Nombre $texte "Ouverte sur [^\n]* au début, $nombre Mo à la fin") 200
    New-Mesure "Au repos, processeur (% d'un cœur)" (Get-Nombre $texte "Ouverte sur [^\n]*\($nombre % d'un") 0.5 $DuDouble
}

function Get-Mediane([double[]]$valeurs) {
    $v = @($valeurs | Sort-Object)
    ($v[[Math]::Floor(($v.Count - 1) / 2)] + $v[[Math]::Floor($v.Count / 2)]) / 2
}

# Ce qu'un passage retient de ses mesures : la meilleure, que rien n'a ralentie. D'un arrêt ou d'une image manquée, la
# médiane : la meilleure cacherait ceux qui n'arrivent qu'une fois sur deux.
function Get-Retenue([double[]]$valeurs, [double]$seuil) {
    $seuil -gt 3 ? (Get-Mediane $valeurs) : ($valeurs | Measure-Object -Minimum).Minimum
}

# La vraie médiane est entre `Bas` et `Haut` 99 fois sur 100, quelle que soit la forme du bruit (rangs d'une médiane, loi
# binomiale) : il faut 8 passages.
function Get-Intervalle([double[]]$valeurs) {
    $n = $valeurs.Count
    $v = @($valeurs | Sort-Object)
    # Le plus grand rang dont les deux queues réunies restent sous 1 %.
    $rang = 0
    $terme = [Math]::Pow(0.5, $n)
    $queue = $terme
    while (2 * $queue -le 0.01) {
        $rang++
        $terme *= ($n - $rang + 1) / $rang
        $queue += $terme
    }
    [pscustomobject]@{
        Bas  = $rang ? $v[$rang - 1] : [double]::NegativeInfinity
        Haut = $rang ? $v[$n - $rang] : [double]::PositiveInfinity
    }
}

# Juge une série : à chaque passage, la variante sur la référence, prises l'une après l'autre. Le vrai écart :
#   tenue     il est sous le seuil en entier
#   perte     il est au-dessus en entier
#   indécis   il le chevauche : le bruit ne laisse pas trancher
function Get-Jugement([double[]]$reference, [double[]]$variante, [double]$seuil = 3) {
    $n = $reference.Count
    if (-not $n -or $n -ne $variante.Count) { throw 'il faut autant de mesures de chaque côté' }
    $ecarts = @(0..($n - 1) | ForEach-Object {
            if ($reference[$_] -gt 0) { ($variante[$_] / $reference[$_] - 1) * 100 }
            elseif ($variante[$_] -gt 0) { [double]::PositiveInfinity }
            else { 0.0 }
        })
    $entre = Get-Intervalle $ecarts
    [pscustomobject]@{
        Ecart = Get-Mediane $ecarts
        Bas   = $entre.Bas
        Haut  = $entre.Haut
        Dit   = if ($entre.Haut -le $seuil) { 'tenue' } elseif ($entre.Bas -gt $seuil) { 'perte' } else { 'indécis' }
    }
}

# Le même, l'objectif compris. Il est perdu si la référence le tient à coup sûr et la variante sûrement pas. Il ne compte plus
# si la variante le tient, si la référence le manque déjà, ou si l'écart est petit à coup sûr ; sinon, on ne sait pas.
# Sous un seuil large, une valeur infime ne dit rien : le double se compte à partir d'un dixième de l'objectif.
function Get-Verdict([double[]]$reference, [double[]]$variante, [double]$objectif, [double]$seuil) {
    $large = $seuil -gt 3
    $socle = $large ? $objectif / 10 : 0
    $j = Get-Jugement @($reference | ForEach-Object { [Math]::Max($_, $socle) }) $variante $seuil
    if (-not $objectif -or $j.Dit -eq 'perte') { return $j }
    $avant = Get-Intervalle $reference
    $apres = Get-Intervalle $variante
    if ($apres.Haut -le $objectif -or $avant.Bas -gt $objectif) { return $j }
    if ($avant.Haut -le $objectif -and $apres.Bas -gt $objectif) { $j.Dit = 'objectif perdu' }
    elseif ($large -or $j.Dit -ne 'tenue') { $j.Dit = 'indécis' }
    $j
}

# Le jugement de tout : une perte ou un objectif perdu refuse ; sinon, un seul banc indécis suffit à ne pas savoir, et
# « gardée » tout court veut que rien ne manque.
function Get-Conclusion([string[]]$dits, [string[]]$manquants) {
    if ($dits -match 'perte|objectif perdu') { 'refusée' }
    elseif ($dits -contains 'indécis' -or -not $dits) { 'indécise' }
    elseif ($manquants) { 'gardée sur ces bancs' }
    else { 'gardée' }
}
