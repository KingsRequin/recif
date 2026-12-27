# Contrôle du banc sans lancer Récif ni attendre trente minutes.
#Requires -Version 7.4
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/attente.ps1"

function Assert-Refus([scriptblock]$Essai, [string]$Motif) {
    try { & $Essai }
    catch {
        if ($_.Exception.Message -like $Motif) { return }
        throw
    }
    throw "Le banc devait refuser : $Motif"
}

$debut = [datetime]::UtcNow
Assert-Refus { Assert-Delai $debut $debut.AddSeconds(1799.99) } '*tôt*'
Assert-Delai $debut $debut.AddMinutes(30)
Assert-Delai $debut $debut.AddMinutes(31)

$ancienne = '1.2.3'
$version = '1.2.4'
$qui = [pscustomobject]@{ numero = 42; ne = 123456 }
$preuve = [pscustomobject]@{
    version = $version; avant = $ancienne; locale = $false
    ouverte = $qui; chutes = 0; fenetre = 'Jamais'
}
Assert-EpreuveEnFond $preuve $qui
Assert-Refus { Assert-EpreuveEnFond $preuve @{ numero = 42; ne = 123457 } } '*processus*'
Assert-Refus { Assert-EpreuveEnFond $preuve $null } '*arrêt*'
$preuve.ouverte = $null
Assert-EpreuveEnFond $preuve $null
Assert-Refus { Assert-EpreuveEnFond $preuve $qui } '*processus*'
$preuve.chutes = 1
Assert-Refus { Assert-EpreuveEnFond $preuve $null } '*chute*'
$preuve.chutes = 0
$preuve.fenetre = 'Tenue'
Assert-Refus { Assert-EpreuveEnFond $preuve $null } '*fenêtre*'
$preuve.fenetre = 'Jamais'
$preuve.version = $ancienne
Assert-Refus { Assert-EpreuveEnFond $preuve $null } '*version*'
Write-Host 'Délai, processus, fenêtres et état après arrêt vérifiés.'
