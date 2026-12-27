# Contrôles de l'échange spontané de repeter.ps1. Les horloges de Récif ne sont jamais modifiées.
. "$PSScriptRoot/../fenetre-mesuree.ps1"
function Assert-Delai([datetime]$Naissance, [datetime]$Fin) {
    # Vie::cachees commence dans le premier processus, avant que l'offre soit prête.
    # L'instant de réception de l'offre ne serait donc pas le bon départ pour ces trente minutes.
    $duree = $Fin.ToUniversalTime() - $Naissance.ToUniversalTime()
    if ($duree.TotalMinutes -lt 30) { throw "Échange trop tôt, après $duree" }
}

function Wait-DepartAutomatique($Premier) {
    $naissance = $Premier.StartTime
    Write-Host "Version $version prête. Attente du départ spontané de la $ancienne lancée à $naissance."
    # Récif réexamine la situation chaque minute. Laisser une marge pour le plein écran ou une veille brève.
    $temps = [Diagnostics.Stopwatch]::StartNew()
    while (-not $Premier.WaitForExit(2000)) {
        if ($temps.Elapsed.TotalMinutes -ge 35) {
            throw 'Aucun échange automatique après 35 minutes. Vérifier la veille, le verrouillage et le plein écran.'
        }
    }
    Assert-Delai $naissance $Premier.ExitTime
    if ($Premier.ExitCode -ne 0 -or
        -not (Select-String -LiteralPath $journal -SimpleMatch "Récif s'arrête pour sa mise à jour" -Quiet)) {
        throw "La première instance ne s'est pas arrêtée pour sa mise à jour"
    }
    Write-Host "Départ spontané après $($Premier.ExitTime.ToUniversalTime() - $naissance.ToUniversalTime())."
}

function Assert-EpreuveEnFond($Preuve, $Attendu) {
    if ($Preuve.version -ne $version -or $Preuve.avant -ne $ancienne -or $Preuve.locale -ne $false) {
        throw "L'épreuve ne désigne pas les bonnes versions"
    }
    if ($Preuve.fenetre -ne 'Jamais') { throw 'Une fenêtre a été montrée' }
    if ($Preuve.chutes -ne 0) { throw 'Une chute a été comptée' }
    if ($null -eq $Attendu) {
        if ($null -ne $Preuve.ouverte) { throw "L'arrêt propre n'a pas été enregistré" }
    } elseif ($Preuve.ouverte.numero -ne $Attendu.numero -or $Preuve.ouverte.ne -ne $Attendu.ne) {
        throw "Le processus de la première réponse ne figure pas dans l'épreuve"
    }
}

function Stop-ApresEchange($Preuve, $Reponse) {
    Assert-EpreuveEnFond $Preuve $Reponse
    $nouvelle = Get-ProcessusEpreuve $Reponse
    if ([FenetreMesuree]::Visibles($nouvelle.Id).Count) { throw 'La nouvelle version a une fenêtre visible' }
    Stop-InstanceEssai
    if (-not $nouvelle.WaitForExit(30000)) { throw "La nouvelle version ne s'arrête pas" }
    Wait-Condition 'fin du veilleur et de la nouvelle version' { -not (Get-ProcessusEssai) } 15
    Assert-EpreuveEnFond (Read-Marque 'epreuve') $null
    if ((Read-Marque 'refusees') -contains $version -or (Read-Marque 'pose') -or (Read-Marque 'essais')) {
        throw "L'échange a échoué ou reste inachevé"
    }
    Assert-FichiersEchanges
    if ((Get-Content -LiteralPath $reglages -Raw).Trim() -ne '# avant') { throw 'Réglages modifiés' }
}
