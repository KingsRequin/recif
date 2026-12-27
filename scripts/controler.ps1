# Dit si les trois programmes d'un dossier peuvent partir, tels qu'ils y sont : pour x64, sans bibliothèque de Visual C++
# (R3080), sans FemtoVG ni OpenGL (R3029), sans chemin de compilation (R3081). Sort 1 sinon.
#   .\scripts\controler.ps1 [-Dossier target\publie] [-Variante]
# `-Variante` : une compilation faite pour comparer, où FemtoVG est permis.
#Requires -Version 7
param([string]$Dossier, [switch]$Variante)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'programme.ps1')
if (-not $Dossier) { $Dossier = Join-Path $PSScriptRoot '..\target\publie' }

$fichiers = 'recif.exe', 'recif-porte.exe', 'recif_menu.dll' | ForEach-Object { Join-Path $Dossier $_ }
$fautes = foreach ($fichier in $fichiers) {
    $nom = Split-Path -Leaf $fichier
    $programme = Read-Programme $fichier
    if ($programme.Machine -ne 0x8664) { "$nom n'est pas pour x64" }
    # La lecture elle-même : tout programme demande kernel32.dll.
    if ($programme.Bibliotheques -notcontains 'kernel32.dll') { "$nom : ses imports ne se lisent pas" }
    # Les noms de Visual C++, que Windows n'a pas ; api-ms-win-crt et ucrtbase, qu'il a, partiraient avec +crt-static.
    $programme.Bibliotheques -match '^(msvc|vcruntime|ucrtbase|concrt|vcomp|api-ms-win-crt-)' |
        ForEach-Object { "$nom demande $_ : +crt-static manque" }
    if (-not $Variante -and $programme.Bibliotheques -contains 'opengl32.dll') { "$nom demande OpenGL : FemtoVG y est" }
}
$fautes | Write-Host
& (Join-Path $PSScriptRoot 'chemins.ps1') $fichiers
if ($LASTEXITCODE -or $fautes) { exit 1 }
exit 0
