# Mesure le repos d'un processus : processeur consommé et mémoire privée pendant `-Secondes`
# (conception, partie 13).
#
# Sur un Récif déjà lancé, une fois le travail de l'ouverture fini (comptes de dossiers, types,
# vignettes : environ 5 s) :
#   .\outils\mesurer-repos.ps1 -ProcessId 1234 [-Secondes 60]
#
# Ou sur une fenêtre d'essai qu'il ouvre lui-même et arrête à la fin, 10 s après son ouverture :
#   .\outils\mesurer-repos.ps1 -Dossier D:\a [-Second D:\b] [-Choisir photo.jpg] [-Apercu non]
#       [-F10]          puis F10, et la même mesure
#       [-Reglages]     ouvre la page de réglages (F9, donnée à cette seule fenêtre d'essai), et ne mesure
#                       qu'elle ; `-Captures` montre qu'elle est bien ouverte
#       [-Regle 15]     puis la fenêtre se ferme, et la même mesure après la règle des 5 minutes,
#                       passée au bout de 15 s
#       [-Captures D:\images]   garde l'image de la fenêtre avant chaque mesure
#       [-Exe D:\autre\recif.exe]
# Elle se montre à `-Place x,y,largeur,hauteur` (pixels physiques), sinon sur la zone utile de l'écran le
# plus à gauche, sans s'activer : au premier plan, contrôlé toutes les 20 ms environ, elle est arrêtée. Récif mort
# en route, ou pas de fenêtre : une erreur, jamais une mesure. Une place hors des écrans ne sert à rien :
# Windows ramène la fenêtre à l'écran (`SetWindowPlacement`, R719). Ses données (`APPDATA`) vont dans
# un dossier temporaire.
param(
    [Parameter(Mandatory, ParameterSetName = 'Processus')][int]$ProcessId,
    [Parameter(Mandatory, ParameterSetName = 'Essai')][string]$Dossier,
    [Parameter(ParameterSetName = 'Essai')][string]$Second,
    [Parameter(ParameterSetName = 'Essai')][string]$Choisir,
    [Parameter(ParameterSetName = 'Essai')][ValidateSet('oui', 'non')][string]$Apercu = 'oui',
    [Parameter(ParameterSetName = 'Essai')][switch]$F10,
    [Parameter(ParameterSetName = 'Essai')][switch]$Reglages,
    [Parameter(ParameterSetName = 'Essai')][int]$Regle = 0,
    [Parameter(ParameterSetName = 'Essai')][string]$Captures,
    [Parameter(ParameterSetName = 'Essai')][string]$Place,
    [Parameter(ParameterSetName = 'Essai')][int]$Avant = 10,
    [Parameter(ParameterSetName = 'Essai')][string]$Exe = "$PSScriptRoot\..\target\release\recif.exe",
    [int]$Secondes = 60
)

$ErrorActionPreference = 'Stop'
$essai = $PSCmdlet.ParameterSetName -eq 'Essai'

# Mesure `$p` pendant `-Secondes`. `$veiller` est appelé toutes les 20 ms environ.
function Measure-Repos($p, [string]$quoi, [scriptblock]$veiller = {}) {
    $p.Refresh()
    $cpu0 = $p.TotalProcessorTime
    $memoire0 = $p.PrivateMemorySize64
    $debut = [DateTime]::UtcNow
    $maximum = $memoire0
    $fin = $debut.AddSeconds($Secondes)
    while ([DateTime]::UtcNow -lt $fin) {
        # La mémoire toutes les 500 ms environ ; `$veiller`, bien plus souvent.
        foreach ($i in 1..25) { & $veiller; Start-Sleep -Milliseconds 20 }
        $p.Refresh()
        # Mort, il ne consomme plus rien : sa mesure serait parfaite.
        if ($p.HasExited) { throw "$quoi : Récif s'est arrêté pendant la mesure" }
        if ($p.PrivateMemorySize64 -gt $maximum) { $maximum = $p.PrivateMemorySize64 }
    }
    $duree = ([DateTime]::UtcNow - $debut).TotalSeconds
    $cpu = ($p.TotalProcessorTime - $cpu0).TotalMilliseconds
    $mo = { param($o) '{0:N1} Mo' -f ($o / 1MB) }
    Write-Host ("{0} sur {1:N0} s : processeur {2:N0} ms ({3:N2} % d'un cœur), mémoire privée {4} au début, {5} à la fin, {6} au plus" -f
        $quoi, $duree, $cpu, ($cpu / 10 / $duree), (& $mo $memoire0), (& $mo $p.PrivateMemorySize64), (& $mo $maximum))
}

if (-not $essai) {
    Measure-Repos (Get-Process -Id $ProcessId) "PID $ProcessId"
    return
}

Add-Type -AssemblyName System.Drawing
. "$PSScriptRoot/fenetre-mesuree.ps1"

if (-not $Place) {
    $libre = & "$PSScriptRoot\ecran-de-mesure.ps1"
    if ($libre.Principal) { throw "C'est l'écran principal : donner -Place, quand personne ne travaille au poste." }
    $Place = $libre.Place
}
$Exe = (Resolve-Path $Exe).Path
$nom = "repos-$PID"
$donnees = Join-Path ([IO.Path]::GetTempPath()) "recif-$nom"
New-Item -ItemType Directory $donnees | Out-Null
$recif = $null

# Un argument entre guillemets ; une barre à la fin (`D:\`) échapperait celui qui ferme.
function Format-Argument([string]$texte) { '"' + ($texte -replace '(\\+)$', '$1$1') + '"' }

# Arrête la fenêtre d'essai si elle a pris le premier plan ; rend ses fenêtres visibles.
function Watch-Fenetre {
    if ($recif.HasExited) { throw "Récif s'est arrêté seul (code $($recif.ExitCode))" }
    if ([FenetreMesuree]::AuPremierPlan($recif.Id)) { Stop-Process -Id $recif.Id -Force; $null = $recif.WaitForExit(10000); throw 'La fenêtre a pris le premier plan : arrêtée.' }
    [FenetreMesuree]::Visibles($recif.Id)
}

# Laisse passer `$s` secondes, la fenêtre surveillée.
function Wait-Fenetre([double]$s) {
    $fin = [DateTime]::UtcNow.AddSeconds($s)
    while ([DateTime]::UtcNow -lt $fin) { $null = Watch-Fenetre; Start-Sleep -Milliseconds 20 }
}

# L'image de la fenêtre, même recouverte par une autre.
function Save-Image([IntPtr]$h, [string]$fichier) {
    $r = [FenetreMesuree]::Rectangle($h)
    $image = [Drawing.Bitmap]::new($r.D - $r.G, $r.B - $r.H)
    $g = [Drawing.Graphics]::FromImage($image)
    $dc = $g.GetHdc()
    $faite = [FenetreMesuree]::Dessiner($h, $dc)
    $g.ReleaseHdc($dc)
    if ($faite) { $image.Save($fichier) }
    $g.Dispose(); $image.Dispose()
    if (-not $faite) { throw "Pas d'image de la fenêtre" }
}

# Presse une touche sans Alt ni Ctrl. À la seule file de messages de `$h` : rien n'est simulé pour les autres programmes.
function Send-Touche([IntPtr]$h, [int]$message, [int]$touche, [int]$place) {
    $null = [FenetreMesuree]::PostMessage($h, $message, $touche, [IntPtr]($place -shl 16 -bor 1))
    $null = [FenetreMesuree]::PostMessage($h, $message + 1, $touche, [IntPtr](0xC0000001L -bor ($place -shl 16)))
}

# Une image de la fenêtre si `-Captures`, puis la mesure.
function Measure-Essai([string]$quoi) {
    $f = @(Watch-Fenetre)
    if ($Captures -and $f) {
        New-Item -ItemType Directory -Force $Captures | Out-Null
        Save-Image $f[0] (Join-Path (Resolve-Path $Captures) "$quoi.png")
    }
    Measure-Repos $recif $quoi { $null = Watch-Fenetre }
}

try {
    $arguments = @('--essai-fenetre', '--place', $Place, '--dossier', (Format-Argument $Dossier), '--apercu', $Apercu, '--instance', $nom
        if ($Second) { '--second', (Format-Argument $Second) }
        if ($Choisir) { '--choisir', (Format-Argument $Choisir) }
        if ($Regle) { '--regle', $Regle })
    if ($Reglages) {
        # Ctrl+virgule demanderait la vraie touche Ctrl : un message seul ne la dit pas tenue.
        New-Item -ItemType Directory "$donnees\Recif" | Out-Null
        Set-Content "$donnees\Recif\reglages.toml" "[raccourcis]`nreglages = 'F9'"
    }
    $recif = Start-Process $Exe -PassThru -Environment @{ APPDATA = $donnees } -ArgumentList $arguments
    Wait-Fenetre $Avant
    $fenetre = @(Watch-Fenetre)[0]
    if (-not $fenetre) { throw "Aucune fenêtre après $Avant s" }
    Write-Host ("Fenêtre d'essai à {0:N0} %, en {1}" -f ([FenetreMesuree]::GetDpiForWindow($fenetre) / 0.96), $Place)
    if ($Reglages) {
        Send-Touche $fenetre 0x0100 0x78 0x43
        Wait-Fenetre $Avant
        Measure-Essai 'Page de réglages ouverte'
    } else {
        Measure-Essai 'Ouverte'
    }
    if ($F10) {
        # Une touche système (WM_SYSKEYDOWN).
        Send-Touche $fenetre 0x0104 0x79 0x44
        Wait-Fenetre $Avant
        Measure-Essai 'Après F10'
    }
    if ($Regle) {
        $null = [FenetreMesuree]::PostMessage($fenetre, 0x0010, 0, 0)
        Wait-Fenetre ($Regle + $Avant)
        if (@(Watch-Fenetre)) { throw 'La fenêtre fermée se voit encore' }
        Measure-Essai 'Cachée, après la règle'
    }
} finally {
    if ($recif -and -not $recif.HasExited) {
        # Sous ses données aussi : `--quit` écrit au journal, qui serait sinon celui de l'installé.
        $environnement = $env:RECIF_INSTANCE, $env:APPDATA
        $env:RECIF_INSTANCE, $env:APPDATA = $nom, $donnees
        try { & $Exe --quit | Out-Null } finally { $env:RECIF_INSTANCE, $env:APPDATA = $environnement }
        if (-not $recif.WaitForExit(10000)) { Stop-Process -Id $recif.Id -Force; $null = $recif.WaitForExit(10000) }
    }
    $journal = "$donnees\Recif\recif-essai-fenetre.log"
    if (Test-Path $journal) { Get-Content $journal -Encoding utf8 | Where-Object { $_ -match 'AVERT|ERREUR|[Rr]ègle' } | Write-Host }
    Remove-Item -LiteralPath $donnees -Recurse -Force
}
