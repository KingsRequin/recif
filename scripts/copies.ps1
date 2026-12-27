# Commun à install.ps1 et uninstall.ps1 (chargé par « . ») : les processus de Récif, visés par
# leur numéro, jamais par leur nom seul.
#Requires -Version 7

# Vrai si `$Chemin` est une copie de Récif du dossier `$Dossier` : recif.exe, ou un ancien encore
# tenu (recif.exe.old, ou un nom de repli). Comparaison sans joker (`-like` lirait un [ ou un ]
# du chemin comme un motif), sans tenir compte de la casse.
function Test-CopieRecif([string]$Chemin, [string]$Dossier) {
    if (-not $Chemin) { return $false }
    $casse = [StringComparison]::OrdinalIgnoreCase
    [string]::Equals([IO.Path]::GetDirectoryName($Chemin), $Dossier.TrimEnd('\'), $casse) -and
    [IO.Path]::GetFileName($Chemin).StartsWith('recif.exe', $casse)
}

# Vrai si ce recif.exe est là et comprend `--desinstaller` (app/recif.rc) : une version d'avant ouvrirait une fenêtre.
function Test-SeDesinstalle([string]$Exe) {
    (Test-Path -LiteralPath $Exe) -and [Diagnostics.FileVersionInfo]::GetVersionInfo($Exe).SpecialBuild -eq 'Se désinstalle'
}

# Arrête l'instance de Récif qui tourne, par `$Exe --quit`, et attend la fin de la demande, qui
# attend celle de l'instance. Pendant une copie ou un déplacement, l'instance ne s'arrête
# qu'après sa dernière opération (R126) : ce que la demande en dit (sur sa sortie d'erreur) est
# montré tout de suite, l'attente pouvant durer. Une demande en échec (instance figée, ou qui
# ne s'arrête pas) arrête le script en erreur, Récif intact (R134) ; `-Forcer` en fait un
# avertissement, et `Stop-CopiesRecif -Forcer` l'arrêtera de force. Interrompue (Ctrl+C), la
# demande ne survit pas au script ; console fermée, elle part d'elle-même (son lanceur est
# parti, R137). L'instance n'a rien noté : Récif continue (R136).
function Stop-InstanceRecif([string]$Exe, [switch]$Forcer) {
    $sortie = [IO.Path]::GetTempFileName()
    $demande = $null
    try {
        $demande = Start-Process -FilePath $Exe -ArgumentList '--quit' -PassThru `
            -RedirectStandardError $sortie
        # La poignée du processus, retenue tout de suite : sans elle, Windows PowerShell 5.1
        # laisse `ExitCode` vide, et un échec passerait pour une réussite.
        $null = $demande.Handle
        $dites = 0
        do {
            $fini = $demande.WaitForExit(250)
            $lignes = @(Get-Content -LiteralPath $sortie -Encoding utf8 -ErrorAction SilentlyContinue)
            $lignes | Select-Object -Skip $dites | ForEach-Object { Write-Host $_ }
            $dites = [Math]::Max($dites, $lignes.Count)
        } until ($fini)
        if ($demande.ExitCode) {
            $echec = "La demande d'arrêt de Récif a échoué (code $($demande.ExitCode), raison ci-dessus et dans son journal)"
            if ($Forcer) {
                Write-Warning "$echec : -Forcer, Récif sera arrêté de force."
            } else {
                throw "$echec : Récif tourne encore, rien n'est changé. Attendre la fin de son opération en cours (ou l'annuler dans sa fenêtre), fermer un menu ou une boîte ouverte dans Récif, puis relancer ce script ; -Forcer l'arrête de force (une copie en cours serait coupée au milieu)."
            }
        }
    } finally {
        if ($demande -and -not $demande.HasExited) {
            Stop-Process -Id $demande.Id -Force -ErrorAction SilentlyContinue
        }
        Remove-Item -LiteralPath $sortie -ErrorAction SilentlyContinue
    }
}

# Attend au plus 10 s la fin des processus qui tournent depuis une copie de `$Dossier` ou depuis
# l'un des exes `$Autres`. Ceux qui restent ne sont arrêtés de force qu'avec `-Forcer` (R134) :
# sinon ils sont dits, et laissés. Ils se cherchent par leur chemin : lancé depuis
# recif.exe.old, un processus s'appelle « recif.exe.old », pas « recif ».
function Stop-CopiesRecif([string]$Dossier, [string[]]$Autres = @(), [switch]$Forcer) {
    $restants = @(Get-Process | Where-Object {
            (Test-CopieRecif $_.Path $Dossier) -or ($_.Path -and $Autres -contains $_.Path)
        })
    $restants | ForEach-Object { Wait-Process -Id $_.Id -Timeout 10 -ErrorAction SilentlyContinue }
    $restants | Where-Object { -not $_.HasExited } | ForEach-Object {
        if ($Forcer) {
            Write-Warning "Récif (processus $($_.Id)) ne s'est pas arrêté : arrêt forcé (-Forcer)."
            Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue
        } else {
            Write-Warning "Récif (processus $($_.Id), $($_.Path)) tourne encore : il est laissé ; -Forcer l'arrêterait."
        }
    }
}
