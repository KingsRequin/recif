# Cherche des défauts par les essais par règles (modules `regles`), avec une graine neuve : la suite
# ordinaire (`just verifier`) tire toujours les mêmes suites de gestes, celle-ci en tire d'autres, et plus.
# Un défaut trouvé se corrige, et son exemple réduit devient un essai ordinaire.
#   .\scripts\chercher.ps1                       graine au hasard, 20 fois plus de tirages
#   .\scripts\chercher.ps1 -Fois 100             cinq fois plus long
#   .\scripts\chercher.ps1 -Graine 123456        rejoue une recherche
param(
  [ValidateRange(1, 100000)][int]$Fois = 20,
  [long]$Graine = 0
)

$ErrorActionPreference = 'Stop'
if ($Graine -le 0) { $Graine = Get-Random -Minimum 1 -Maximum ([int]::MaxValue) }
$avant = $env:RECIF_REGLES_GRAINE, $env:RECIF_REGLES_FOIS

Push-Location (Split-Path -Parent $PSScriptRoot)
try {
  $env:RECIF_REGLES_GRAINE = $Graine
  $env:RECIF_REGLES_FOIS = $Fois
  Write-Host "Graine $Graine, $Fois fois plus de tirages"
  & cargo test --workspace -j 1 --lib --bins --no-fail-fast -- regles::
  if ($LASTEXITCODE) {
    throw "échec ; pour rejouer : .\scripts\chercher.ps1 -Graine $Graine -Fois $Fois"
  }
} finally {
  $env:RECIF_REGLES_GRAINE, $env:RECIF_REGLES_FOIS = $avant
  Pop-Location
}
