# Deux vrais recif.exe de numéros distincts, sans toucher à l'arbre de travail.
#   .\outils\essai-maj\deux-versions.ps1 -Vers <dossier neuf> [-Revision <commit local>]
#   .\outils\essai-maj\repeter.ps1 -Avant <dossier>\0.2.0\recif.exe -Apres <dossier>\0.2.1\recif.exe
#Requires -Version 7.4
param([Parameter(Mandatory)][string]$Vers, [string]$Revision = 'HEAD')

$ErrorActionPreference = 'Stop'
if (Test-Path Env:RECIF_PUBLIE) { throw 'ces deux versions ne sont que pour les essais' }
. "$PSScriptRoot/versions.ps1"
$depot = (Get-Item -LiteralPath "$PSScriptRoot/../..").FullName
$commit = git -C $depot rev-parse --verify --end-of-options "${Revision}^{commit}"
if ($LASTEXITCODE) { throw 'Révision inconnue.' }
Write-Host "Compilation des deux versions au commit $commit."
$vers = (New-Item -ItemType Directory -Path $Vers).FullName
$temporaire = [IO.Directory]::CreateTempSubdirectory('recif-compilation-').FullName
$archive = Join-Path $temporaire 'code.zip'
$code = Join-Path $temporaire 'code'
$cible = $env:CARGO_TARGET_DIR ? [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR) : (Join-Path $depot 'target')
try {
    git -C $depot archive --output=$archive $commit -- ':!docs' ':!essais'
    if ($LASTEXITCODE) { throw 'git archive a échoué' }
    [IO.Compression.ZipFile]::ExtractToDirectory($archive, $code)
    $app = Join-Path $code 'app/Cargo.toml'
    $verrou = Join-Path $code 'Cargo.lock'
    $original = Get-Content -LiteralPath $app -Raw
    $paquets = Get-Content -LiteralPath $verrou -Raw
    Push-Location -LiteralPath $code
    try {
        foreach ($version in '0.2.0', '0.2.1') {
            $fichiers = Get-FichiersDeVersion $original $paquets $version
            Set-Content -LiteralPath $app -Value $fichiers.App -NoNewline
            Set-Content -LiteralPath $verrou -Value $fichiers.Verrou -NoNewline
            cargo build --locked -j 1 -p recif --bin recif --target-dir $cible
            if ($LASTEXITCODE) { throw "la version $version ne se compile pas" }
            $exe = Get-Item -LiteralPath (Join-Path $cible 'debug/recif.exe')
            if ($exe.VersionInfo.ProductVersion -ne $version) { throw 'le programme compilé ne porte pas la version voulue' }
            $destination = New-Item -ItemType Directory -Path (Join-Path $vers $version)
            Copy-Item -LiteralPath $exe.FullName -Destination $destination.FullName
        }
    } finally { Pop-Location }
} finally {
    if ([IO.Path]::GetDirectoryName($temporaire) -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -and
        (Split-Path -Leaf $temporaire) -like 'recif-compilation-*') {
        Remove-Item -LiteralPath $temporaire -Recurse -Force
    }
}
