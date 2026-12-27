# Compare deux compilations de Récif (plan 12, tâche 4) : chacune est un dossier de trois programmes, posé par
# scripts\compiler.ps1 -Sortie <dossier>. Dit « gardée », « refusée », « indécise » ou « gardée sur ces bancs » (codes 0 à 3).
#   .\outils\comparer-variantes.ps1 -Reference target\variantes\reference -Variante target\variantes\essai [-Fenetre]
#
# Un tour à blanc, puis des passages où les deux se suivent, chacune la première une fois sur deux. Chacune y passe `-Fois`
# fois et garde sa meilleure mesure : ce qui dérange un programme ne fait que le ralentir. Une variante est refusée si un
# banc perd plus de 3 %, ou un objectif de la conception que la référence tient ; elle est gardée si aucun ne perd tant.
# Entre les deux, le bruit ne laisse pas trancher : « indécise », et elle ne se garde pas. Un banc tranché ne se rejoue
# plus : huit passages au moins, `-Passes` au plus (bancs.ps1). « Gardée sur ces bancs » : il en manque, qui sont nommés.
#
# Rien d'autre ne doit tourner. Une mesure pendant laquelle le reste du PC a pris plus de `-Bruit` cœur ne compte pas : une
# compilation à un seul fil en prend un. Elle se refait au calme, et le script renonce s'il ne vient pas.
#
# Sans fenêtre visible : la liste qui défile en Détails et en miniatures, une image de 40 Mpx, un gros zip lu dans l'aperçu
# (rendu hors écran, donc sans l'envoi à l'écran), compresser et extraire, et un lot déplacé puis annulé dans une fenêtre
# que Windows ne montre pas (--masquee).
#
# Avec -Fenetre, en plus, sur un autre écran que le principal (-Ecran, sinon le plus à gauche) et sans s'activer : le vrai
# défilement en Détails et en miniatures, l'ouverture, la page Projets et la mémoire au repos. Rien d'autre ne les donne. Le
# dépôt doit être hors du disque de Windows (dossier-10000.ps1).
#
# -Bancs 'lot', 'zip' n'en mène que quelques-uns. -Repetition prépare tout et montre chaque commande, sans rien lancer.
# -SansVitesse ne donne que les tailles.
#Requires -Version 7
param(
    [Parameter(Mandatory)][string]$Reference,
    [Parameter(Mandatory)][string]$Variante,
    [ValidateRange(8, 200)][int]$Passes = 24,
    [ValidateRange(1, 9)][int]$Fois = 3,
    [double]$Bruit = 0.5,
    [string[]]$Bancs,
    [switch]$Fenetre,
    [string]$Ecran,
    [switch]$Repetition,
    [switch]$SansVitesse
)

$ErrorActionPreference = 'Stop'
# mesurer-repos.ps1 écrit ses nombres selon la langue.
[cultureinfo]::CurrentCulture = 'fr-FR'
. (Join-Path $PSScriptRoot 'bancs.ps1')
. (Join-Path $PSScriptRoot '..\scripts\programme.ps1')
$dossiers = [ordered]@{
    reference = (Resolve-Path -LiteralPath $Reference).ProviderPath
    variante  = (Resolve-Path -LiteralPath $Variante).ProviderPath
}

function Write-Taille([string]$quoi, [long]$avant, [long]$apres) {
    $part = if ($avant) { ($apres / $avant - 1) * 100 } else { 0 }
    Write-Host ('{0,-60} {1,12:N0} {2,12:N0} {3,8:+0.0;-0.0;0.0} %' -f $quoi, $avant, $apres, $part)
}
Write-Host ('{0,-60} {1,12} {2,12}' -f 'Taille, en octets', 'référence', 'variante')
foreach ($nom in 'recif.exe', 'recif-porte.exe', 'recif_menu.dll') {
    $deux = $dossiers.Values | ForEach-Object { (Get-Item -LiteralPath (Join-Path $_ $nom)).Length }
    Write-Taille $nom $deux[0] $deux[1]
}
$sections = $dossiers.Values | ForEach-Object {
    $tailles = [ordered]@{}
    (Read-Programme (Join-Path $_ 'recif.exe')).Sections | ForEach-Object { $tailles[$_.Nom] = $_.Taille }
    $tailles
}
foreach ($nom in @($sections[0].Keys) + @($sections[1].Keys) | Select-Object -Unique) {
    Write-Taille "  recif.exe, $nom" $sections[0][$nom] $sections[1][$nom]
}
if ($SansVitesse) { return }

Add-Type -TypeDefinition @'
using System.Runtime.InteropServices;
public static class TempsDuPC {
    [DllImport("kernel32.dll")] static extern bool GetSystemTimes(out long repos, out long noyau, out long usager);
    // Le temps occupé de tous les cœurs, et le temps en tout, en centaines de nanosecondes. Le noyau comprend le repos.
    public static long[] Lire() {
        GetSystemTimes(out long repos, out long noyau, out long usager);
        return new[] { noyau + usager - repos, noyau + usager };
    }
}
'@

# Les cœurs pris depuis `$avant` par tout ce qui n'est pas `$sien` (centaines de nanosecondes).
function Get-Autres([long[]]$avant, [long]$sien = 0) {
    $apres = [TempsDuPC]::Lire()
    [double]$occupe = $apres[0] - $avant[0] - $sien
    [Math]::Max(0.0, [Environment]::ProcessorCount * $occupe / ($apres[1] - $avant[1]))
}

# Attend que le reste du PC laisse deux secondes de calme ; renonce au bout de dix minutes en tout.
$script:attendu = 0
function Wait-Calme {
    while ($true) {
        $avant = [TempsDuPC]::Lire()
        Start-Sleep -Seconds 2
        $autres = Get-Autres $avant
        if ($autres -le $Bruit) { return }
        if (($script:attendu += 2) -gt 600) { throw "le PC n'est pas calme : les autres programmes prennent {0:N1} cœur" -f $autres }
    }
}

$travail = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot "..\target\comparer-$PID"))
$lot = Join-Path $travail 'lot'
$dixMille = Join-Path $travail 'dix-mille'
New-Item -ItemType Directory $travail, $lot | Out-Null
$libre = $null
if ($Fenetre) {
    $libre = & "$PSScriptRoot\ecran-de-mesure.ps1" $Ecran
    if ($libre.Principal) { throw "c'est l'écran principal : en choisir un autre par -Ecran" }
}

# Refait `$mesurer` jusqu'à ce que rien ne le dérange, et rend son texte. Il rend aussi le temps de processeur du programme
# mesuré, s'il le connaît.
function Invoke-AuCalme([string]$quoi, [scriptblock]$mesurer) {
    foreach ($essai in 1..20) {
        $avant = [TempsDuPC]::Lire()
        $fait = & $mesurer
        $autres = Get-Autres $avant $fait.Sien
        if ($autres -le $Bruit) { return $fait.Texte }
        Write-Host ('  dérangé : le reste du PC a pris {0:N1} cœur, à refaire' -f $autres)
        Wait-Calme
    }
    throw "le PC n'est pas calme : $quoi dérangé vingt fois"
}

# Lance `recif.exe` sous les données de son côté et rend son journal ; un échec arrête tout.
function Invoke-Recif([string]$qui, [string[]]$arguments, [string]$journal, [hashtable]$de = @{}) {
    $exe = Join-Path $dossiers[$qui] 'recif.exe'
    $lignes = $arguments | ForEach-Object { "`"$_`"" }
    if ($Repetition) { Write-Host "  $qui : recif.exe $lignes"; return }
    $donnees = Join-Path $travail "donnees-$qui"
    $fichier = Join-Path $donnees "Recif\$journal"
    Invoke-AuCalme $arguments[0] {
        Remove-Item -LiteralPath $fichier -Force -ErrorAction Ignore
        $p = Start-Process $exe -PassThru -Environment (@{ APPDATA = $donnees; LOCALAPPDATA = $donnees } + $de) -ArgumentList $lignes
        $null = $p.Handle
        if (-not $p.WaitForExit(300000)) { Stop-Process -Id $p.Id -Force; throw "rien n'a fini en 5 minutes : $($arguments[0])" }
        $texte = Get-Content -LiteralPath $fichier -Raw -Encoding utf8
        if ($p.ExitCode) { throw "échec (code $($p.ExitCode)) : $($arguments[0])`n$texte" }
        @{ Texte = $texte; Sien = $p.TotalProcessorTime.Ticks }
    }
}

function Invoke-Rendu([string]$qui, [string]$scenario, [string]$quoi) {
    $texte = Invoke-Recif $qui @('--rendu', (Join-Path $travail "$scenario.toml"), '--sortie', (Join-Path $travail "$scenario.png")) 'recif-rendu.log'
    if ($texte) { Read-Rendu $texte $quoi }
}

# Chaque banc reçoit `reference` ou `variante`, et rend ses mesures.
$menes = [ordered]@{
    details    = { param($qui) Invoke-Rendu $qui 'details' 'Défiler en Détails, hors écran' }
    miniatures = { param($qui) Invoke-Rendu $qui 'miniatures' 'Défiler en miniatures, hors écran' }
    image      = { param($qui) Invoke-Rendu $qui 'image' 'Image de 40 Mpx' }
    zip        = { param($qui) Invoke-Rendu $qui 'zip' 'Zip de 60 000 éléments' }
    archives   = {
        param($qui)
        $texte = Invoke-Recif $qui @('--essai-outils', 'archives') 'recif-essai.log' @{ RECIF_MESURE_NOMBRE = '500'; RECIF_MESURE_GROS = '32' }
        if ($texte) { Read-Archives $texte }
    }
    lot        = {
        param($qui)
        $texte = Invoke-Recif $qui @('--essai-lot', $lot, '--masquee') 'recif-essai.log' @{ RECIF_MESURE_NOMBRE = '300' }
        if ($texte) { Read-Lot $texte }
    }
}
if ($Fenetre) {
    $menes['defiler-details'] = {
        param($qui)
        $texte = Invoke-Recif $qui @('--essai-defilement', $dixMille, '--vue', 'details', '--place', $libre.Place) 'recif-essai.log'
        if ($texte) { Read-Defilement $texte 'Détails' }
    }
    $menes['defiler-miniatures'] = {
        param($qui)
        $texte = Invoke-Recif $qui @('--essai-defilement', $dixMille, '--vue', 'miniatures', '--place', $libre.Place) 'recif-essai.log'
        if ($texte) { Read-Defilement $texte 'miniatures' }
    }
    $menes['page'] = {
        param($qui)
        $texte = Invoke-Recif $qui @('--essai-page', 'projets', '--place', $libre.Place) 'recif-essai.log'
        if ($texte) { Read-Page $texte }
    }
    $menes['repos'] = {
        param($qui)
        $exe = Join-Path $dossiers[$qui] 'recif.exe'
        if ($Repetition) { Write-Host "  $qui : mesurer-repos.ps1 -Exe $exe -Dossier $dixMille -Secondes 10"; return }
        # Le Récif mesuré compte ici parmi les autres : au repos, il ne prend presque rien.
        Read-Repos (Invoke-AuCalme 'le repos' {
                $dit = & "$PSScriptRoot\mesurer-repos.ps1" -Exe $exe -Dossier $dixMille -Place $libre.Place -Secondes 10 *>&1 | Out-String -Width 4096
                @{ Texte = $dit; Sien = 0 }
            })
    }
}
$tous = @($menes.Keys) + @(if (-not $Fenetre) { 'defiler-details', 'defiler-miniatures', 'page', 'repos' })
if ($Bancs) {
    $inconnus = $Bancs | Where-Object { -not $menes.Contains($_) }
    if ($inconnus) { throw "bancs inconnus : $inconnus (il y a : $($menes.Keys))" }
    foreach ($nom in @($menes.Keys)) { if ($nom -notin $Bancs) { $menes.Remove($nom) } }
}

$manquants = @($tous | Where-Object { -not $menes.Contains($_) })

# Les fichiers des bancs, les mêmes pour les deux.
function New-Fichiers {
    Add-Type -AssemblyName System.Drawing
    $hasard = [Random]::new(12)
    $petite = [Drawing.Bitmap]::new(640, 400)
    $trait = [Drawing.Graphics]::FromImage($petite)
    foreach ($i in 1..600) {
        $couleur = [Drawing.Color]::FromArgb($hasard.Next(256), $hasard.Next(256), $hasard.Next(256))
        $pinceau = [Drawing.SolidBrush]::new($couleur)
        $trait.FillEllipse($pinceau, $hasard.Next(640), $hasard.Next(400), $hasard.Next(4, 90), $hasard.Next(4, 90))
        $pinceau.Dispose()
    }
    $petite.Save((Join-Path $travail 'petite.jpg'), [Drawing.Imaging.ImageFormat]::Jpeg)
    $grande = [Drawing.Bitmap]::new($petite, 8000, 5000)
    $grande.Save((Join-Path $travail 'grande.jpg'), [Drawing.Imaging.ImageFormat]::Jpeg)
    $trait.Dispose(); $petite.Dispose(); $grande.Dispose()
    $zip = [IO.Compression.ZipFile]::Open((Join-Path $travail 'gros.zip'), 'Create')
    foreach ($i in 1..60000) { $null = $zip.CreateEntry("dossier-$($i % 300)/element-$i.txt") }
    $zip.Dispose()

    $molette = (1..150 | ForEach-Object { '  { molette = [900.0, 600.0, -120.0] },' }) -join "`n"
    $tete = "largeur = 1920`nhauteur = 1030`n"
    $images = (1..60 | ForEach-Object { "  { nom = `"a-photo-$_.jpg`", source = `"petite.jpg`" }," }) -join "`n"
    $scenarios = @{
        details    = "${tete}apercu = false`nseries = [{ nom = `"fichier-#.txt:52000`", combien = 3000 }]`ngestes = [`n$molette`n]"
        miniatures = "${tete}apercu = false`nmedias = [`n$images`n]`nseries = [{ nom = `"element-#.txt:52000`", combien = 3000 }]`ngestes = [`n  { touche = `"2`", ctrl = true, maj = true },`n$molette`n]"
        image      = "${tete}medias = [{ nom = `"grande.jpg`", source = `"grande.jpg`" }]`ngestes = [{ choisir = `"grande.jpg`" }]"
        zip        = "${tete}medias = [{ nom = `"gros.zip`", source = `"gros.zip`" }]`ngestes = [{ choisir = `"gros.zip`" }]"
    }
    foreach ($nom in $scenarios.Keys) { [IO.File]::WriteAllText((Join-Path $travail "$nom.toml"), $scenarios[$nom]) }
    if ($Fenetre) { & "$PSScriptRoot\dossier-10000.ps1" -Dossier $dixMille | Out-Null }
}

$mesures = [ordered]@{}
$ouverts = [Collections.Generic.List[string]]@($menes.Keys)
$montre = [Diagnostics.Stopwatch]::StartNew()
$passe = 0
try {
    New-Fichiers
    if (-not $Repetition) { Wait-Calme }
    # Le passage 0, à blanc : le premier lancement paie seul la lecture de l'exe sur le disque.
    for (; $passe -le $Passes -and $ouverts; $passe++) {
        Write-Host "Passage $passe : $($ouverts -join ', ')"
        $ordre = if ($passe % 2) { 'reference', 'variante' } else { 'variante', 'reference' }
        foreach ($banc in $ouverts) {
            $lues = foreach ($fois in 1..($passe ? $Fois : 1)) {
                foreach ($qui in $ordre) { & $menes[$banc] $qui | Select-Object *, @{ Name = 'Qui'; Expression = { $qui } } }
            }
            if (-not $passe) { continue }
            foreach ($groupe in $lues | Group-Object Nom, Qui) {
                $m = $groupe.Group[0]
                if (-not $mesures.Contains($m.Nom)) {
                    $mesures[$m.Nom] = @{ Banc = $banc; Objectif = $m.Objectif; Seuil = $m.Seuil; reference = @(); variante = @() }
                }
                $mesures[$m.Nom][$m.Qui] += Get-Retenue $groupe.Group.Valeur $m.Seuil
            }
        }
        if ($Repetition) { return }
        if ($passe -lt 8 -or $passe % 2) { continue }
        foreach ($banc in @($ouverts)) {
            $restent = $mesures.Values | Where-Object { $_.Banc -eq $banc -and (Get-Verdict $_.reference $_.variante $_.Objectif $_.Seuil).Dit -eq 'indécis' }
            if (-not $restent) { $null = $ouverts.Remove($banc) }
        }
    }
} finally {
    # Le dossier que ce script vient de créer, et lui seul.
    if ($travail -and (Test-Path -LiteralPath $travail)) { Remove-Item -LiteralPath $travail -Recurse -Force }
}

Write-Host ''
Write-Host ('{0,-60} {1,12} {2,12} {3,10}   {4,-20} {5}' -f 'Médianes', 'référence', 'variante', 'écart', '99 fois sur 100', 'passages')
$dits = foreach ($nom in $mesures.Keys) {
    $m = $mesures[$nom]
    $j = Get-Verdict $m.reference $m.variante $m.Objectif $m.Seuil
    Write-Host ('{0,-60} {1,12:N1} {2,12:N1} {3,8:+0.0;-0.0;0.0} %   {4,-20} {5,2}  {6}' -f $nom, (Get-Mediane $m.reference), (Get-Mediane $m.variante),
        $j.Ecart, ('{0:+0.0;-0.0;0.0} à {1:+0.0;-0.0;0.0} %' -f $j.Bas, $j.Haut), $m.reference.Count, $j.Dit)
    $j.Dit
}
$conclusion = Get-Conclusion $dits $manquants
if ($manquants) { Write-Host "Bancs qui manquent : $($manquants -join ', ')" }
Write-Host ('Variante {0}, en {1:N1} minutes.' -f $conclusion, $montre.Elapsed.TotalMinutes)
exit (@{ 'gardée' = 0; 'refusée' = 1; 'indécise' = 2; 'gardée sur ces bancs' = 3 })[$conclusion]
