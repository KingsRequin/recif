# Commun à install.ps1 et à ses essais (chargé par « . ») : l'échange de deux versions, que fait Récif lui-même,
# le lancement de Récif en fond, vérifié (R505), et ce qu'en sait la porte de Windows.
#Requires -Version 7

$Precedent = '.precedent'

# Tant que cette marque est là et que ce script vit, la porte de `$DossierPorte` donne les dossiers à l'Explorateur, sans
# relancer le Récif qu'on remplace ou qu'on retire. Un script tué laisse une marque que la porte ignore : elle dit le
# processus, et l'heure de sa naissance. Sans porte, il n'y a rien à dire.
function Set-MarqueInstallation([string]$DossierPorte) {
    if (-not (Test-Path -LiteralPath $DossierPorte)) { return }
    $naissance = (Get-Process -Id $PID).StartTime.ToFileTimeUtc()
    [IO.File]::WriteAllText((Join-Path $DossierPorte 'installation.txt'), "$PID $naissance")
}

function Remove-MarqueInstallation([string]$DossierPorte) {
    Remove-Item -LiteralPath (Join-Path $DossierPorte 'installation.txt') -Force -ErrorAction SilentlyContinue
}

# Vrai si ce recif.exe comprend les demandes de la porte (app/recif.rc).
function Test-ConnaitLaPorte([string]$Exe) {
    [Diagnostics.FileVersionInfo]::GetVersionInfo($Exe).Comments -eq 'Connaît la porte'
}

# Pose une copie de `$Source` à la place de `$Cible`. Elle se fait à côté, sous le nom <nom>.neuf, se vérifie, puis
# prend la place d'un coup : coupée ou en échec, elle laisse la cible entière. Une cible encore tenue
# (antivirus, processus qui tourne) ne se remplace pas : elle est renommée en <nom>.old, ou sous un nom de
# repli si un ancien .old est encore tenu, et reprend son nom si la neuve n'a pas pu le prendre. Les anciens
# qui ne sont plus tenus partent.
function Copy-FichierRecif([string]$Source, [string]$Cible) {
    $dossier = Split-Path -Parent $Cible
    $nom = Split-Path -Leaf $Cible
    $neuf = "$Cible.neuf"
    try {
        Copy-Item -LiteralPath $Source -Destination $neuf -Force
        if ((Get-FileHash -LiteralPath $neuf).Hash -ne (Get-FileHash -LiteralPath $Source).Hash) {
            throw "La copie de $Source ne se relit pas comme lui : $Cible n'est pas remplacé"
        }
        $anciens = @(Get-ChildItem -LiteralPath $dossier -Filter "$nom*.old")
        if (Test-Path -LiteralPath $Cible) { $anciens | Remove-Item -Force -ErrorAction SilentlyContinue }
        try {
            [IO.File]::Move($neuf, $Cible, $true)
            # Sans cible, un ancien était tout ce qui restait : il ne part que maintenant.
            $anciens | Remove-Item -Force -ErrorAction SilentlyContinue
            return
        } catch {
            if (-not (Test-Path -LiteralPath $Cible)) { throw }
        }
        $ancien = "$nom.old"
        if (Test-Path -LiteralPath (Join-Path $dossier $ancien)) {
            $ancien = "$nom.$(Get-Date -Format 'yyyyMMdd-HHmmssfff').old"
        }
        $aCote = Join-Path $dossier $ancien
        try {
            # Un seul appel de Windows : un script tué ne laisse pas la cible sans nom, que des clés visent peut-être.
            [IO.File]::Replace($neuf, $Cible, $aCote, $true)
        } catch {
            $erreur = $_
            # Windows a pu s'arrêter entre ses deux renommages.
            if (-not (Test-Path -LiteralPath $Cible) -and (Test-Path -LiteralPath $aCote)) {
                try { Rename-Item -LiteralPath $aCote -NewName $nom -Force } catch {
                    Write-Warning "L'ancien $nom n'a pas pu reprendre sa place ($_) : il reste sous le nom $ancien."
                }
            }
            # L'erreur d'origine, pas celle de la remise en place.
            throw $erreur
        }
        Write-Host "L'ancien $nom, encore tenu, est renommé en $ancien."
    } finally {
        Remove-Item -LiteralPath $neuf -Force -ErrorAction SilentlyContinue
    }
}

# Lance `$Exe --poser …` (app/src/maj/veilleur.rs), qui fait tout l'échange : il garde la version d'avant, arrête Récif, prend la place,
# surveille la neuve et remet celle d'avant si elle ne tient pas. Ce qu'il dit se montre à mesure. Rend vrai si la version voulue tourne.
# Le Récif qu'il lance n'hérite pas du tube, qui se ferme avec le veilleur.
function Invoke-Veilleur([string]$Exe, [string[]]$Arguments) {
    $demande = [Diagnostics.ProcessStartInfo]::new($Exe)
    $demande.UseShellExecute = $false
    $demande.RedirectStandardError = $true
    $demande.StandardErrorEncoding = [Text.Encoding]::UTF8
    foreach ($mot in @('--poser') + $Arguments) { $demande.ArgumentList.Add($mot) }
    $veilleur = [Diagnostics.Process]::Start($demande)
    while ($null -ne ($ligne = $veilleur.StandardError.ReadLine())) { Write-Host $ligne }
    $veilleur.WaitForExit()
    return $veilleur.ExitCode -eq 0
}

# Vrai si `$Exe` sait faire l'échange : une version d'avant la mise à jour automatique sort en erreur, sans rien ouvrir.
function Test-SaitPoser([string]$Exe) {
    if (-not (Test-Path -LiteralPath $Exe)) { return $false }
    $essai = Start-Process -FilePath $Exe -ArgumentList '--sait-poser' -WindowStyle Hidden -PassThru
    $null = $essai.Handle
    return $essai.WaitForExit(30000) -and $essai.ExitCode -eq 0
}

# Rend à Windows l'ouverture des dossiers, par la porte installée ; s'arrête en erreur si elle refuse. Sans porte, rien n'est pris.
function Invoke-Rendre([string]$Porte) {
    if (-not (Test-Path -LiteralPath $Porte)) { return }
    $code = (Start-Process -FilePath $Porte -ArgumentList '--rendre' -Wait -PassThru).ExitCode
    if ($code) { throw "L'ouverture des dossiers est encore à Récif (la porte a répondu $code) : la rendre par scripts\rendre-windows.ps1" }
}

# Récif tourne quoi qu'il arrive : le relance s'il est installé et qu'aucun ne vit (arrêté par `-Forcer`, puis un échange refusé).
function Resume-Recif([string]$Exe) {
    $nom = [IO.Path]::GetFileNameWithoutExtension($Exe)
    if (-not (Test-Path -LiteralPath $Exe) -or (Get-Process -Name $nom -ErrorAction Ignore | Where-Object Path -EQ $Exe)) { return }
    if (-not (Start-RecifEnFond $Exe)) { Write-Warning 'Récif ne reste pas lancé : voir les journaux de %APPDATA%\Recif' }
}

# Lance `$Exe` en fond ; rend vrai s'il vit encore `$Secondes` s après sa naissance. `start` détache
# Récif de cette console : il survit au script. Ce cmd.exe est lancé par Start-Process
# (ShellExecute), sans hériter des sorties de ce script : sinon Récif garderait ouvert le tube d'un
# appelant qui lit la sortie (`… | tail`), qui l'attendrait.
#
# Par leur nom, puis leur chemin : lire le chemin de tous les programmes prend de 0,05 à 7 s sur un PC chargé, et une
# version qui tournait a passé pour morte.
function Start-RecifEnFond([string]$Exe, [int]$Secondes = 5) {
    $nom = [IO.Path]::GetFileNameWithoutExtension($Exe)
    $siens = { Get-Process -Name $nom -ErrorAction Ignore | Where-Object Path -EQ $Exe }
    $deja = @(& $siens | ForEach-Object Id)
    Start-Process cmd.exe -ArgumentList '/c', 'start', '""', "`"$Exe`"", '--fond' -WindowStyle Hidden
    $fin = (Get-Date).AddSeconds(30)
    do {
        Start-Sleep -Milliseconds 50
        $neuf = & $siens | Where-Object Id -NotIn $deja | Select-Object -First 1
    } until ($neuf -or (Get-Date) -gt $fin)
    # Jamais vu : pas né, ou déjà mort.
    return [bool]$neuf -and -not $neuf.WaitForExit($Secondes * 1000)
}
