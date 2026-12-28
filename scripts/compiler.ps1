# Compile les trois programmes tels qu'ils se publient, dans target\publie : recif.exe, recif-porte.exe, recif_menu.dll.
# Les chemins de ce PC, que le compilateur écrit dans chaque message d'erreur, y sont remplacés (R3081). Rien n'arrive
# dans target\publie avant que controler.ps1 ait tout accepté, et un échec n'y laisse aucun programme, même d'avant.
#   .\scripts\compiler.ps1 [-Publiee] [-Carte] [-Sortie <dossier> [-Options '--features=recif/femtovg']]
# `-Publiee` les compile pour une Release (RECIF_PUBLIE) : ils croient les vraies clés, et cherchent sur GitHub. L'arbre
# doit être propre. Sans elle, une variable RECIF_PUBLIE déjà posée ne compte pas. recif.exe dit son commit dans ses ressources.
# `-Carte` écrit aussi la carte de l'éditeur de liens de recif.exe (recif.map), que lit outils\carte.py.
# `-Options` va à cargo, pour une variante à comparer : jamais dans target\publie.
#Requires -Version 7
param([switch]$Publiee, [switch]$Carte, [string[]]$Options = @(), [string]$Sortie)

$ErrorActionPreference = 'Stop'
$Depot = Split-Path -Parent $PSScriptRoot
$publie = Join-Path $Depot 'target\publie'
$Sortie = $Sortie ? [IO.Path]::GetFullPath($Sortie, $Depot).TrimEnd('\') : $publie
$programmes = 'recif.exe', 'recif-porte.exe', 'recif_menu.dll'

# Ce que ce script pose dans `$Sortie`, et rien d'autre.
function Clear-Sortie {
    foreach ($nom in $programmes + 'recif.map') {
        Remove-Item -LiteralPath (Join-Path $Sortie $nom) -Force -ErrorAction Ignore
        if (Test-Path -LiteralPath (Join-Path $Sortie $nom)) { throw "$nom est tenu : le fermer d'abord" }
    }
}
# Avant tout refus : lui non plus ne laisse pas les programmes d'avant.
New-Item -ItemType Directory -Force $Sortie | Out-Null
Clear-Sortie
if ($Options -and $Sortie -ieq $publie) { throw 'une variante se compile dans un autre dossier : donner -Sortie' }
if ($Publiee -and ($Options -or $Sortie -ine $publie)) { throw 'une version à publier n''a ni variante ni autre dossier' }

. (Join-Path $PSScriptRoot 'publication.ps1')
$leCommit = try { Get-CommitPropre $Depot } catch { if ($Publiee) { throw } }

# Seul le profil release sert à cette compilation. La CI règle aussi dev et test pour les vérifications.
. (Join-Path $PSScriptRoot 'dossiers-de-compilation.ps1')
$profils = @(Get-ChildItem env: | Where-Object Name -Like 'CARGO_PROFILE_RELEASE_*' | ForEach-Object Name)
$lieux = @(for ($d = $Depot; $d; $d = Split-Path -Parent $d) { Join-Path $d '.cargo' }) + $DossierCargo
$profils += $lieux | Select-Object -Unique | ForEach-Object { "$_\config.toml", "$_\config" } | Where-Object {
    (Test-Path -LiteralPath $_ -PathType Leaf) -and
    "$(Get-Content -LiteralPath $_ -Raw)" -match '(?m)^\s*\[?\s*["'']?profile["'']?\s*(\]|\.\s*["'']?release\b)'
} | ForEach-Object { "le profil de $_" }
if ($profils) { throw "$($profils -join ', ') : à enlever d'abord" }

New-Item -ItemType Directory -Force $DossierCible | Out-Null
# À côté : le contrôle fini, chaque programme n'a plus qu'à changer de nom.
$attente = Join-Path $Sortie "en-attente-$PID"

$avant = $env:CARGO_ENCODED_RUSTFLAGS
$publieAvant = $env:RECIF_PUBLIE
$reussi = $false
Push-Location -LiteralPath $Depot
try {
    # Le dossier des paquets n'existe qu'une fois l'un d'eux arrivé : sur une machine neuve, il manquerait plus bas.
    & cargo fetch --locked
    if ($LASTEXITCODE) { throw 'les paquets ne sont pas tous là' }
    $commit = ((& rustc -vV) -match '^commit-hash: ')[0] -replace '^commit-hash: '
    $racine = & rustc --print sysroot
    if ($LASTEXITCODE -or -not $commit) { throw 'rustc ne répond pas' }

    # Du plus large au plus précis : le dernier qui convient l'emporte. Le compilateur dit déjà /rustc/<commit> de sa
    # bibliothèque quand ses sources ne sont pas installées.
    $remplacements = [ordered]@{ $env:USERPROFILE = 'compte'; $DossierRustup = 'rustup'; $DossierCargo = 'cargo' }
    foreach ($source in Get-ChildItem (Join-Path $DossierCargo 'registry\src') -Directory -ErrorAction Ignore) {
        $remplacements[$source.FullName] = 'paquets'
    }
    $remplacements[(Join-Path $racine 'lib\rustlib\src\rust')] = "/rustc/$commit"
    $remplacements[$Depot] = 'recif'
    $remplacements[$DossierCible] = 'target'

    # Cette variable passe devant toutes les autres et devant tout fichier : les options d'une publication sont celles-ci,
    # et elles seules. Un `target-cpu=native` de la personne qui compile n'y entre pas.
    $drapeaux = @('-C', 'target-feature=+crt-static') + @($remplacements.Keys | ForEach-Object {
            '--remap-path-prefix'
            "$_=$($remplacements[$_])"
        })
    $env:CARGO_ENCODED_RUSTFLAGS = $drapeaux -join [char]0x1f

    # Les trois ensemble : séparés, leurs paquets communs se compileraient deux fois, avec d'autres fonctions.
    $laCarte = Join-Path $DossierCible 'recif.map'
    $env:RECIF_CARTE = $Carte ? $laCarte : $null
    $env:RECIF_COMMIT = $leCommit
    $env:RECIF_PUBLIE = $Publiee ? '1' : $null
    $dits = & cargo build --release --locked -j 1 --message-format json-render-diagnostics -p recif -p recif-porte -p recif-menu @Options
    if ($LASTEXITCODE) { throw 'compilation échouée' }

    # Les fichiers que cargo dit avoir faits : jamais ceux d'une autre compilation.
    $faits = $dits | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object reason -EQ 'compiler-artifact' | ForEach-Object filenames
    New-Item -ItemType Directory $attente | Out-Null
    foreach ($nom in $programmes) {
        $fait = @($faits | Where-Object { (Split-Path -Leaf $_) -eq $nom })
        if ($fait.Count -ne 1) { throw "cargo dit avoir fait $($fait.Count) $nom" }
        Copy-Item -LiteralPath $fait[0] -Destination $attente
    }
    & (Join-Path $PSScriptRoot 'controler.ps1') -Dossier $attente -Variante:($Sortie -ine $publie)
    if ($LASTEXITCODE) { throw 'contrôle refusé : rien à publier' }
    if ($Publiee -and (Get-CommitPropre $Depot) -ne $leCommit) { throw 'le commit a changé pendant la compilation' }
    foreach ($nom in $programmes) { Move-Item -LiteralPath (Join-Path $attente $nom) -Destination $Sortie }
    if ($Carte) { Copy-Item -LiteralPath $laCarte -Destination $Sortie }
    $reussi = $true
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $avant
    $env:RECIF_CARTE = $null
    $env:RECIF_COMMIT = $null
    $env:RECIF_PUBLIE = $publieAvant
    Pop-Location
    if (Test-Path -LiteralPath $attente) { Remove-Item -LiteralPath $attente -Recurse -Force }
    if (-not $reussi) { Clear-Sortie }
}
$programmes | ForEach-Object { '{0,-16} {1,12:N0} octets' -f $_, (Get-Item -LiteralPath (Join-Path $Sortie $_)).Length }
