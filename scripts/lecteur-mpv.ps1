# Commun à mpv.ps1, install.ps1 et versions.ps1 (chargé par « . ») : la bibliothèque du lecteur vidéo, reconnue à son
# empreinte (R274), et sa pose dans un dossier. Son nom porte les 12 premiers chiffres de l'empreinte (R3009) : une autre version
# a un autre nom, et la même ne se copie pas deux fois. Le même nom est dans `video/mod.rs` (un essai les compare).
#Requires -Version 7

$EmpreinteMpv = '3D69287D6484552A4D34A8C1DFA94ABBE9D04BCDF2756C2A369E6B7708150831'
$NomMpv = "libmpv-$($EmpreinteMpv.Substring(0, 12).ToLowerInvariant()).dll"
# Ses licences et celles de ce qu'elle contient : elles l'accompagnent partout où elle se pose.
$TextesMpv = $NomMpv -replace '\.dll$', '-licences.txt'

# Pourquoi cette DLL ne se distribue pas ; vide quand elle le peut, « aucune » pour publier sans vidéo. Commande ce que
# LICENCES-TIERCES.md dit du lecteur (licences.ps1), et ce qui prépare une Release s'arrête sur une raison (R3071).
$MpvNonPubliable = ''

# Où mpv.ps1 la télécharge ; vide tant qu'aucune Release ne la donne. L'archive de ses sources se publie au même endroit.
$ReleaseMpv = 'https://github.com/KingsRequin/recif/releases/download/lecteur-2026-12-27'

# Arrête une publication dont le lecteur n'est pas en règle : DLL qui ne se distribue pas, ou dont personne ne trouverait les
# sources, alors que LICENCES-TIERCES.md dit où elles sont. Ce qui prépare une Release l'appelle d'abord.
function Assert-LecteurPubliable {
    if ($MpvNonPubliable -eq 'aucune') { return }
    if ($MpvNonPubliable) { throw "$NomMpv ne se publie pas : $MpvNonPubliable" }
    if ($ReleaseMpv -notmatch '^https://') {
        throw "$NomMpv se publie avec ses sources : mettre l'adresse de sa Release dans `$ReleaseMpv, ou `$MpvNonPubliable = 'aucune' pour publier sans vidéo"
    }
}

# Vrai si `$Fichier` existe et porte l'empreinte `$Empreinte` (SHA-256).
function Test-Empreinte([string]$Fichier, [string]$Empreinte) {
    (Test-Path -LiteralPath $Fichier -PathType Leaf) -and
    (Get-FileHash -LiteralPath $Fichier -Algorithm SHA256).Hash -eq $Empreinte
}

# Pose la DLL `$Source` dans `$Dossier` si elle y manque. Rend vrai si elle a été copiée. Une autre DLL de ce nom y a été mise par
# l'utilisateur, sa licence le permet : elle reste, sauf avec `-Remplacer`, et cela se dit, car elle peut aussi être abîmée.
# Une source qui n'a pas la bonne empreinte n'est jamais posée. La copie se fait sous un autre nom,
# puis se vérifie et prend sa place d'un coup : une copie coupée ne laisse pas de DLL partielle. Ses licences, à côté de `$Source`,
# viennent avec elle.
function Copy-LecteurMpv([string]$Source, [string]$Dossier, [switch]$Remplacer) {
    $pose = Join-Path $Dossier $NomMpv
    if (Test-Empreinte $pose $EmpreinteMpv) {
        Copy-TextesMpv $Source $Dossier
        return $false
    }
    if ((Test-Path -LiteralPath $pose) -and -not $Remplacer) {
        Write-Warning "$pose n'est pas la DLL de Récif : elle reste, choisie ou abîmée. Pour remettre la nôtre, l'effacer et réinstaller (dans vendor\mpv, Copy-LecteurMpv -Remplacer)."
        return $false
    }
    New-Item -ItemType Directory -Force $Dossier | Out-Null
    $copie = "$pose.neuf"
    try {
        Copy-Item -LiteralPath $Source -Destination $copie -Force
        if (-not (Test-Empreinte $copie $EmpreinteMpv)) {
            throw "$Source n'a pas l'empreinte attendue : rien n'est posé"
        }
        Copy-TextesMpv $Source $Dossier
        Move-Item -LiteralPath $copie -Destination $pose -Force
    } finally {
        Remove-Item -LiteralPath $copie -Force -ErrorAction SilentlyContinue
    }
    return $true
}

# Pose les licences qui sont à côté de la DLL `$Source`, s'il y en a et si elles manquent.
function Copy-TextesMpv([string]$Source, [string]$Dossier) {
    $textes = Join-Path (Split-Path -Parent $Source) $TextesMpv
    $poses = Join-Path $Dossier $TextesMpv
    if ((Test-Path -LiteralPath $textes) -and -not (Test-Path -LiteralPath $poses)) { Copy-Item -LiteralPath $textes -Destination $poses }
}

# La DLL de Récif parmi celles de `$Dossiers`, quel que soit son nom : seule son empreinte compte.
function Find-LecteurMpv([string[]]$Dossiers) {
    $Dossiers | Where-Object { Test-Path -LiteralPath $_ } | ForEach-Object { Get-ChildItem -LiteralPath $_ -File -Filter 'libmpv-*.dll' } |
        Where-Object { Test-Empreinte $_.FullName $EmpreinteMpv } | Select-Object -First 1 -ExpandProperty FullName
}

# Le nom de la DLL que charge `$Exe`, lu dans ses octets ; rien s'il n'en nomme aucune.
function Get-LecteurDe([string]$Exe) {
    $octets = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($Exe))
    if ($octets -match 'libmpv-(2|[0-9a-f]{12})\.dll') { $Matches[0] }
}
