# Désinstalle Récif : arrêt de l'instance, puis `recif.exe --desinstaller`, qui rend Windows comme il était (l'ouverture des
# dossiers d'abord, la porte en dernier ; crates/recif-lien/src/installation.rs), puis le dossier d'installation. Si Récif
# ne peut pas tout rendre, le script s'arrête en erreur et le dossier reste : le relancer finit.
# Sans `recif.exe` (effacé, mis en quarantaine), ou d'une version qui ne sait pas se désinstaller, le script rend Windows lui-même :
# la porte si elle est là, puis `rendre-windows.ps1`. Seule différence : une clé `Run` au nom de Récif, posée par un autre avant lui, ne revient pas.
# L'état et le journal (%APPDATA%\Recif) sont gardés ; le détail est dans recif-installation.log. Une instance qui ne peut
# pas s'arrêter (figée pendant une opération) n'est jamais tuée : rien n'est changé. `-Forcer` l'arrête de force (R134).
# PowerShell 7 (pwsh).
#   .\scripts\uninstall.ps1 [-Forcer]
# Essai du script : `-Essai <numéro>`, sous HKCU\Software\Recif-Essais\<numéro>, avec LOCALAPPDATA dans le dossier temporaire.
#Requires -Version 7
param([switch]$Forcer, [uint32]$Essai)

$ErrorActionPreference = 'Stop'
# Les chemins se donnent par -LiteralPath : un [ ou un ] (d'un nom d'utilisateur, par exemple)
# serait sinon lu comme un joker.
. (Join-Path $PSScriptRoot 'copies.ps1')
$EnEssai = $PSBoundParameters.ContainsKey('Essai')
if ($EnEssai) {
    $temporaire = (Get-Item -LiteralPath ([IO.Path]::GetTempPath())).FullName.TrimEnd('\')
    if (-not $env:LOCALAPPDATA.StartsWith("$temporaire\", [StringComparison]::OrdinalIgnoreCase)) {
        throw '-Essai : LOCALAPPDATA doit être dans le dossier temporaire'
    }
}
$dest = Join-Path $env:LOCALAPPDATA 'Programs\Recif'
$installed = Join-Path $dest 'recif.exe'
$aNous = Join-Path $env:LOCALAPPDATA 'Recif'

# Lance `$Exe` et attend sa fin, au plus `$Minutes` ; rend son code.
function Invoke-AvecLimite([string]$Exe, [string[]]$Arguments, [int]$Minutes) {
    $lance = Start-Process -FilePath $Exe -ArgumentList $Arguments -NoNewWindow -PassThru
    # Retenue tout de suite : sans elle, `ExitCode` peut rester vide.
    $null = $lance.Handle
    if (-not $lance.WaitForExit($Minutes * 60000)) {
        Stop-Process -Id $lance.Id -Force -ErrorAction SilentlyContinue
        throw "$(Split-Path -Leaf $Exe) ne finit pas en $Minutes minutes : Récif n'est pas désinstallé. Relancer ce script finira."
    }
    return $lance.ExitCode
}

# Rend Windows sans `recif.exe`. Coupé ou refusé n'importe où, un dossier s'ouvre encore, et le relancer finit.
function Undo-LienSansRecif {
    # Pas « $essai » : PowerShell le confondrait avec le paramètre.
    $ailleurs = if ($EnEssai) { '--essai', "$Essai" }
    # La porte sait remettre ce qu'un autre logiciel avait mis là ; ce qu'elle refuse, le secours le finit.
    $porte = Join-Path $aNous 'porte\recif-porte.exe'
    if (Test-Path -LiteralPath $porte) {
        foreach ($demande in '--rendre', '--retirer-codex', '--retirer-claude') {
            if (Invoke-AvecLimite $porte (@($demande) + $ailleurs) 2) { Write-Warning "La porte n'a pas pu tout rendre ($demande) : le secours prend la suite." }
        }
    }
    # Par Windows PowerShell : ses commandes des paquets y sont chez elles. Un chemin entre guillemets, il peut avoir une espace.
    $secours = @('-NoLogo', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$(Join-Path $PSScriptRoot 'rendre-windows.ps1')`"")
    if ($EnEssai) { $secours += '-Essai', "$Essai" }
    switch (Invoke-AvecLimite (Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe') $secours 10) {
        0 { }
        2 { throw 'Windows garde un paquet du clic droit (raison ci-dessus) : Récif n''est pas désinstallé, sa porte reste. Relancer ce script finira.' }
        default { throw 'Des clés de Windows n''ont pas pu être rendues (raison ci-dessus) : Récif n''est pas désinstallé, sa porte reste. Relancer ce script finira.' }
    }

    $racine = if ($EnEssai) { "HKCU:\Software\Recif-Essais\$Essai" } else { 'HKCU:\Software\Microsoft\Windows\CurrentVersion' }
    $run = Get-Item -LiteralPath "$racine\Run" -ErrorAction Ignore
    if ($run) {
        # La nôtre seulement ; celle d'un autre programme de ce nom reste.
        if ("$($run.GetValue('Recif'))" -match '\\recif\.exe("|\s|$)') { Remove-ItemProperty -LiteralPath $run.PSPath -Name 'Recif' }
        # Le témoin d'une clé que Récif a créée.
        if ($null -ne $run.GetValue('Recif.ClesCreees')) {
            Remove-ItemProperty -LiteralPath $run.PSPath -Name 'Recif.ClesCreees'
            $run = Get-Item -LiteralPath "$racine\Run"
            if (-not $run.ValueCount -and -not $run.SubKeyCount) { Remove-Item -LiteralPath $run.PSPath }
        }
    }
    Remove-ItemProperty -LiteralPath "$racine\Explorer\StartupApproved\Run" -Name 'Recif' -ErrorAction Ignore
    $programmes = if ($EnEssai) { Join-Path $env:LOCALAPPDATA 'menu' } else { [Environment]::GetFolderPath('Programs') }
    $raccourci = Join-Path $programmes 'Récif.lnk'
    if (Test-Path -LiteralPath $raccourci) { Remove-Item -LiteralPath $raccourci -Force }

    # Plus rien ne vise la porte : les fichiers, puis les choix en dernier, qui disent encore que le lien a été retiré.
    foreach ($nom in 'porte', 'paquet', 'paquet-codex', 'nuanceurs', 'maj', 'apercus', 'demarrage.json', 'rendre-windows.ps1') {
        Remove-Item -LiteralPath (Join-Path $aNous $nom) -Recurse -Force -ErrorAction SilentlyContinue
    }
    if ((Test-Path -LiteralPath $aNous) -and -not (Get-ChildItem -LiteralPath $aNous -Force)) { Remove-Item -LiteralPath $aNous }
    $mere = if ($EnEssai) { $racine } else { 'HKCU:\Software\Recif' }
    if (Test-Path -LiteralPath "$mere\Reglages") { Remove-Item -LiteralPath "$mere\Reglages" -Recurse }
    if (-not $EnEssai) {
        $cle = Get-Item -LiteralPath $mere -ErrorAction Ignore
        if ($cle -and -not $cle.ValueCount -and -not $cle.SubKeyCount) { Remove-Item -LiteralPath $mere }
    }
}

# Une opération en cours (copie, déplacement) se finit d'abord (R126). Une demande en échec arrête le script ici, Récif
# intact (R134).
if (Test-Path -LiteralPath $installed) { Stop-InstanceRecif $installed -Forcer:$Forcer }
# Puis la fin des processus des copies installées : l'exe installé et ses anciens encore tenus. Sans -Forcer, ceux qui
# restent sont laissés (leurs fichiers aussi, dit plus bas).
Stop-CopiesRecif -Dossier $dest -Forcer:$Forcer

if (Test-SeDesinstalle $installed) {
    # Plus que la limite que Récif se donne (app/src/lien/installation.rs).
    $code = Invoke-AvecLimite $installed '--desinstaller' 20
    if ($code) {
        $raison = if ($code -eq 2) { 'Windows, ou Récif, n''a pas répondu à temps' } else { 'Récif n''a pas pu tout rendre à Windows' }
        throw "$raison : voir %APPDATA%\Recif\recif-installation.log, puis relancer ce script. $dest est gardé."
    }
} else {
    Undo-LienSansRecif
}
Remove-Item -LiteralPath $dest -Recurse -Force -ErrorAction SilentlyContinue

# Les copies ouvertes depuis un serveur ou un téléphone : celles que Récif a laissées portent peut-être un travail à garder.
$copies = Join-Path $aNous 'ailleurs'
if (Test-Path -LiteralPath $copies) {
    Write-Warning "Des fichiers ouverts depuis un serveur ou un téléphone restent dans $copies : ils ont pu changer ici sans y être renvoyés. Reprendre ce qui compte avant de supprimer ce dossier."
}

# Un fichier encore tenu (antivirus, fenêtre ouverte sur le dossier, menu de l'Explorateur) reste : on le dit.
$restes = @(if (Test-Path -LiteralPath $dest) { $dest }; Get-ChildItem -LiteralPath $aNous -Force -ErrorAction Ignore |
    Where-Object FullName -NE $copies | ForEach-Object FullName)
if ($restes) {
    Write-Warning "Windows est rendu, mais des fichiers restent ($($restes -join ', ')) : fermer ce qui les utilise, puis les supprimer à la main."
} else {
    Write-Host 'Récif désinstallé. Son état et son journal sont gardés dans %APPDATA%\Recif ; les choix des assistants et de Win+E sont effacés.'
}
