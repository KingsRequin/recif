# Commun à compiler.ps1, empaqueter.ps1 et publier.ps1 (chargé par « . ») : de quel commit vient un programme, et ce que
# contient une Release.
#Requires -Version 7

# Le commit de `$Depot`, si tout ce qui est là y est : un fichier modifié ou inconnu de git se publierait sans que personne le voie.
function Get-CommitPropre([string]$Depot) {
    $commit = & git -C $Depot rev-parse --verify HEAD 2>$null
    if ($LASTEXITCODE -or -not $commit) { throw "git ne dit pas le commit de $Depot" }
    $changes = @(& git -C $Depot status --porcelain)
    if ($LASTEXITCODE) { throw "git ne dit pas l'état de $Depot" }
    if ($changes) { throw "$($changes.Count) fichiers ne sont pas dans le commit : une version se publie d'un arbre propre" }
    return $commit
}

# Ce que `$Exe` dit de sa fabrication (app/build.rs) : `Publiee`, et `Commit`, vide si l'arbre n'était pas propre.
function Get-Fabrication([string]$Exe) {
    $dit = "$([Diagnostics.FileVersionInfo]::GetVersionInfo($Exe).PrivateBuild)"
    if ($dit -notmatch '^(publiee|locale)(?:_([0-9a-f]{40}))?$') { throw "$(Split-Path -Leaf $Exe) ne dit pas d'où il vient" }
    [pscustomobject]@{ Publiee = $Matches[1] -eq 'publiee'; Commit = "$($Matches[2])" }
}

# Arrête tout si `$Exe` n'est pas compilé pour la publication (RECIF_PUBLIE), depuis ce commit.
function Assert-ExePublie([string]$Exe, [string]$Commit) {
    $fabrication = Get-Fabrication $Exe
    if (-not $fabrication.Publiee) { throw 'recif.exe n''est pas compilé pour la publication : il croirait les clés d''essai' }
    if ($fabrication.Commit -ne $Commit) { throw 'recif.exe ne vient pas de ce commit' }
}

# Fait relire la Release de `$Dossier` par `$Exe` lui-même (crates/recif-pose/src/relecture.rs). Rend vrai si elle est signée.
function Test-Release([string]$Exe, [string]$Dossier, [string]$Version) {
    $demande = [Diagnostics.ProcessStartInfo]::new($Exe)
    $demande.UseShellExecute = $false
    $demande.CreateNoWindow = $true
    $demande.RedirectStandardOutput = $true
    $demande.RedirectStandardError = $true
    $demande.StandardErrorEncoding = [Text.Encoding]::UTF8
    foreach ($mot in '--relire', $Dossier) { $demande.ArgumentList.Add($mot) }
    $lecture = [Diagnostics.Process]::Start($demande)
    $erreurs = $lecture.StandardError.ReadToEndAsync()
    $lue = $lecture.StandardOutput.ReadToEnd().Trim()
    $lecture.WaitForExit()
    if ($lecture.ExitCode -notin 0, 3) { throw "Récif refuse cette version : $($erreurs.Result.Trim())" }
    if ($lue -ne $Version) { throw "Récif y lit la version « $lue », pas $Version" }
    return $lecture.ExitCode -eq 0
}

$Sommes = 'SHA256SUMS'

# Écrit l'empreinte de chaque fichier de `$Dossier`, pour qui télécharge à la main.
function Write-Sommes([string]$Dossier) {
    $lignes = Get-ChildItem -LiteralPath $Dossier -File | Where-Object Name -NE $Sommes | Sort-Object Name | ForEach-Object {
        "$((Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant())  $($_.Name)`n"
    }
    [IO.File]::WriteAllText((Join-Path $Dossier $Sommes), -join $lignes)
}

# Arrête tout si `$Dossier` n'est pas exactement ce que disent ses sommes : ni fichier changé, ni manquant, ni en plus.
function Assert-Sommes([string]$Dossier) {
    $dites = @{}
    foreach ($ligne in [IO.File]::ReadAllLines((Join-Path $Dossier $Sommes))) {
        if ($ligne -notmatch '^([0-9a-f]{64})  ([A-Za-z0-9._-]+)$') { throw "$Sommes : une ligne ne se lit pas" }
        $dites[$Matches[2]] = $Matches[1]
    }
    $la = @(Get-ChildItem -LiteralPath $Dossier -Force | Where-Object Name -NE $Sommes)
    foreach ($fichier in $la) {
        if (-not $dites.ContainsKey($fichier.Name)) { throw "$($fichier.Name) n'est pas dans $Sommes" }
        if ((Get-FileHash -LiteralPath $fichier.FullName -Algorithm SHA256).Hash -ne $dites[$fichier.Name]) {
            throw "$($fichier.Name) n'a pas l'empreinte de $Sommes"
        }
    }
    $manquants = @($dites.Keys | Where-Object { $_ -notin $la.Name })
    if ($manquants -or -not $dites.Count) { throw "il manque $($manquants -join ', ')" }
}
