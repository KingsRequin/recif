# Mesure la mémoire de Récif pendant que son aperçu passe sur un fichier de chaque genre, dans une
# seule fenêtre d'essai (jamais activée, sans son), puis une fois son dossier vidé : ce qui reste
# compte, Récif vit en fond toute la journée. Compte à part Récif, ses processus enfants (PDF, vidéo)
# et les programmes d'Office nés pendant la mesure. Mémoire privée, relevée quatre fois par seconde
# environ ; le plus haut de chaque ligne.
#
#   .\outils\mesurer-apercu.ps1 [-Autres a.docx, b.xlsx] [-Place 0,0,1600,900]
#   .\outils\mesurer-apercu.ps1 -Tours 3      (ce qui grandit encore au troisième tour est une fuite)
#   .\outils\mesurer-apercu.ps1 -Regle 15     (puis la fenêtre se ferme, et la règle des 5 minutes
#                                             passe au bout de 15 s : ce qui reste, caché)
#
# Les fichiers sont copiés dans un dossier temporaire, supprimé à la fin, comme celui des données de Récif
# (`APPDATA`). Sans -Place (pixels physiques),
# la zone utile de l'écran le plus à gauche. La DLL de mpv est celle de `just mpv`. Refuse de partir sur un document
# si un programme d'Office tourne déjà.
param(
    [string[]]$Autres = @(),
    [int]$Tours = 1,
    [string]$Exe = "$PSScriptRoot\..\target\release\recif.exe",
    [string]$Place,
    [int]$Cadence = 4000,
    [int[]]$Apres = @(2, 10, 35, 60),
    [int]$Regle = 0
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '..\scripts\lecteur-mpv.ps1')
$Exe = (Resolve-Path $Exe).Path
$office = 'WINWORD', 'EXCEL', 'POWERPNT', 'ai'
$deja = @(Get-Process $office -ErrorAction Ignore)
if ($deja -and ($Autres -match '\.(doc|xls|ppt)')) { throw "Office tourne déjà (PID $($deja.Id -join ', ')) : rien n'est lancé" }
if (-not $Place) { $Place = (& "$PSScriptRoot\ecran-de-mesure.ps1").Place }

$dossier = Join-Path ([IO.Path]::GetTempPath()) "recif-mesure-$PID"
$essai = "mesure-$PID"
$donnees = "$dossier-donnees"
$journal = "$donnees\Recif\recif-essai-fenetre.log"
$recif = $null
$mo = { param($o) '{0:N1}' -f ($o / 1MB) }

# La mémoire privée de Récif, de ses enfants et des programmes d'Office nés depuis le début.
function Read-Memoire {
    $somme = { param($p) [long]($p | Measure-Object PrivateMemorySize64 -Sum).Sum }
    $recif.Refresh()
    # Mort, il ne prend plus rien : sa mesure serait parfaite.
    if ($recif.HasExited) { throw "Récif s'est arrêté seul (code $($recif.ExitCode))" }
    $enfants = @(Get-Process recif -ErrorAction Ignore | Where-Object { $_.Parent.Id -eq $recif.Id })
    $nes = @(Get-Process $office -ErrorAction Ignore | Where-Object Id -NotIn $deja.Id)
    [pscustomobject]@{ Recif = $recif.PrivateMemorySize64; Enfants = & $somme $enfants; Office = & $somme $nes; Nombre = $enfants.Count + $nes.Count }
}

# Relève la mémoire jusqu'à `$fin` ; le plus haut de chacun, et la dernière valeur de Récif.
function Watch-Memoire([string]$quoi, [DateTime]$fin) {
    $haut = @{ Recif = 0; Enfants = 0; Office = 0 }
    do {
        $m = Read-Memoire
        foreach ($k in 'Recif', 'Enfants', 'Office') { $haut[$k] = [Math]::Max($haut[$k], $m.$k) }
        Start-Sleep -Milliseconds 200
    } while ((Get-Date) -lt $fin)
    [pscustomobject]@{ Quoi = $quoi; 'Récif' = & $mo $haut.Recif; 'à la fin' = & $mo $m.Recif; 'Enfants' = & $mo $haut.Enfants; 'Office' = & $mo $haut.Office; 'Programmes à la fin' = $m.Nombre }
}

try {
    New-Item -ItemType Directory "$dossier\000 dossier", $donnees | Out-Null
    Copy-Item "$PSScriptRoot\rendus\medias\photo.jpg" "$dossier\000 dossier"
    $medias = Get-ChildItem "$PSScriptRoot\rendus\medias" -File | Where-Object Name -NotIn 'fabriquer.py', '.gitattributes'
    $langages = Get-ChildItem "$PSScriptRoot\mesures" -File
    $sources = @(@($medias) + @($langages) + (Get-Item $Exe) + @($Autres | ForEach-Object { Get-Item $_ })) * $Tours
    $rang = 0
    $noms = foreach ($source in $sources) {
        $nom = '{0:000} {1}' -f ++$rang, $source.Name
        Copy-Item $source $(Join-Path $dossier $nom)
        $nom
    }
    $debut = Get-Date
    $recif = Start-Process $Exe -PassThru -Environment @{ APPDATA = $donnees; RECIF_LOG = 'debug'; RECIF_MPV = (Resolve-Path "$PSScriptRoot\..\vendor\mpv\$NomMpv").Path } -ArgumentList @(
        '--essai-fenetre', '--place', $Place, '--dossier', "`"$dossier`"", '--choisir', '"000 dossier"',
        '--apercu', 'oui', '--instance', $essai, '--rafale', $noms.Count, '--cadence', $Cadence
        if ($Regle) { '--regle', $Regle })
    # Le premier élément reste 2 s et une cadence (essai/rafale.rs), l'ouverture comprise.
    $fin = $debut.AddMilliseconds(2000 + $Cadence)
    $lignes = @(Watch-Memoire '000 dossier' $fin)
    foreach ($nom in $noms) {
        $fin = $fin.AddMilliseconds($Cadence)
        $lignes += Watch-Memoire $nom $fin
    }
    Get-ChildItem $dossier | Remove-Item -Recurse -Force
    $fin = Get-Date
    foreach ($s in $Apres) { $lignes += Watch-Memoire "dossier vidé, $s s" $fin.AddSeconds($s) }
    if ($Regle) {
        # Un message de fermeture à sa propre fenêtre, comme sa croix ; elle se cache.
        $null = $recif.CloseMainWindow()
        $fin = Get-Date
        $lignes += Watch-Memoire 'fenêtre cachée' $fin.AddSeconds($Regle - 2)
        $lignes += Watch-Memoire 'après la règle des 5 minutes' $fin.AddSeconds($Regle + 8)
    }
    $lignes | Format-Table -AutoSize | Out-String -Width 160 | Write-Host
    Write-Host 'Journal :'
    Get-Content $journal -Encoding utf8 | Where-Object {
        ($_ -match '^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d') -and [datetime]$Matches[0] -ge $debut.AddSeconds(-1) -and $_ -match 'AVERT|ERREUR|PremiereImage|Montre|ESSAI|Règle'
    } | Write-Host
} finally {
    if ($recif -and -not $recif.HasExited) {
        # Sous ses données aussi : `--quit` écrit au journal, qui serait sinon celui de l'installé.
        $avant = $env:RECIF_INSTANCE, $env:APPDATA
        $env:RECIF_INSTANCE, $env:APPDATA = $essai, $donnees
        try { & $Exe --quit | Out-Null } finally { $env:RECIF_INSTANCE, $env:APPDATA = $avant }
        if (-not $recif.WaitForExit(10000)) { Stop-Process -Id $recif.Id -Force; $null = $recif.WaitForExit(10000) }
    }
    foreach ($d in $dossier, $donnees) { if (Test-Path $d) { Remove-Item $d -Recurse -Force } }
}
