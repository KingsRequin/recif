param([Parameter(Mandatory)][string]$Etiquette)
$ErrorActionPreference = 'Stop'
$depot = Split-Path -Parent $PSScriptRoot
$etat = cargo metadata --format-version 1 --no-deps --locked --manifest-path "$depot/Cargo.toml"
if ($LASTEXITCODE) { throw 'Cargo ne peut pas lire la version' }
$appli = @(($etat | ConvertFrom-Json).packages | Where-Object name -CEQ 'recif')
if ($appli.Count -ne 1) { throw 'Paquet recif introuvable' }
if ($Etiquette -cnotmatch '^v\d+\.\d+\.\d+\z' -or $Etiquette -cne "v$($appli[0].version)") {
    throw 'Étiquette refusée, elle doit être la version exacte de Récif précédée de v'
}
