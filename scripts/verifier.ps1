# Vérification du projet avant de dire « terminé » : mise en forme (rustfmt), clippy
# (-D warnings) puis les tests de tout le workspace. Tout se compile par `-j 1` : la compilation de
# Slint est gourmande en mémoire. Une mise en forme refusée se corrige par `cargo fmt --all`.
#
# Les tests passent par cargo-nextest (https://nexte.st), qui mène ensemble ceux de tous les paquets ;
# `cargo test` fait les mêmes, un paquet après l'autre. Il ne lance pas les tests de la documentation :
# ils ont leur étape.
#
# D'abord, Slint doit dessiner par notre copie de softbuffer (R1106) : si sa version n'est plus celle qu'il
# demande, cargo l'ignore avec un simple avertissement.
#   .\scripts\verifier.ps1
param()

$ErrorActionPreference = 'Stop'
$steps = @(
  , @('fmt', '--all', '--check')
  , @('clippy', '--workspace', '--all-targets', '-j', '1', '--', '-D', 'warnings')
)
if (Get-Command cargo-nextest -ErrorAction Ignore) {
  $steps += , @('nextest', 'run', '--workspace', '--build-jobs', '1', '--no-fail-fast')
  $steps += , @('test', '--workspace', '-j', '1', '--doc')
} else {
  Write-Warning 'cargo-nextest manque (cargo binstall cargo-nextest) : les tests passent par cargo test, plus lent.'
  $steps += , @('test', '--workspace', '-j', '1')
}

Push-Location (Split-Path -Parent $PSScriptRoot)
try {
  # Deux versions de softbuffer : cargo refuse le nom, ambigu.
  $arbre = (cargo tree -i softbuffer --depth 1 --prefix none) -join "`n"
  if ($LASTEXITCODE -or $arbre -notmatch 'crates\\softbuffer' -or $arbre -notmatch 'i-slint-backend-winit') {
    throw "Slint ne dessine plus par crates/softbuffer : voir l'en-tête de son Cargo.toml"
  }
  foreach ($step in $steps) {
    Write-Host "cargo $step"
    & cargo @step
    if ($LASTEXITCODE) { throw "échec : cargo $step" }
  }
} finally { Pop-Location }
