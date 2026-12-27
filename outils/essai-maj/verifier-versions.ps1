# Uniquement les fichiers qui nomment le paquet de l'exe changent, jamais ceux d'un autre paquet.
#Requires -Version 7.4
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/versions.ps1"

foreach ($fin in "`n", "`r`n") {
    $app = '[package]', 'name = "recif"', 'version.workspace = true', 'publish = false' -join $fin
    $tiers = '[[package]]', 'name = "autre"', 'version = "1.2.3"' -join $fin
    $verrou = $tiers, '[[package]]', 'name = "recif"', 'version = "1.2.3"', $tiers -join $fin
    $attendu = $tiers, '[[package]]', 'name = "recif"', 'version = "3.4.5"', $tiers -join $fin
    $nouveaux = Get-FichiersDeVersion $app $verrou '3.4.5'
    if ($nouveaux.Verrou -cne $attendu -or
        $nouveaux.App -cne $app.Replace('version.workspace = true', 'version = "3.4.5"')) {
        throw 'la version de recif seul doit changer sans toucher aux fins de ligne'
    }
    foreach ($invalide in $tiers, "$verrou$fin$verrou") {
        try {
            $null = Get-FichiersDeVersion $app $invalide '3.4.5'
        } catch {
            if ($_.Exception.Message -like 'Cargo.lock*') { continue }
            throw
        }
        throw 'une version absente ou ambiguë doit arrêter la compilation'
    }
}
Write-Host 'Le seul paquet recif change de version, en LF et CRLF.'
