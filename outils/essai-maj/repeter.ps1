# Mise à jour locale, de bout en bout, sans réseau ni installation dans Windows.
#   .\outils\essai-maj\repeter.ps1 -Avant <recif.exe> -Apres <recif.exe> [-AttenteReelle]
# -AttenteReelle joue seul le passage automatique après trente minutes, dans une session non élevée.
# Voir deux-versions.ps1. Aucun des deux programmes d'origine n'est lancé ni modifié.
#Requires -Version 7.4
param(
    [Parameter(Mandatory)][string]$Avant,
    [Parameter(Mandatory)][string]$Apres,
    [switch]$AttenteReelle
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/../../scripts/publication.ps1"
. "$PSScriptRoot/attente.ps1"

function Get-VersionLocale([string]$Chemin) {
    $fichier = Get-Item -LiteralPath $Chemin
    $info = $fichier.VersionInfo
    if ($info.OriginalFilename -ne 'recif.exe' -or $info.ProductName -ne 'Récif' -or
        (Get-Fabrication $fichier.FullName).Publiee -or $info.ProductVersion -notmatch '^\d+\.\d+\.\d+$') {
        throw 'Donner un recif.exe compilé localement pour les essais.'
    }
    $info.ProductVersion
}

function Wait-Condition([string]$Etape, [scriptblock]$Condition, [int]$Secondes = 60) {
    $temps = [Diagnostics.Stopwatch]::StartNew()
    while (-not (& $Condition)) {
        if ($temps.Elapsed.TotalSeconds -ge $Secondes) { throw "Délai dépassé : $Etape" }
        Start-Sleep -Milliseconds 100
    }
}

function Start-RecifEssai([string]$Demande, [string]$Programme = $exe) {
    $processus = Start-Process -FilePath $Programme -ArgumentList $Demande -WindowStyle Hidden -PassThru -Environment $variables
    Write-Verbose "$Demande PID $($processus.Id) à $($processus.StartTime)"
    $processus
}

function Stop-InstanceEssai {
    $fin = Start-RecifEssai '--quit'
    if (-not $fin.WaitForExit(30000) -or $fin.ExitCode) { throw "L'arrêt demandé a échoué" }
}

function Assert-MemeProgramme([string]$Chemin, [string]$Modele) {
    if ((Get-FileHash -LiteralPath $Chemin).Hash -ne (Get-FileHash -LiteralPath $Modele).Hash) {
        throw "Le contenu de $(Split-Path -Leaf $Chemin) n'est pas celui attendu"
    }
}

function Assert-FichiersEchanges {
    Assert-MemeProgramme $exe $Apres
    Assert-MemeProgramme "$exe.precedent" $Avant
    Assert-MemeProgramme (Join-Path $racine "compagnons/$version/AppxManifest.xml") $compagnon
}

function Get-ProcessusEpreuve([pscustomobject]$Qui) {
    # L'épreuve désigne le processus par son PID ET son heure de création (FILETIME).
    $processus = Get-Process -Id $Qui.numero
    if ($processus.Path -ne $exe -or $processus.StartTime.ToFileTimeUtc() -ne $Qui.ne) {
        throw "Le processus de l'épreuve n'est plus celui de cet essai"
    }
    $processus
}

function Stop-Chute([pscustomobject]$Qui) {
    $processus = Get-ProcessusEpreuve $Qui
    Write-Verbose "Chute du PID $($processus.Id) à $($processus.StartTime)"
    $processus.Kill()
    if (-not $processus.WaitForExit(10000)) { throw "Le programme d'essai ne s'arrête pas" }
}

function Get-ProcessusEssai {
    Get-Process -Name 'recif*' -ErrorAction Ignore | Where-Object {
        $_.Path -in $exe, "$exe.precedent", "$exe.neuf", $copie
    }
}

function Read-Marque([string]$Nom) {
    $chemin = Join-Path $maj "$Nom.json"
    if (Test-Path -LiteralPath $chemin) { Get-Content -LiteralPath $chemin -Raw | ConvertFrom-Json }
}

function Test-Repetition([string]$Cas) {
    $instance = "repetition-$([guid]::NewGuid().ToString('N'))"
    $racine = Join-Path $temporaire $Cas
    $exe = Join-Path $racine 'recif.exe'
    $copie = Join-Path $racine 'recif-veilleur.exe'
    $variables = @{
        APPDATA = Join-Path $racine 'donnees'
        LOCALAPPDATA = Join-Path $racine 'local'
        RECIF_INSTANCE = $instance
        RECIF_MAJ_DOSSIER = $offre
        RECIF_APRES_POSE = $null
    }
    $maj = Join-Path $variables.LOCALAPPDATA "Recif/maj-$instance"
    $donnees = Join-Path $variables.APPDATA 'Recif'
    $journal = Join-Path $donnees "recif-instance-$instance.log"
    $reglages = Join-Path $donnees "reglages-$instance.toml"
    $pret = Join-Path $maj "$version/recif.json.minisig"
    $null = New-Item -ItemType Directory -Path $donnees, $variables.LOCALAPPDATA
    Copy-Item -LiteralPath $Avant -Destination $exe
    Set-Content -LiteralPath $reglages -Value '# avant'
    try {
        $debut = Start-RecifEssai '--fond'
        $refus = switch ($Cas) {
            'signature' { "la signature n'est pas la nôtre" }
            'altere' { "AppxManifest.xml n'est pas celui qui est signé" }
        }
        if ($refus) {
            Wait-Condition $refus {
                (Test-Path -LiteralPath $journal) -and
                    (Select-String -LiteralPath $journal -SimpleMatch $refus -Quiet)
            }
            if (Test-Path -LiteralPath $pret) { throw 'Une version altérée est prête' }
        } else {
            Wait-Condition 'préparation de la mise à jour' { Test-Path -LiteralPath $pret } 120
            $telecharge = Join-Path $maj "$version/recif.exe"
            Assert-MemeProgramme $telecharge $Apres
            if ((Get-Item -LiteralPath $telecharge -Stream *).Stream -contains 'Zone.Identifier') {
                throw "L'exécutable décomprimé porte la marque d'Internet du fichier .xz"
            }
        }
        if ($debut.HasExited) { throw 'La première instance a disparu' }
        if ($Cas -ne 'attente') {
            Stop-InstanceEssai
            if (-not $debut.WaitForExit(10000)) { throw "La première instance n'a pas rendu la main" }
            Assert-MemeProgramme $exe $Avant
            if ($refus) { return }
        }

        # Avec élévation (notamment en CI), Récif ne prend jamais seul l'initiative de se remplacer.
        # On demande explicitement au veilleur d'agir. Même chemin pour provoquer un refus du disque.
        if ($Cas -eq 'attente') {
            Assert-MemeProgramme $exe $Avant
            Wait-DepartAutomatique $debut
            $depart = $debut
        } elseif ($Cas -eq 'tenu' -or $admin) {
            Copy-Item -LiteralPath $exe -Destination $copie
            $tenu = if ($Cas -eq 'tenu') { [IO.File]::OpenRead($exe) }
            try {
                $veilleur = Start-RecifEssai '--poser' $copie
                if ($tenu) {
                    if (-not $veilleur.WaitForExit(60000) -or -not $veilleur.ExitCode) { throw 'Échec de pose attendu' }
                    Assert-MemeProgramme $exe $Avant
                    if (-not (Read-Marque 'essais') -or (Read-Marque 'epreuve')) { throw 'Échec de pose non enregistré' }
                    Wait-Condition 'ancienne version relancée' { (Get-ProcessusEssai).Path -contains $exe }
                    Stop-InstanceEssai
                    return
                }
            } finally { if ($tenu) { $tenu.Dispose() } }
        } else {
            $depart = Start-RecifEssai '--fond'
        }

        Wait-Condition 'première boucle de la nouvelle version' { Read-Marque 'je-vis' } 120
        $reponse = Read-Marque 'je-vis'
        if (-not $reponse) { throw 'La première réponse a disparu' }
        if (-not $admin) {
            # Borne haute, jusqu'à la lecture de la marque par le banc (pas de 100 ms).
            $absence = ([datetime]::UtcNow - $depart.ExitTime.ToUniversalTime()).TotalMilliseconds
            Write-Host "Échange en fond, au plus $([math]::Ceiling($absence)) ms sans Récif."
            if ($absence -ge 5000) { throw 'Échange en fond trop lent' }
        }
        Assert-FichiersEchanges
        if ($Cas -eq 'morte') {
            $retour = [Diagnostics.Stopwatch]::StartNew()
            Stop-Chute $reponse
        } else {
            Wait-Condition 'fin des dix secondes sous surveillance' { (Read-Marque 'epreuve').ouverte }
            $preuve = Read-Marque 'epreuve'
            if ($Cas -eq 'attente') {
                Stop-ApresEchange $preuve $reponse
                return
            }
            if ($preuve.version -ne $version -or $preuve.avant -ne $ancienne -or $preuve.locale) {
                throw "L'épreuve ne désigne pas le bon échange"
            }
            Set-Content -LiteralPath $reglages -Value '# après'
            Wait-Condition 'trente secondes de vie' {
                ([datetime]::UtcNow - [datetime]::FromFileTimeUtc($preuve.ouverte.ne)).TotalSeconds -ge 30
            }
            foreach ($chutes in 0..2) {
                Wait-Condition "chutes comptées ($chutes)" {
                    $preuve = Read-Marque 'epreuve'
                    $preuve.ouverte -and $preuve.chutes -eq $chutes
                }
                Stop-Chute (Read-Marque 'epreuve').ouverte
                $null = Start-RecifEssai '--fond'
            }
        }
        Wait-Condition 'retour et refus de la nouvelle version' {
            (Read-Marque 'refusees') -contains $version -and
                (Select-String -LiteralPath "$donnees/recif-pose.log" -SimpleMatch "La version d'avant tourne" -Quiet)
        }
        if ($Cas -eq 'morte') {
            $duree = $retour.ElapsedMilliseconds
            Write-Host "Retour vérifié en $duree ms, attente du veilleur incluse."
            if ($duree -ge 20000) { throw 'Retour trop lent' }
        }
        Assert-MemeProgramme $exe $Avant
        if ((Get-Content -LiteralPath $reglages -Raw).Trim() -ne '# avant') { throw 'Réglages non restaurés' }
        if ((Read-Marque 'epreuve') -or (Test-Path -LiteralPath $pret)) { throw 'La version refusée reste en attente' }
        Stop-InstanceEssai
    } finally {
        # Même en cas de panne du banc, seuls les programmes du dossier unique de ce passage peuvent être arrêtés.
        foreach ($processus in Get-ProcessusEssai) {
            if (-not $processus.WaitForExit(3000)) {
                Stop-ChuteOuVeilleur $processus
            }
        }
        Wait-Condition 'fin des programmes de cet essai' { -not (Get-ProcessusEssai) } 10
    }
}

function Stop-ChuteOuVeilleur([Diagnostics.Process]$Processus) {
    $actuel = Get-Process -Id $Processus.Id -ErrorAction Ignore
    if ($actuel -and $actuel.StartTime -eq $Processus.StartTime -and $actuel.Path -eq $Processus.Path) {
        $Processus.Kill()
        $null = $Processus.WaitForExit(5000)
    }
}

$ancienne = Get-VersionLocale $Avant
$version = Get-VersionLocale $Apres
if ([version]$ancienne -ge [version]$version) { throw 'La seconde version doit être plus récente.' }
$admin = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
if ($AttenteReelle -and $admin) { throw 'Récif ne se remplace pas automatiquement avec les droits administrateur.' }
$temporaire = [IO.Directory]::CreateTempSubdirectory('recif-repetition-').FullName
try {
    $offre = (New-Item -ItemType Directory -Path (Join-Path $temporaire 'offre')).FullName
    Copy-Item -LiteralPath $Apres -Destination (Join-Path $offre 'recif.exe')
    $compagnon = Join-Path $offre 'AppxManifest.xml'
    Copy-Item -LiteralPath "$PSScriptRoot/../../packaging/AppxManifest.xml" -Destination $compagnon
    & python -I "$PSScriptRoot/signer.py" $offre $version
    if ($LASTEXITCODE) { throw "La signature d'essai a échoué" }
    # La source locale ne passe pas par WinHTTP. Même si la source est marquée, la copie
    # puis la décompression doivent donner un programme sans flux Zone.Identifier.
    Set-Content -LiteralPath (Join-Path $offre 'recif.exe.xz') -Stream Zone.Identifier -Value '[ZoneTransfer]', 'ZoneId=3'
    if ($AttenteReelle) {
        Test-Repetition 'attente'
        Write-Host "$ancienne → $version : échange automatique et arrêt propre vérifiés, nouvelle version conservée."
        return
    }
    $signature = Join-Path $offre 'recif.json.minisig'
    $originale = [IO.File]::ReadAllBytes($signature)
    Set-Content -LiteralPath $signature -Value 'signature illisible'
    Test-Repetition 'signature'
    Write-Host "Signature invalide refusée."
    [IO.File]::WriteAllBytes($signature, $originale)
    $archive = "$compagnon.xz"
    $octets = [IO.File]::ReadAllBytes($archive)
    $octets[0] = $octets[0] -bxor 1
    [IO.File]::WriteAllBytes($archive, $octets)
    Test-Repetition 'altere'
    Write-Host 'Fichier modifié après signature refusé.'
    $octets[0] = $octets[0] -bxor 1
    [IO.File]::WriteAllBytes($archive, $octets)
    foreach ($cas in 'tenu', 'morte', 'trois-chutes') {
        Test-Repetition $cas
        Write-Host "$ancienne → $version ($cas) : retour vérifié."
    }
} finally {
    if ([IO.Path]::GetDirectoryName($temporaire) -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -and
        (Split-Path -Leaf $temporaire) -like 'recif-repetition-*') {
        Remove-Item -LiteralPath $temporaire -Recurse -Force
    }
}
