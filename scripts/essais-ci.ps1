# Contrats entre les deux flux et publier.ps1. Aucun appel à GitHub.
$ErrorActionPreference = 'Stop'
$racine = Split-Path -Parent $PSScriptRoot
$flux = Join-Path $racine '.github/workflows'
$ci = Get-Content -LiteralPath "$flux/ci.yml" -Raw
$version = Get-Content -LiteralPath "$flux/release.yml" -Raw
$cache = Get-Content -LiteralPath "$racine/.github/actions/cargo-cache/action.yml" -Raw
foreach ($texte in $ci, $version, $cache) {
    foreach ($ligne in $texte -split "\n") {
        if ($ligne -match 'uses:\s+([^ ]+)' -and $Matches[1].Trim() -cnotmatch '^(\./\.github/[\w./-]+|actions/[\w-]+@[0-9a-f]{40})$') {
            throw "Action étrangère ou sans empreinte : $ligne"
        }
    }
    if ($texte -match 'pull_request_target|secrets\.') { throw 'Exécution privilégiée' }
}
if ($cache -notmatch '\.cargo/\*\*') { throw 'Le cache ignore les réglages de compilation' }
if ($ci -match ':\s*write' -or $ci -notmatch 'verifier\.ps1') { throw 'Vérification absente ou privilégiée' }
$parties = $version -split '(?m)^  brouillon:\s*$', 2
if ($parties.Count -ne 2 -or $parties[0] -match ':\s*write') { throw 'Droits avant le brouillon' }
foreach ($condition in 'needs: \[essais, pc-neuf\]', 'subject-path: dist/SHA256SUMS', 'gh release create .*--draft .*--verify-tag') {
    if ($parties[1] -notmatch $condition) { throw "Brouillon sans $condition" }
}
& "$PSScriptRoot/etiquette.ps1" -Etiquette "v$((Get-Content -LiteralPath "$racine/Cargo.toml" | Select-String '^version = "([^"]+)"$').Matches.Groups[1].Value)"
foreach ($mauvaise in 'v0.0.0-mal', 'v999.999.999', 'v1x2x3') {
    try { & "$PSScriptRoot/etiquette.ps1" -Etiquette $mauvaise }
    catch { if ($_.Exception.Message -like 'Étiquette refusée*') { continue }; throw }
    throw "Étiquette acceptée : $mauvaise"
}
Write-Host 'Contrats de publication vérifiés.'
& "$racine/outils/essai-maj/verifier-versions.ps1"
& "$racine/outils/essai-maj/verifier-attente.ps1"
