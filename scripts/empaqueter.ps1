# Prépare tous les fichiers d'une Release dans target\dist, depuis un arbre propre :
#   - `<nom>.xz` et recif.json : ce que lit la mise à jour automatique (crates/recif-pose), pas encore signé ;
#   - Recif-Setup-<version>.exe : l'installeur (packaging\recif.iss) ;
#   - recif-<version>.zip, rangé comme une installation, et libmpv-<empreinte>.zip : pour qui préfère un dossier ;
#   - SHA256SUMS.
# Les programmes viennent de compiler.ps1 -Publiee, donc de ce commit et sous RECIF_PUBLIE. Le recif.exe fait ici relit tout, comme le
# fera celui de quelqu'un d'autre. Un refus ne laisse pas de target\dist, même d'avant.
#   .\scripts\empaqueter.ps1 [-Lecteur <dossier de la DLL>] [-Iscc <ISCC.exe>]
# La DLL et ses licences se prennent dans vendor\mpv (just mpv), ou dans `-Lecteur`. Son nom et sa Release : lecteur-mpv.ps1.
# Ce script lance aussi la compilation des trois programmes.
#
# Essai de l'installeur : `-Essai <numéro> -DossierEssai <dossier temporaire>` compile sans RECIF_PUBLIE, et fait un
# Recif-Essai-<version>.exe qui n'installe que dans ce dossier et sous HKCU\Software\Recif-Essais\<numéro>. publier.ps1 refuse
# ce qui en sort.
#Requires -Version 7
param([string]$Lecteur, [string]$Iscc, [uint32]$Essai, [string]$DossierEssai)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'lecteur-mpv.ps1')
. (Join-Path $PSScriptRoot 'publication.ps1')
$Depot = Split-Path -Parent $PSScriptRoot
$dist = Join-Path $Depot 'target\dist'
$attente = Join-Path $Depot "target\dist-en-attente-$PID"
$EnEssai = $PSBoundParameters.ContainsKey('Essai')
# Avant tout refus : lui non plus ne laisse pas la version d'avant.
if (Test-Path -LiteralPath $dist) { Remove-Item -LiteralPath $dist -Recurse -Force }

if ($EnEssai) {
    $temporaire = (Get-Item -LiteralPath ([IO.Path]::GetTempPath())).FullName.TrimEnd('\')
    $DossierEssai = $DossierEssai ? [IO.Path]::GetFullPath($DossierEssai) : ''
    if (-not $DossierEssai.StartsWith("$temporaire\", [StringComparison]::OrdinalIgnoreCase)) {
        throw '-Essai : donner -DossierEssai, dans le dossier temporaire'
    }
} else {
    if ($DossierEssai) { throw '-DossierEssai va avec -Essai' }
    Assert-LecteurPubliable
}
$commit = Get-CommitPropre $Depot
$avecVideo = $MpvNonPubliable -ne 'aucune'
if ($avecVideo) {
    $Lecteur = $Lecteur ? $Lecteur : (Join-Path $Depot 'vendor\mpv')
    $laDll = Find-LecteurMpv $Lecteur
    if (-not $laDll) { throw "$Lecteur n'a pas ${NomMpv} : just mpv, ou -Lecteur" }
    $lesTextes = Join-Path $Lecteur $TextesMpv
    if (-not (Test-Path -LiteralPath $lesTextes)) { throw "$TextesMpv manque à côté de la DLL : elle ne se publie pas sans ses licences" }
}
# Une installation à qui il manque des fichiers se trouve aussi : elle ne compile rien.
$Iscc = $Iscc ? $Iscc : @(
    @((Get-Command ISCC.exe -ErrorAction Ignore).Source
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe") |
        Where-Object { $_ -and (Test-Path -LiteralPath $_) -and (Test-Path -LiteralPath (Join-Path (Split-Path -Parent $_) 'SetupLdr.e32')) }
)[0]
if (-not $Iscc) { throw 'Inno Setup 6 manque, ou est incomplet : l''installer, ou donner -Iscc' }

& (Join-Path $PSScriptRoot 'compiler.ps1') -Publiee:(-not $EnEssai)
$publie = Join-Path $Depot 'target\publie'
$exe = Join-Path $publie 'recif.exe'
$version = [Diagnostics.FileVersionInfo]::GetVersionInfo($exe).ProductVersion
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'recif.exe ne dit pas sa version' }
if ($EnEssai) {
    if ((Get-Fabrication $exe).Publiee) { throw 'un essai ne prend pas un programme à publier' }
} else {
    Assert-ExePublie $exe $commit
    $latin = [Text.Encoding]::Latin1
    $licences = $latin.GetString([IO.File]::ReadAllBytes((Join-Path $Depot 'LICENCES-TIERCES.md')))
    if (-not $latin.GetString([IO.File]::ReadAllBytes($exe)).Contains($licences, [StringComparison]::Ordinal)) {
        throw 'recif.exe ne porte pas LICENCES-TIERCES.md : personne n''y lirait les licences de ce qu''il contient'
    }
}
if ($avecVideo -and (Get-LecteurDe $exe) -ne $NomMpv) { throw "recif.exe ne charge pas $NomMpv" }

try {
    # Rangé comme une installation : `recif.exe`, `compagnons\<version>`, et le lecteur à côté.
    $recif = Join-Path $attente 'pose\recif'
    $compagnons = Join-Path $recif "compagnons\$version"
    $video = Join-Path $attente 'pose\lecteur'
    $fini = Join-Path $attente 'dist'
    foreach ($dossier in $compagnons, $video, $fini) { New-Item -ItemType Directory -Force $dossier | Out-Null }
    Copy-Item -LiteralPath $exe -Destination $recif
    # Les noms de recif_lien::paquets::COMPAGNONS.
    'recif-porte.exe', 'recif_menu.dll' | ForEach-Object { Copy-Item -LiteralPath (Join-Path $publie $_) -Destination $compagnons }
    'AppxManifest.xml', 'AppxManifest-Codex.xml', 'recif.png' | ForEach-Object {
        Copy-Item -LiteralPath (Join-Path $Depot "packaging\$_") -Destination $compagnons
    }
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'rendre-windows.ps1') -Destination $compagnons
    if ($avecVideo) {
        Copy-Item -LiteralPath $laDll -Destination (Join-Path $video $NomMpv)
        Copy-Item -LiteralPath $lesTextes -Destination $video
    }

    $poses = @(Get-ChildItem -LiteralPath $recif, $video -Recurse -File | ForEach-Object FullName)
    & python -I (Join-Path $Depot 'outils\manifeste.py') $fini $version @poses
    if ($LASTEXITCODE) { throw 'le manifeste ne s''est pas écrit' }

    $mots = @("/DVersion=$version", "/DPose=$(Join-Path $attente 'pose')", "/O$fini", '/Qp')
    if ($EnEssai) { $mots += "/DEssai=$Essai", "/DDossierEssai=$DossierEssai" }
    & $Iscc @mots (Join-Path $Depot 'packaging\recif.iss')
    if ($LASTEXITCODE) { throw 'l''installeur ne s''est pas compilé' }

    # Après l'installeur : elles ne vont que dans l'archive, recif.exe les a en lui.
    'LICENSE', 'LICENCES-TIERCES.md' | ForEach-Object { Copy-Item -LiteralPath (Join-Path $Depot $_) -Destination $recif }
    [IO.Compression.ZipFile]::CreateFromDirectory($recif, (Join-Path $fini "recif-$version.zip"))
    if ($avecVideo) { [IO.Compression.ZipFile]::CreateFromDirectory($video, (Join-Path $fini ($NomMpv -replace '\.dll$', '.zip'))) }
    Write-Sommes $fini

    if (Test-Release (Join-Path $recif 'recif.exe') $fini $version) { throw 'cette version est déjà signée' }
    if ((Get-CommitPropre $Depot) -ne $commit) { throw 'le commit a changé pendant la préparation' }
    Move-Item -LiteralPath $fini -Destination $dist
} finally {
    if (Test-Path -LiteralPath $attente) { Remove-Item -LiteralPath $attente -Recurse -Force }
}
Get-ChildItem -LiteralPath $dist | ForEach-Object { '{0,-44} {1,12:N0} octets' -f $_.Name, $_.Length }
Write-Host "Récif $version ($commit) est dans $dist$(if ($EnEssai) { ', pour un essai seulement' })."
