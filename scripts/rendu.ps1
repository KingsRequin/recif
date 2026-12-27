# Rendu hors écran des scénarios de outils\rendus (voir CLAUDE.md, « Rendu hors écran ») :
# compile Récif (debug, -j 1), puis rend chaque scénario à l'échelle 1,0 et 1,5 dans
# target\rendus\<nom>-100.png et <nom>-150.png (<nom>-clair-… en thème clair). Si un rendu
# échoue, la fin de %APPDATA%\Recif\recif-rendu.log s'affiche. L'exe de debug est une appli
# console : PowerShell attend sa fin et lit son code de sortie.
#   .\scripts\rendu.ps1 -Noms simple [-Theme clair]
#   .\scripts\rendu.ps1 -Tout     (chaque scénario en sombre, puis en clair ceux de $clairs)
param(
  [string[]] $Noms = @(),
  [ValidateSet('sombre', 'clair')] [string] $Theme = 'sombre',
  [switch] $Tout
)

$ErrorActionPreference = 'Stop'
$racine = Split-Path -Parent $PSScriptRoot
$scenarios = Join-Path $racine 'outils\rendus'
$sortie = Join-Path $racine 'target\rendus'
$clairs = 'simple', 'menu-fichier', 'renommer-erreur', 'suppression', 'apercu-code', 'apercu-son', 'apercu-grand', 'apercu-video',
  'double', 'double-second-actif', 'double-empile', 'double-comparer', 'double-comparer-profond',
  'onglet-glisse', 'rail', 'compacte', 'miniatures', 'groupes-type', 'menu-options', 'reglages', 'reglages-refus', 'menu-dossier',
  'reglages-general', 'reglages-disques', 'reglages-raccourcis', 'reglages-attente', 'reglages-saisie', 'reglages-conflit',
  'reglages-raccourcis-pris', 'reglages-liste', 'reglages-focus', 'reglages-avis', 'reglages-barre', 'reglages-barre-retire', 'a-propos', 'a-propos-prete', 'a-propos-retenue', 'licences', 'maj-prete', 'maj-retenue',
  'menu-favori', 'favori-renommer', 'rectangle-miniatures', 'a-plat', 'jeux', 'page', 'page-creer', 'recents', 'recherche-partout',
  'filtre-tape', 'etiquettes-miniatures', 'extraction-avis', 'extraction-progression', 'extraction-mot-faux', 'lot-refus', 'doublons',
  'apercu-3d', 'apercu-pdf', 'apercu-image', 'docker', 'docker-menu', 'menu-plus', 'menu-pages', 'menu-son', 'recents-rail',
  'touches-longues-pont'

$rendus = [System.Collections.Generic.List[object]]::new()
if ($Tout) {
  foreach ($fichier in Get-ChildItem (Join-Path $scenarios '*.toml') | Sort-Object Name) {
    $rendus.Add([pscustomobject]@{ Nom = $fichier.BaseName; Theme = 'sombre' })
  }
  foreach ($nom in $clairs) {
    $rendus.Add([pscustomobject]@{ Nom = $nom; Theme = 'clair' })
  }
} elseif ($Noms) {
  foreach ($nom in $Noms) { $rendus.Add([pscustomobject]@{ Nom = $nom; Theme = $Theme }) }
} else {
  throw 'Un nom de scénario (outils\rendus\<nom>.toml), ou -Tout'
}
foreach ($rendu in $rendus) {
  $scenario = Join-Path $scenarios "$($rendu.Nom).toml"
  if (-not (Test-Path $scenario)) { throw "Scénario introuvable : $scenario" }
}

Push-Location $racine
try {
  Write-Host 'cargo build -p recif -j 1'
  & cargo build -p recif -j 1
  if ($LASTEXITCODE) { throw 'échec : cargo build -p recif -j 1' }
} finally { Pop-Location }

# La cible de Cargo peut être ailleurs. Ne jamais rendre avec un ancien exe resté dans target.
. (Join-Path $PSScriptRoot 'dossiers-de-compilation.ps1')
$exe = Join-Path $DossierCible 'debug\recif.exe'
$journal = Join-Path $env:APPDATA 'Recif\recif-rendu.log'
New-Item -ItemType Directory -Force $sortie | Out-Null
$echecs = 0
foreach ($rendu in $rendus) {
  $scenario = Join-Path $scenarios "$($rendu.Nom).toml"
  $suffixe = if ($rendu.Theme -eq 'clair') { '-clair' } else { '' }
  foreach ($echelle in @{ Valeur = '1'; Pour = '100' }, @{ Valeur = '1.5'; Pour = '150' }) {
    $image = Join-Path $sortie "$($rendu.Nom)$suffixe-$($echelle.Pour).png"
    & $exe --rendu $scenario --sortie $image --echelle $echelle.Valeur --theme $rendu.Theme
    if ($LASTEXITCODE) {
      $echecs++
      Write-Host "Échec du rendu de $image ; fin de $journal :"
      if (Test-Path $journal) { Get-Content $journal -Tail 20 -Encoding UTF8 | Write-Host }
    } else {
      Write-Host $image
    }
  }
}
if ($echecs) { throw "$echecs rendu(s) en échec" }
