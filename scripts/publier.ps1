# Vérifie le brouillon de Release que la CI a fait, le signe sur ce PC (R3014) et, avec `-Publier` seulement, l'ouvre à tous.
#   .\scripts\publier.ps1 -Version 0.2.0 -Signeur <script> [-Cle usuelle] [-SecondeCle secours] [-Regardes <liste>] [-Publier]
#
# Dans l'ordre, et tout refus arrête avant la signature :
#   1. l'étiquette v<version> est dans ce dépôt, et la Release est encore un brouillon ;
#   2. ses fichiers sont ceux de SHA256SUMS, ni plus ni moins, et GitHub atteste que release.yml a fait ces sommes, depuis ce
#      commit : un brouillon modifié après la CI n'a plus cette attestation, même ses sommes refaites ;
#   3. recif.exe vient de ce commit, sous RECIF_PUBLIE, et les archives contiennent les fichiers du manifeste ;
#   4. la garde (publiable.ps1) passe sur les notes, et sur tout ce qui se télécharge ou se pose ;
#   5. chaque version déjà publiée connaît l'une des clés qui signent (R3196) ;
#   6. le recif.exe du brouillon relit la version signée, comme le fera celui de quelqu'un d'autre.
# Sans `-Publier`, la signature s'efface alors : signer vaut publier (R3195), et rien n'a changé chez GitHub.
#
# `-Signeur` : un script appelé avec le chemin de recif.json et le nom d'une clé, qui écrit sur sa sortie les quatre lignes
# d'une signature de minisign. Aucune clé ne passe par ici. Les essais y mettent outils\essai-maj\signer.py, dont un Récif
# publié refuse les clés. `-SecondeCle`, après un changement de clé : la neuve d'abord, puis celle de secours, qui ne change jamais.
# `-Regardes` : des lignes à ajouter à publiable\regardes.txt, pour les fichiers de cette version seule.
# Chaque chemin part de la racine examinée. Par exemple, le même fichier porte deux noms à inscrire :
# compagnons/0.2.0/recif_menu.dll et recif-0.2.0.zip!compagnons/0.2.0/recif_menu.dll.
#Requires -Version 7
param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory)][string]$Signeur,
    [string]$Cle = 'usuelle',
    [string]$SecondeCle,
    [string]$Regardes,
    [string]$Expertise,
    [switch]$Publier
)

$ErrorActionPreference = 'Stop'
# Ce que gh écrit est en UTF-8.
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
. (Join-Path $PSScriptRoot 'publication.ps1')
$Depot = Split-Path -Parent $PSScriptRoot
$etiquette = "v$Version"
$source = Get-Content -LiteralPath (Join-Path $Depot 'crates\recif-pose\src\source\github.rs') -Raw
if ($source -notmatch 'const DEPOT: &str = "([^"]+)"') { throw 'github.rs ne dit pas le dépôt' }
$chezNous = $Matches[1]
$Manifeste = 'recif.json'
$Signature = 'recif.json.minisig'

# Une demande à GitHub ; un échec arrête tout.
function Invoke-GitHub([string[]]$Mots) {
    $dit = & gh @Mots
    if ($LASTEXITCODE) { throw "gh $($Mots[0]) $($Mots[1]) a échoué" }
    return $dit
}

function Get-Brouillon {
    $lue = Invoke-GitHub 'release', 'view', $etiquette, '-R', $chezNous, '--json', 'isDraft,tagName,name,body,assets' | Out-String | ConvertFrom-Json
    if ($lue.tagName -ne $etiquette -or -not $lue.isDraft) { throw "$etiquette n'est pas un brouillon : rien ne se change dans une version publiée" }
    return $lue
}

# L'endroit d'une clé et d'une signature où minisign met le numéro de la clé.
function Get-NumeroDeCle([string]$Base64) { [Convert]::ToHexString([Convert]::FromBase64String($Base64)[2..9]) }

# Les numéros des deux clés que croit cette version publiée.
function Get-ClesDe([string]$Publiee) {
    $texte = & git -C $Depot show "${Publiee}:crates/recif-pose/src/cles.rs" | Out-String
    if ($LASTEXITCODE) { throw "l'étiquette $Publiee n'est pas dans ce dépôt : git fetch --tags" }
    if ($texte -notmatch '(?s)const VRAIES: \[Cle; 2\] = \[(.*?)\];') { throw "$Publiee : ses clés ne se lisent pas" }
    [regex]::Matches($Matches[1], 'Cle\("([^"]+)"\)') | ForEach-Object { Get-NumeroDeCle $_.Groups[1].Value }
}

$commit = & git -C $Depot rev-parse --verify "$etiquette^{commit}" 2>$null
if ($LASTEXITCODE -or -not $commit) { throw "l'étiquette $etiquette n'est pas dans ce dépôt" }
$brouillon = Get-Brouillon

$ici = Join-Path $Depot "target\publier-$PID"
$recu = Join-Path $ici 'recu'
$pose = Join-Path $ici 'pose'
try {
    New-Item -ItemType Directory $recu, $pose | Out-Null
    $null = Invoke-GitHub 'release', 'download', $etiquette, '-R', $chezNous, '-D', $recu
    # Celle d'un envoi coupé : elle se refait.
    Remove-Item -LiteralPath (Join-Path $recu $Signature) -Force -ErrorAction Ignore
    Assert-Sommes $recu
    $null = Invoke-GitHub 'attestation', 'verify', (Join-Path $recu $Sommes), '-R', $chezNous, '--signer-workflow', "$chezNous/.github/workflows/release.yml", '--source-digest', $commit, '--source-ref', "refs/tags/$etiquette", '--deny-self-hosted-runners'

    # Les archives se comparent au manifeste : ce qui s'y télécharge à la main est ce que Récif pose de lui-même.
    foreach ($zip in Get-ChildItem -LiteralPath $recu -Filter '*.zip') { [IO.Compression.ZipFile]::ExtractToDirectory($zip.FullName, $pose) }
    $promis = @{}
    foreach ($fichier in (Get-Content -LiteralPath (Join-Path $recu $Manifeste) -Raw | ConvertFrom-Json).fichiers) { $promis[$fichier.nom] = $fichier.sha256 }
    foreach ($fichier in Get-ChildItem -LiteralPath $pose -Recurse -File -Force) {
        if ($fichier.Name -in 'LICENSE', 'LICENCES-TIERCES.md') { continue }
        if ((Get-FileHash -LiteralPath $fichier.FullName -Algorithm SHA256).Hash -ne $promis[$fichier.Name]) {
            throw "$($fichier.Name), dans une archive, n'est pas celui du manifeste"
        }
        $promis.Remove($fichier.Name)
    }
    if ($promis.Count) { throw "il manque $($promis.Keys -join ', ') dans les archives" }
    if (-not (Test-Path -LiteralPath (Join-Path $recu "Recif-Setup-$Version.exe"))) { throw 'il manque l''installeur' }
    $exe = Join-Path $pose 'recif.exe'
    Assert-ExePublie $exe $commit
    if (Test-Release $exe $recu $Version) { throw 'le brouillon est déjà signé' }

    # La garde n'ouvre pas les .xz, qui viennent d'être relus octet pour octet : elle lit ce qu'ils contiennent.
    $aRegarder = Join-Path $ici 'a-regarder'
    New-Item -ItemType Directory $aRegarder | Out-Null
    Get-ChildItem -LiteralPath $recu -File | Where-Object Extension -NE '.xz' | Copy-Item -Destination $aRegarder
    $notes = Join-Path $ici 'notes.md'
    [IO.File]::WriteAllText($notes, "$($brouillon.name)`n`n$($brouillon.body)`n")
    $liste = Join-Path $ici 'regardes.txt'
    $listes = @(Join-Path $PSScriptRoot 'publiable\regardes.txt'; if ($Regardes) { $Regardes }) | Where-Object { $_ -eq $Regardes -or (Test-Path -LiteralPath $_) }
    [IO.File]::WriteAllText($liste, (@($listes | ForEach-Object { [IO.File]::ReadAllText($_) }) -join "`n"))
    $garde = Join-Path $PSScriptRoot 'publiable.ps1'
    & $garde -Texte $notes
    if ($LASTEXITCODE) { throw 'la garde refuse les notes de version' }
    & $garde -Dossier $aRegarder, $pose -Regardes $liste -Expertise $Expertise
    if ($LASTEXITCODE) { throw 'la garde refuse ces fichiers : regarder chacun de ceux qu''elle dit, puis donner leurs lignes par -Regardes' }

    $publiees = @(Invoke-GitHub 'release', 'list', '-R', $chezNous, '--exclude-drafts', '--limit', '1000', '--json', 'tagName' |
            Out-String | ConvertFrom-Json | ForEach-Object tagName | Where-Object { $_ -match '^v\d+\.\d+\.\d+$' })
    $connues = @{}
    foreach ($publiee in $publiees) { $connues[$publiee] = @(Get-ClesDe $publiee) }

    # Chaque clé dit son numéro dans sa signature : il se vérifie sur un texte sans valeur, avant de signer pour de bon.
    $signeurDe = {
        param($nom, $quoi)
        $lignes = @(& $Signeur $quoi $nom | ForEach-Object { "$_".TrimEnd("`r") })
        if ($lignes.Count -ne 4) { throw "le signeur n'a pas rendu une signature pour la clé $nom" }
        $lignes
    }
    $cles = @($Cle; if ($SecondeCle) { $SecondeCle })
    if ($connues.Count) {
        $temoin = Join-Path $ici 'temoin.txt'
        [IO.File]::WriteAllText($temoin, 'Récif : quelle clé signe ?')
        $signent = @($cles | ForEach-Object { Get-NumeroDeCle (& $signeurDe $_ $temoin)[1] })
        foreach ($publiee in $publiees) {
            if (-not ($connues[$publiee] | Where-Object { $_ -in $signent })) {
                throw "$publiee ne connaît aucune des clés qui signent : elle refuserait cette version. Ajouter -SecondeCle secours"
            }
        }
    }

    $signee = Join-Path $recu $Signature
    $lignes = foreach ($nom in $cles) { & $signeurDe $nom (Join-Path $recu $Manifeste) }
    [IO.File]::WriteAllText($signee, (($lignes -join "`n") + "`n"))
    if (-not (Test-Release $exe $recu $Version)) { throw 'la signature n''est pas là' }

    if (-not $Publier) {
        Write-Host "Récif $Version est prêt : tout est vérifié, et sa signature se relit. Rien n'est parti. Pour l'ouvrir à tous : la même commande, avec -Publier."
        return
    }
    $null = Invoke-GitHub 'release', 'upload', $etiquette, $signee, '-R', $chezNous, '--clobber'
    try {
        # Le brouillon est-il encore celui qui vient d'être lu ?
        $relu = Get-Brouillon
        if (-not [string]::Equals($relu.name, $brouillon.name, [StringComparison]::Ordinal) -or
            -not [string]::Equals($relu.body, $brouillon.body, [StringComparison]::Ordinal)) {
            throw 'le titre ou les notes du brouillon ont changé depuis le passage de la garde'
        }
        $la = @{}
        foreach ($fichier in $relu.assets) { $la[$fichier.name] = "$($fichier.digest)" }
        $lus = @(Get-ChildItem -LiteralPath $recu -File)
        foreach ($fichier in $lus) {
            if ($la[$fichier.Name] -ne "sha256:$((Get-FileHash -LiteralPath $fichier.FullName -Algorithm SHA256).Hash.ToLowerInvariant())") {
                throw "$($fichier.Name) a changé dans le brouillon pendant la vérification"
            }
        }
        if ($la.Count -ne $lus.Count) { throw 'le brouillon a un fichier de plus' }
        $null = Invoke-GitHub 'release', 'edit', $etiquette, '-R', $chezNous, '--draft=false', '--latest'
    } catch {
        # Sans elle, personne ne prendrait ce qui reste là.
        try { $null = Invoke-GitHub 'release', 'delete-asset', $etiquette, $Signature, '-R', $chezNous, '--yes' } catch {
            Write-Warning "$Signature est encore dans le brouillon $etiquette : l'enlever à la main."
        }
        throw
    }
    Write-Host "Récif $Version est publié : https://github.com/$chezNous/releases/tag/$etiquette"
} finally {
    if (Test-Path -LiteralPath $ici) { Remove-Item -LiteralPath $ici -Recurse -Force }
}
