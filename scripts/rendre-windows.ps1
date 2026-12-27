# Secours : rend à Windows tout ce que Récif y a pris, sans Récif ni sa porte : l'ouverture des dossiers, « Ouvrir dans
# Claude Code » et « Ouvrir dans Codex » du clic droit, et Win+E. À lancer si ouvrir un dossier ne fait plus rien : touche Windows, taper « powershell », Entrée, puis
#   powershell -ExecutionPolicy Bypass -File <ce fichier>
# Pour les dossiers, il ne retire que les commandes qui visent recif-porte.exe, puis les clés qu'elles laissent vides. Au clic
# droit, il ne supprime que nos deux clés et nos deux paquets. Il éteint aussi les trois réglages de Récif (les deux
# assistants et Win+E), s'il est installé ou s'il en a : ils se rallument dans sa page de réglages, une fois Récif
# réinstallé. Une commande posée là par un autre logiciel avant Récif ne revient pas : seul l'interrupteur de Récif, ou `recif-porte.exe --rendre`, la remet.
# PowerShell 5.1 (celui de Windows) ou 7. Son code : 0, tout est rendu ; 1, des clés restent ; 2, un paquet est peut-être encore inscrit.
# Essai du script : `-Essai <numéro>`, sous HKCU\Software\Recif-Essais\<numéro>.
param([uint32]$Essai)

$ErrorActionPreference = 'Stop'
$EnEssai = $PSBoundParameters.ContainsKey('Essai')
$racine = if ($EnEssai) { "Software\Recif-Essais\$Essai" } else { 'Software\Classes' }
$moi = [Microsoft.Win32.Registry]::CurrentUser
$rendues = 0
$echecs = @()
$verbes = 'Folder\shell\open', 'Folder\shell\explore'
foreach ($verbe in $verbes) {
    # Un verbe refusé ne retient pas les autres.
    try {
        # En lecture d'abord : ce qui n'est pas à Récif n'a pas à s'ouvrir en écriture.
        $cle = $moi.OpenSubKey("$racine\$verbe\command")
        if (-not $cle) { continue }
        $commande = "$($cle.GetValue(''))"
        # Le témoin des clés que Récif a créées. Sans commande, un retour coupé en route l'a laissé.
        $temoin = $null -ne $cle.GetValue('Recif.ClesCreees')
        $cle.Close()
        $sienne = $commande -like '*\recif-porte.exe"*'
        if (-not $sienne -and ($commande -or -not $temoin)) { continue }
        $cle = $moi.OpenSubKey("$racine\$verbe\command", $true)
        try {
            # Dans cet ordre, coupé n'importe où, la clé reste reconnaissable, et Windows retrouve sa commande au plus tôt :
            # un DelegateExecute vide cache le sien.
            if ("$($cle.GetValue('DelegateExecute'))" -eq '') { $cle.DeleteValue('DelegateExecute', $false) }
            $cle.DeleteValue('', $false)
            $cle.DeleteValue('Recif.ClesCreees', $false)
        } finally { $cle.Close() }
        $rendues++
        # Les clés vides, de la commande vers la racine : une clé vide cacherait encore la commande de Windows.
        $chemin = "$verbe\command"
        while ($chemin) {
            $cle = $moi.OpenSubKey("$racine\$chemin")
            if ($cle) {
                $vide = $cle.SubKeyCount -eq 0 -and $cle.ValueCount -eq 0
                $cle.Close()
                if (-not $vide) { break }
                $moi.DeleteSubKey("$racine\$chemin", $false)
            }
            $chemin = if ($chemin.Contains('\')) { $chemin.Substring(0, $chemin.LastIndexOf('\')) }
        }
    } catch { $echecs += "$verbe : $($_.Exception.Message)" }
}

# Les réglages d'abord : le menu court les lit à chaque clic droit, et cache aussitôt ses entrées.
$assistants = 'ClaudeCode', 'Codex'
$reglages = if ($EnEssai) { "$racine\Reglages" } else { 'Software\Recif\Reglages' }
$eteints = $false
try {
    # Après une désinstallation, il n'y a rien à éteindre, et rien à remettre. Sans réglage écrit, un Récif installé a
    # tout d'allumé.
    $cle = $moi.OpenSubKey($reglages)
    $connu = $null -ne $cle
    if ($cle) { $cle.Close() }
    if ($connu -or (-not $EnEssai -and (Test-Path -LiteralPath "$env:LOCALAPPDATA\Programs\Recif\recif.exe"))) {
        $cle = $moi.CreateSubKey($reglages)
        try {
            foreach ($nom in $assistants + 'WinE') { $cle.SetValue($nom, 0, [Microsoft.Win32.RegistryValueKind]::DWord) }
            # Il n'y a plus rien à montrer tant que l'installation n'est pas repassée.
            foreach ($nom in $assistants) { $cle.DeleteValue("$nom.ClesSimples", $false) }
            # Récif ne remet rien à son lancement suivant : seule une installation voulue efface cette marque.
            $cle.SetValue('Retire', 1, [Microsoft.Win32.RegistryValueKind]::DWord)
        } finally { $cle.Close() }
        $eteints = $true
    }
} catch { $echecs += "HKEY_CURRENT_USER\Software\Recif\Reglages : $($_.Exception.Message)" }
$entrees = 0
foreach ($nom in $assistants) {
    foreach ($lieu in 'Directory\shell', 'Directory\Background\shell', 'Drive\shell') {
        # La nôtre seulement, par son nom ; rien d'autre du lieu ne bouge.
        $chemin = "$racine\$lieu\Recif.$nom"
        try {
            $cle = $moi.OpenSubKey($chemin)
            if (-not $cle) { continue }
            $cle.Close()
            $moi.DeleteSubKeyTree($chemin, $false)
            $entrees++
        } catch { $echecs += "$lieu\Recif.$nom : $($_.Exception.Message)" }
    }
}
$gardes = $false
if (-not $EnEssai) {
    foreach ($nom in 'Recif.MenuDeWindows', 'Recif.MenuDeWindows.Codex') {
        try {
            foreach ($paquet in Get-AppxPackage -Name $nom -ErrorAction Stop) {
                Remove-AppxPackage -Package $paquet.PackageFullName -ErrorAction Stop
                $entrees++
            }
        } catch {
            $gardes = $true
            Write-Warning "Le paquet $nom est peut-être encore inscrit, son entrée ne se montre plus : $($_.Exception.Message)"
        }
    }
}

if (($rendues -or $entrees) -and -not $EnEssai) {
    # Windows relit ses associations.
    $shell = Add-Type -PassThru -Namespace Recif -Name Shell -MemberDefinition '[DllImport("shell32.dll")] public static extern void SHChangeNotify(int evenement, uint sorte, IntPtr un, IntPtr deux);'
    $shell::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)
}
if ($echecs) {
    Write-Host "Des clés n'ont pas pu être rendues. Supprimer à la main, dans regedit, sous HKEY_CURRENT_USER\$racine :"
    $echecs | ForEach-Object { Write-Host "  $_" }
    exit 1
}
if ($rendues) { Write-Host "L'ouverture des dossiers est rendue à l'Explorateur de Windows." }
else { Write-Host "L'ouverture des dossiers n'était pas à Récif." }
if ($entrees) { Write-Host "« Ouvrir dans Claude Code » et « Ouvrir dans Codex » sont retirés du clic droit." }
if ($eteints) {
    Write-Host "Win+E revient à l'Explorateur dès que Récif est fermé ou relancé."
    Write-Host "Les deux assistants et Win+E sont éteints dans les réglages de Récif, même après une réinstallation. Pour les retrouver : réinstaller Récif, puis les rallumer dans sa page de réglages (Ctrl+virgule)."
}
if ($gardes) { exit 2 }
