# Pose la DLL du lecteur vidéo, et ses licences, dans vendor\mpv (ignoré par git, R274). C'est la nôtre, compilée par outils\lecteur\compiler.py :
#   .\scripts\mpv.ps1 -Depuis <dossier>    la prend où la recette l'a rendue (`rendu`), ou là où elle a été gardée
#   .\scripts\mpv.ps1                      la télécharge de sa Release (`$ReleaseMpv`), si elle manque
# Elle se vérifie par son SHA-256 ; une empreinte fausse arrête tout, et rien n'est posé. `-Dossier` pose ailleurs, pour éprouver
# le script.
#Requires -Version 7
param([string]$Depuis, [string]$Dossier)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'lecteur-mpv.ps1')
if (-not $Dossier) { $Dossier = Join-Path (Split-Path -Parent $PSScriptRoot) 'vendor\mpv' }
$pose = Join-Path $Dossier $NomMpv

# Sans ses licences, elle se reprend, si l'on sait où : elle ne se publie pas sans elles.
$complete = (Test-Path -LiteralPath (Join-Path $Dossier $TextesMpv)) -or -not ($Depuis -or $ReleaseMpv)
if ($complete -and (Test-Empreinte $pose $EmpreinteMpv)) {
    Write-Host "$pose est déjà là."
    return
}
if ($Depuis) {
    $ici = Find-LecteurMpv $Depuis
    if (-not $ici) { throw "$Depuis n'a pas la DLL de Récif ($NomMpv)" }
    $null = Copy-LecteurMpv $ici $Dossier -Remplacer
    Write-Host "$pose copié depuis $ici."
    return
}

if (-not $ReleaseMpv) { throw "$NomMpv manque, et n'est pas encore publiée : .\scripts\mpv.ps1 -Depuis <dossier où elle a été compilée>" }
$recu = Join-Path ([IO.Path]::GetTempPath()) "recif-mpv-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory $recu | Out-Null
try {
    $ProgressPreference = 'SilentlyContinue'
    foreach ($nom in $TextesMpv, $NomMpv) {
        Write-Host "Téléchargement de $ReleaseMpv/$nom…"
        Invoke-WebRequest -Uri "$ReleaseMpv/$nom" -OutFile (Join-Path $recu $nom)
    }
    $null = Copy-LecteurMpv (Join-Path $recu $NomMpv) $Dossier -Remplacer
    Write-Host "$pose posé depuis la Release."
} finally {
    Remove-Item -LiteralPath $recu -Recurse -Force -ErrorAction SilentlyContinue
}
