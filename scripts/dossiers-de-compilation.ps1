# Commun à compiler.ps1 et chemins.ps1 (chargé par « . ») : les dossiers de ce PC que le compilateur écrirait.
#Requires -Version 7

$Depot = Split-Path -Parent $PSScriptRoot
$DossierCargo = $env:CARGO_HOME ? $env:CARGO_HOME : (Join-Path $env:USERPROFILE '.cargo')
$DossierRustup = $env:RUSTUP_HOME ? $env:RUSTUP_HOME : (Join-Path $env:USERPROFILE '.rustup')
# Cargo seul le sait : une variable ou un réglage de la personne peuvent le mettre ailleurs.
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Push-Location -LiteralPath $Depot
try {
    $DossierCible = (& cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
    if ($LASTEXITCODE -or -not $DossierCible) { throw 'cargo metadata ne répond pas' }
} finally { Pop-Location }
