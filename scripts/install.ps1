# Installe (ou met à jour) Récif pour l'utilisateur courant, sans droits administrateur :
#   - compile en release (sauf avec -NoBuild) ;
#   - copie la DLL du lecteur vidéo (vendor\mpv, posée par `just mpv`) dans %LOCALAPPDATA%\Programs\Recif si elle y
#     manque : sans elle, Récif s'installe et marche, la vidéo exceptée (R274) ; Récif enlève lui-même celles dont aucune version ne se sert plus ;
#   - confie l'échange à l'exe compilé (`recif.exe --poser`, comme la mise à jour automatique, R3004) : il garde la version d'avant à
#     côté (recif.exe.precedent), arrête proprement l'instance qui tourne, prend la place d'un coup et relance Récif en fond. Si la
#     nouvelle version ne tient pas, celle d'avant revient, avec son état, et le script finit en erreur (R505, R509) ;
#   - lui donne ses compagnons (la porte, la DLL du menu, les manifestes, le secours), dans compagnons\<version> ;
#   - lance `recif.exe --installer`, qui règle Windows (crates/recif-lien/src/installation.rs) : le menu Démarrer, le départ avec la session, la
#     porte et le clic droit. Un échec se dit sans arrêter l'installation. `-Precedente` n'y touche pas.
# `-Precedente` remet la version d'avant à la demande, sans rien compiler.
# Une instance qui ne peut pas s'arrêter (figée pendant une opération) n'est jamais tuée : le
# script s'arrête en erreur, rien n'est changé. `-Forcer` l'arrête de force (R134).
# L'interrupteur « Ouvrir les dossiers de Windows dans Récif » reste comme il est ; `-Precedente` l'éteint, Récif arrêté, si la version
# d'avant ne comprend pas la porte. Pendant l'installation, la porte donne les dossiers à l'Explorateur (versions.ps1).
# Désinstaller : scripts\uninstall.ps1
# PowerShell 7 (pwsh) : `just installer` passe par lui.
#   .\scripts\install.ps1 [-NoBuild] [-Forcer] [-SansLien]
#   .\scripts\install.ps1 -Precedente [-Forcer] [-SansLien]
# `-SansLien` ne touche ni au clic droit de Windows, ni à son paquet, ni à l'interrupteur, ni à la porte : ce qui y est
# reste comme il est. Win+E, lui, s'ouvre quand même dans Récif : il n'écrit rien dans Windows, et ne dépend que de son
# réglage, allumé au départ.
# Après `-Precedente`, les entrées des assistants restent au clic droit. Une version d'avant la page de réglages ne sait pas
# les éteindre : scripts\rendre-windows.ps1 les enlève.
# Essai du script : `-Dossier <chemin>` installe là, sans toucher au menu Démarrer, au démarrage de la
# session ni au clic droit de Windows. Récif y tourne sous un autre nom d'instance (RECIF_INSTANCE), exigé : il a son état
# (etat-<nom>.json) et son journal (recif-instance-<nom>.log), et l'installé n'en sait rien (R726).
#Requires -Version 7
param([switch]$NoBuild, [switch]$Forcer, [switch]$Precedente, [switch]$SansLien, [string]$Dossier)

$ErrorActionPreference = 'Stop'
# Les chemins se donnent par -LiteralPath : un [ ou un ] (d'un nom d'utilisateur, par exemple)
# serait sinon lu comme un joker.
. (Join-Path $PSScriptRoot 'copies.ps1')
. (Join-Path $PSScriptRoot 'lecteur-mpv.ps1')
. (Join-Path $PSScriptRoot 'versions.ps1')
$repo = Split-Path -Parent $PSScriptRoot
$dest = Join-Path $env:LOCALAPPDATA 'Programs\Recif'
if ($Dossier) {
    if ($env:RECIF_INSTANCE -in $null, '', 'recif') { throw '-Dossier : donner un autre nom à l''instance par RECIF_INSTANCE' }
    $dest = [IO.Path]::GetFullPath($Dossier)
}
$installed = Join-Path $dest 'recif.exe'
# Une installation d'essai n'a pas de porte.
$porte = if (-not $Dossier) { Join-Path $env:LOCALAPPDATA 'Recif\porte' }

# `-Forcer` seul arrête Récif d'ici : sans lui, c'est le veilleur, une fois tout copié et vérifié.
function Stop-DeForce([string]$Exe, [string[]]$Autres = @()) {
    if (-not $Forcer) { return }
    Stop-InstanceRecif $Exe -Forcer
    Stop-CopiesRecif -Dossier $dest -Autres $Autres -Forcer
}

if ($Precedente) {
    if (-not (Test-Path -LiteralPath "$installed$Precedent")) { throw "Aucune version d'avant dans $dest" }
    if (-not (Test-SaitPoser $installed)) { throw "Le Récif installé dans $dest ne sait pas remettre la version d'avant : installer d'abord celui-ci" }
    # Le veilleur ne peut pas être le programme qu'il remplace.
    $veilleur = Join-Path ([IO.Path]::GetTempPath()) "recif-retour-$PID.exe"
    try {
        if ($porte) { Set-MarqueInstallation $porte }
        Copy-Item -LiteralPath $installed -Destination $veilleur -Force
        Stop-DeForce $installed
        # Récif arrêté, avant l'échange : refusés, l'arrêt ou le retour des clés laissent la version qui connaît la porte.
        if ($porte -and -not $SansLien -and -not (Test-ConnaitLaPorte "$installed$Precedent")) {
            if (-not $Forcer) { Stop-InstanceRecif $installed }
            Invoke-Rendre (Join-Path $porte 'recif-porte.exe')
            Write-Host '« Ouvrir les dossiers de Windows dans Récif » est éteint : la version d''avant ne connaît pas la porte.'
        }
        if (-not (Invoke-Veilleur $veilleur '--dans', $dest, '--retour')) {
            throw "La version d'avant n'est pas revenue (raison ci-dessus)"
        }
    } finally {
        Resume-Recif $installed
        if ($porte) { Remove-MarqueInstallation $porte }
        Remove-Item -LiteralPath $veilleur -Force -ErrorAction SilentlyContinue
    }
    Write-Host "La version d'avant de Récif est remise dans $dest et lancée en fond."
    return
}

Push-Location -LiteralPath $repo
try {
    $target = (& cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
    if (-not $NoBuild) {
        Write-Host 'Compilation…'
        & cargo build --release -j 1 -p recif -p recif-porte -p recif-menu
        if ($LASTEXITCODE) { throw 'compilation échouée' }
    }
} finally { Pop-Location }
$built = Join-Path $target 'release\recif.exe'
# Les noms de recif_lien::paquets::COMPAGNONS.
$compagnons = @(
    'recif-porte.exe', 'recif_menu.dll' | ForEach-Object { Join-Path $target "release\$_" }
    'AppxManifest.xml', 'AppxManifest-Codex.xml', 'recif.png' | ForEach-Object { Join-Path $repo "packaging\$_" }
    Join-Path $PSScriptRoot 'rendre-windows.ps1'
)
foreach ($fichier in @($built) + $compagnons) {
    if (-not (Test-Path -LiteralPath $fichier)) { throw "$fichier introuvable : compiler d'abord (sans -NoBuild)" }
}
if ((Get-LecteurDe $built) -ne $NomMpv) { throw "$built ne charge pas $NomMpv : le recompiler (sans -NoBuild)" }

try {
    if ($porte) { Set-MarqueInstallation $porte }

    # Le lecteur vidéo : son échec ne retire rien à Récif.
    # La DLL du dépôt ; à défaut la même, déjà installée sous un autre nom.
    $mpv = Find-LecteurMpv (Join-Path $repo 'vendor\mpv'), $dest
    if ($mpv) {
        try {
            if (Copy-LecteurMpv $mpv $dest) { Write-Host "Lecteur vidéo copié ($NomMpv)." }
        } catch {
            Write-Warning "Lecteur vidéo non copié : $_"
        }
    } elseif (-not (Test-Path -LiteralPath (Join-Path $dest $NomMpv))) {
        Write-Warning "Lecteur vidéo absent ($NomMpv) : les vidéos ne se liront pas. Le poser par « just mpv »."
    }

    # Une opération en cours (copie, déplacement) se finit d'abord : l'échange l'attend (R126). Refusé, il laisse Récif intact
    # et toujours lancé (R134).
    try {
        Stop-DeForce $(if (Test-Path -LiteralPath $installed) { $installed } else { $built }) @($built)
        if (-not (Invoke-Veilleur $built (@('--dans', $dest, '--fichiers', $built) + $compagnons))) {
            throw 'La nouvelle version n''est pas installée (raison ci-dessus) : voir aussi %APPDATA%\Recif\recif-pose.log'
        }
    } finally { Resume-Recif $installed }

    # Récif installé règle Windows lui-même : son échec ne lui retire rien.
    if (-not $Dossier) {
        $demande = @('--installer'; if ($SansLien) { '--sans-lien' })
        if ((Start-Process -FilePath $installed -ArgumentList $demande -Wait -PassThru).ExitCode) {
            Write-Warning 'Le menu Démarrer, le départ avec la session ou le lien avec Windows ne s''est pas installé en entier : voir %APPDATA%\Recif\recif-installation.log'
        }
    }
} finally { if ($porte) { Remove-MarqueInstallation $porte } }
Write-Host "Récif installé dans $dest et lancé en fond."
if (Test-Path -LiteralPath "$installed$Precedent") {
    Write-Host 'Pour revenir à la version d''avant : .\scripts\install.ps1 -Precedente'
}
