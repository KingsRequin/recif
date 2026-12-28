# L'installation complète ne se fait que sur la machine jetable de GitHub.
#Requires -Version 7
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:RUNNER_OS -ne 'Windows' -or $env:GITHUB_REF_TYPE -ne 'tag' -or $env:GITHUB_EVENT_NAME -ne 'push') {
    throw 'Essai réservé à une machine Windows jetable de GitHub'
}

function Invoke-Programme([string]$Fichier, [string[]]$Mots) {
    $debut = [Diagnostics.ProcessStartInfo]::new($Fichier)
    foreach ($mot in $Mots) { $debut.ArgumentList.Add($mot) }
    $processus = [Diagnostics.Process]::Start($debut)
    try {
        if (-not $processus.WaitForExit(180000)) { throw "$Fichier ne répond plus" }
        if ($processus.ExitCode) { throw "$Fichier a échoué ($($processus.ExitCode))" }
    } finally { $processus.Dispose() }
}

$depot = Split-Path -Parent $PSScriptRoot
. "$PSScriptRoot/publication.ps1"
$dist = "$depot\target\dist"
Assert-Sommes $dist
$version = $env:GITHUB_REF_NAME.Substring(1)
$dossier = "$env:LOCALAPPDATA\Programs\Recif"
$exe = "$dossier\recif.exe"
$porte = "$env:LOCALAPPDATA\Recif\porte"
$raccourci = Join-Path ([Environment]::GetFolderPath('Programs')) 'Récif.lnk'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$inscription = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6F0B7C52-93C4-4E0B-8B7E-2B1C5D9E4A17}_is1'
function Get-Demarrage {
    if (Test-Path -LiteralPath $run) { (Get-Item -LiteralPath $run).GetValue('Recif') }
}
function Assert-Desinstalle {
    foreach ($chemin in $dossier, $porte, $raccourci, $inscription, "$env:APPDATA\Recif") {
        if (Test-Path -LiteralPath $chemin) { throw "Présent hors installation : $chemin" }
    }
    if ($null -ne (Get-Demarrage)) { throw 'Démarrage encore inscrit' }
}
Assert-Desinstalle
$versions = "$env:RUNNER_TEMP\versions"
& "$depot/outils/essai-maj/deux-versions.ps1" -Vers $versions
$muet = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
Invoke-Programme "$dist\Recif-Setup-$version.exe" $muet
try {
    Assert-ExePublie $exe $env:GITHUB_SHA
    foreach ($chemin in "$porte\recif-porte.exe", $raccourci, $inscription) {
        if (-not (Test-Path -LiteralPath $chemin)) { throw "Installation incomplète : $chemin" }
    }
    if (-not "$(Get-Demarrage)".Contains($exe, [StringComparison]::OrdinalIgnoreCase)) { throw 'Démarrage absent' }
    $image = "$env:RUNNER_TEMP\pc-neuf.png"
    Invoke-Programme $exe @('--rendu', "$depot\outils\rendus\pc-neuf.toml", '--sortie', $image)
    if ((Get-Item -LiteralPath $image).Length -eq 0) { throw 'Rendu vide' }
    # L'instance d'essai a ses propres dossiers. L'installeur et son inscription restent en place.
    & "$depot/outils/essai-maj/repeter.ps1" -Avant "$versions\0.2.0\recif.exe" -Apres "$versions\0.2.1\recif.exe"
    Assert-ExePublie $exe $env:GITHUB_SHA
} finally {
    Invoke-Programme "$dossier\unins000.exe" ($muet + '/EFFACERREGLAGES')
    # Inno rend la main avant que son dernier processus efface unins000.exe et le dossier.
    # Laisser Windows finir sans rien retirer nous-mêmes, puis contrôler toutes les traces.
    $retrait = [Diagnostics.Stopwatch]::StartNew()
    while ((Test-Path -LiteralPath $dossier) -and $retrait.Elapsed.TotalSeconds -lt 30) {
        Start-Sleep -Milliseconds 100
    }
    Write-Host "Contrôle du retrait après $($retrait.ElapsedMilliseconds) ms."
    if (Test-Path -LiteralPath $dossier) { Get-ChildItem -LiteralPath $dossier -Force -Recurse }
    Assert-Desinstalle
}
