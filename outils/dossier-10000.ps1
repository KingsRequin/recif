# Crée, ou supprime, un dossier de 10 000 fichiers variés pour les mesures de vitesse
# (conception, partie 13) :
#   - 10 000 fichiers au premier niveau, dont un sur quatre est une vraie image (JPEG ou PNG),
#     pour que les vignettes visibles soient de vraies vignettes ;
#   - 8 sous-dossiers, triés avant eux (peu : au défilement, la vue doit surtout passer sur des
#     fichiers).
# Les noms se suivent (`fichier-00001.jpg`…) : l'ordre de la liste mêle les types.
#
# Hors du disque système : par défaut sous target\ du dépôt, que git ignore. Un fichier marqueur
# caché est posé à la création ; -Supprimer ne supprime qu'un dossier qui le contient.
#   .\outils\dossier-10000.ps1                    crée
#   .\outils\dossier-10000.ps1 -Supprimer         supprime, et vérifie qu'il n'existe plus
#   .\outils\dossier-10000.ps1 -Dossier D:\ailleurs\dix-mille
#
# Avec -Images, un autre dossier (target\dossier-10000-images) : 10 000 JPEG de 400×300 tous
# différents, pour les miniatures, dont chaque vignette est à calculer.
#   .\outils\dossier-10000.ps1 -Images            crée
#   .\outils\dossier-10000.ps1 -Images -Supprimer supprime
param(
    [string]$Dossier,
    [switch]$Images,
    [switch]$Supprimer
)

$ErrorActionPreference = 'Stop'
$marqueur = '.dossier-10000'
if (-not $Dossier) {
    $nom = if ($Images) { 'target\dossier-10000-images' } else { 'target\dossier-10000' }
    $Dossier = Join-Path (Split-Path -Parent $PSScriptRoot) $nom
}

# Les gardes, avant toute écriture ou suppression : un chemin absolu avec une lettre de lecteur
# (le préfixe \\?\ est accepté), qui n'est ni une racine ni sur le disque du système.
$demande = $Dossier -replace '^\\\\\?\\', ''
if ($demande -notmatch '^[A-Za-z]:\\') { throw "Chemin absolu avec lettre de lecteur exigé : $Dossier" }
$complet = [System.IO.Path]::GetFullPath($demande).TrimEnd('\')
$racine = [System.IO.Path]::GetPathRoot($complet).TrimEnd('\')
if ($complet -ieq $racine) { throw "Refus : $Dossier est la racine d'un disque." }
$systeme = [System.IO.Path]::GetPathRoot([System.IO.Path]::GetFullPath($env:SystemRoot)).TrimEnd('\')
if ($racine -ieq $systeme) { throw "Pas sur le disque système ($systeme) : choisir un autre dossier." }
$Dossier = $complet
$fichierMarqueur = Join-Path $Dossier $marqueur

if ($Supprimer) {
    if (Test-Path -LiteralPath $Dossier) {
        if (-not (Test-Path -LiteralPath $fichierMarqueur)) {
            throw "Refus : $Dossier n'a pas été créé par ce script (pas de $marqueur)."
        }
        Remove-Item -LiteralPath $Dossier -Recurse -Force
    }
    if (Test-Path -LiteralPath $Dossier) { throw "$Dossier existe encore" }
    Write-Host "Supprimé : $Dossier"
    return
}

if (Test-Path -LiteralPath $Dossier) { throw "$Dossier existe déjà (-Supprimer d'abord)." }
New-Item -ItemType Directory -Path $Dossier | Out-Null
Set-Content -LiteralPath $fichierMarqueur -Value 'Créé par outils\dossier-10000.ps1 : supprimable par -Supprimer.'
(Get-Item -LiteralPath $fichierMarqueur -Force).Attributes = 'Hidden'

if ($Images) {
    Add-Type -AssemblyName System.Drawing
    $image = [System.Drawing.Bitmap]::new(400, 300)
    $g = [System.Drawing.Graphics]::FromImage($image)
    $police = [System.Drawing.Font]::new('Segoe UI', 48)
    $hasard = [System.Random]::new(42)
    $couleur = { param($opacite) [System.Drawing.Color]::FromArgb($opacite, $hasard.Next(256), $hasard.Next(256), $hasard.Next(256)) }
    foreach ($i in 1..10000) {
        $fond = [System.Drawing.Drawing2D.LinearGradientBrush]::new(
            [System.Drawing.Point]::new(0, 0), [System.Drawing.Point]::new(400, 300), (& $couleur 255), (& $couleur 255))
        $g.FillRectangle($fond, 0, 0, 400, 300)
        $fond.Dispose()
        foreach ($f in 1..6) {
            $rond = [System.Drawing.SolidBrush]::new((& $couleur 160))
            $g.FillEllipse($rond, $hasard.Next(340), $hasard.Next(240), 30 + $hasard.Next(100), 30 + $hasard.Next(100))
            $rond.Dispose()
        }
        # Son numéro : aucune image n'est celle d'une autre.
        $g.DrawString("$i", $police, [System.Drawing.Brushes]::White, 100, 100)
        $image.Save((Join-Path $Dossier ('image-{0:D5}.jpg' -f $i)), [System.Drawing.Imaging.ImageFormat]::Jpeg)
    }
    $police.Dispose()
    $g.Dispose()
    $image.Dispose()
    Write-Host "Créé : $Dossier (10 000 images)"
    return
}

# Les images de base : 8 dessins de 1280×960 (dégradés et formes), recopiés sous 2 500 noms.
Add-Type -AssemblyName System.Drawing
$bases = @()
$hasard = [System.Random]::new(42)
foreach ($n in 0..7) {
    $image = [System.Drawing.Bitmap]::new(1280, 960)
    $g = [System.Drawing.Graphics]::FromImage($image)
    $pinceau = [System.Drawing.Drawing2D.LinearGradientBrush]::new(
        [System.Drawing.Point]::new(0, 0), [System.Drawing.Point]::new(1280, 960),
        [System.Drawing.Color]::FromArgb($hasard.Next(256), $hasard.Next(256), $hasard.Next(256)),
        [System.Drawing.Color]::FromArgb($hasard.Next(256), $hasard.Next(256), $hasard.Next(256)))
    $g.FillRectangle($pinceau, 0, 0, 1280, 960)
    foreach ($f in 1..30) {
        $couleur = [System.Drawing.Color]::FromArgb(160, $hasard.Next(256), $hasard.Next(256), $hasard.Next(256))
        $g.FillEllipse([System.Drawing.SolidBrush]::new($couleur), $hasard.Next(1100), $hasard.Next(800), 60 + $hasard.Next(300), 60 + $hasard.Next(300))
    }
    $g.Dispose()
    $extension = if ($n % 2 -eq 0) { 'jpg' } else { 'png' }
    $chemin = Join-Path $Dossier "base-$n.$extension"
    $format = if ($n % 2 -eq 0) { [System.Drawing.Imaging.ImageFormat]::Jpeg } else { [System.Drawing.Imaging.ImageFormat]::Png }
    $image.Save($chemin, $format)
    $image.Dispose()
    $bases += $chemin
}

# Le reste : des fichiers courts de toutes les familles, recopiés ou écrits d'un coup.
$autres = @('txt', 'md', 'pdf', 'docx', 'xlsx', 'mp4', 'mp3', 'zip', 'exe', 'dll', 'rs', 'json', 'html', 'ps1', 'iso', 'psd')
$contenu = [byte[]](1..2048 | ForEach-Object { $_ % 251 })
foreach ($i in 1..10000) {
    $nom = 'fichier-{0:D5}' -f $i
    if ($i % 4 -eq 0) {
        $base = $bases[($i / 4) % 8]
        Copy-Item -LiteralPath $base -Destination (Join-Path $Dossier ($nom + [System.IO.Path]::GetExtension($base)))
    } else {
        [System.IO.File]::WriteAllBytes((Join-Path $Dossier ($nom + '.' + $autres[$i % $autres.Count])), $contenu[0..(($i * 7) % 2048)])
    }
}
foreach ($d in 0..7) {
    $sous = Join-Path $Dossier ('dossier-{0:D2}' -f $d)
    New-Item -ItemType Directory -Path $sous | Out-Null
    foreach ($f in 1..(1 + $d % 5)) { [System.IO.File]::WriteAllBytes((Join-Path $sous "note-$f.txt"), $contenu[0..99]) }
}
$bases | Remove-Item -LiteralPath { $_ }
$total = (Get-ChildItem -LiteralPath $Dossier -File).Count
Write-Host "Créé : $Dossier ($total fichiers, 8 dossiers)"
