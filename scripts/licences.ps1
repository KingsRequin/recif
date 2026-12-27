# Écrit LICENCES-TIERCES.md : ce que portent recif.exe, recif-porte.exe et la DLL du menu, d'où ça vient, et le texte
# de chaque licence. La liste vient de `cargo tree`, pour Windows et pour ces trois programmes : ni les paquets d'essai,
# ni ceux qui ne servent qu'à compiler.
#   .\scripts\licences.ps1              l'écrit
#   .\scripts\licences.ps1 -Verifier    échoue si le fichier du dépôt n'est plus celui-là
# Un paquet sous une licence hors de $Admises, ou dont le texte ne se trouve pas, arrête tout : rien n'est écrit. Un paquet
# publié sans son texte le prend dans outils\licences (le fichier de son dépôt, à la version liée).
# Un paquet peut reprendre du code d'un autre projet : ses fichiers de licence rangés plus bas se citent aussi, et un auteur nommé dans
# un en-tête, absent du texte du paquet, arrête tout tant qu'aucune règle d'outils\licences\avis.tsv n'en dit la suite :
#   ligne            citer son avis : la licence est celle du paquet, ou une dont le texte est déjà là
#   en-tête          citer tout le commentaire, qui porte sa propre licence
#   <fichier>        citer ce fichier d'outils\licences (son en-tête renvoie à un texte que le paquet n'a pas)
#   écarté           ne rien citer (le fichier n'est pas dans ce qu'on compile)
# Pour éprouver le script : `-Arbre <fichier>` remplace la sortie de `cargo tree`, `-Paquets <dossier>` donne d'autres paquets
# (<nom>-<version>), `-Avis <fichier>` d'autres règles, `-NonPubliable <raison>` une autre réponse que celle de lecteur-mpv.ps1.
#Requires -Version 7
param([switch]$Verifier, [string]$Arbre, [string]$Sortie, [string]$Paquets, [string]$Avis, [string]$NonPubliable)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$textes = Join-Path $repo 'outils\licences'
. (Join-Path $PSScriptRoot 'lecteur-mpv.ps1')
if (-not $PSBoundParameters.ContainsKey('NonPubliable')) { $NonPubliable = $MpvNonPubliable }
if (-not $Avis) { $Avis = Join-Path $textes 'avis.tsv' }
if (-not $Sortie) { $Sortie = Join-Path $repo 'LICENCES-TIERCES.md' }

# Les licences qui vont avec Récif, la préférée d'abord : d'un « A OR B », la première est retenue. Aucune GPL : UnRAR ne va
# avec aucune d'elles.
$Admises = @(
    'MIT', 'ISC', 'BSD-2-Clause', 'BSD-3-Clause', 'Zlib', '0BSD', 'BSL-1.0', 'MIT-0', 'Apache-2.0', 'Unlicense', 'CC0-1.0',
    'Unicode-3.0', 'MPL-2.0', 'LicenseRef-Slint-Royalty-free-2.0'
)
# Le nom des fichiers qui portent une licence qu'on peut ne pas retenir.
$Marques = @{
    'MIT' = 'MIT(?!-?0)'; 'Apache-2.0' = 'APACHE'; 'Zlib' = 'ZLIB'; '0BSD' = '0BSD'; 'MIT-0' = 'MIT-?0'; 'Unlicense' = 'UNLICENSE'
    'CC0-1.0' = 'CC0'
}
# Des mots de chaque texte : un paquet sous une licence ne se cite pas par le texte d'une autre.
$Preuves = @{
    'MIT' = 'Permission is hereby granted, free of charge'; 'ISC' = 'Permission to use, copy, modify, and/or distribute'
    'BSD-2-Clause' = 'Redistribution and use in source and binary forms'; 'BSD-3-Clause' = 'Neither the name of'
    'Zlib' = 'This software is provided ''as-is'''; '0BSD' = 'Permission to use, copy, modify, and/or distribute'
    'BSL-1.0' = 'Boost Software License'; 'MIT-0' = 'Permission is hereby granted, free of charge'; 'Apache-2.0' = 'Apache License'
    'Unlicense' = 'released into the public domain'; 'CC0-1.0' = 'CC0 1.0 Universal'; 'Unicode-3.0' = 'UNICODE LICENSE V3'
    'MPL-2.0' = 'Mozilla Public License'; 'LicenseRef-Slint-Royalty-free-2.0' = 'Slint Royalty-free Desktop'
}

# Le rang de l'expression SPDX `$Mots` à partir de `$script:i`, et les licences à suivre ; rien si aucune ne va.
function Read-Ou([string[]]$Mots) {
    $choix = @(Read-Et $Mots)
    while ($script:i -lt $Mots.Count -and $Mots[$script:i] -in 'OR', '/') {
        $script:i++
        $autre = @(Read-Et $Mots)
        if (-not $choix.Count -or ($autre.Count -and (Get-Rang $autre) -lt (Get-Rang $choix))) { $choix = $autre }
    }
    $choix
}
function Read-Et([string[]]$Mots) {
    $tout = @(Read-Licence $Mots)
    $manque = -not $tout.Count
    while ($script:i -lt $Mots.Count -and $Mots[$script:i] -eq 'AND') {
        $script:i++
        $suite = @(Read-Licence $Mots)
        $manque = $manque -or -not $suite.Count
        $tout += $suite
    }
    if (-not $manque) { $tout }
}
function Read-Licence([string[]]$Mots) {
    if ($script:i -ge $Mots.Count) { return }
    $mot = $Mots[$script:i++]
    if ($mot -eq '(') {
        Read-Ou $Mots
        $script:i++
        return
    }
    # Une exception ajoute des droits, mais son texte serait à citer : aucun paquet lié n'en a.
    if ($script:i -lt $Mots.Count -and $Mots[$script:i] -eq 'WITH') {
        $script:i += 2
        return
    }
    if ($mot -cin $Admises) { $mot }
}
function Get-Rang([string[]]$Licences) { ($Licences | ForEach-Object { $Admises.IndexOf($_) } | Measure-Object -Maximum).Maximum }
function Select-Licence([string]$Expression) {
    $script:i = 0
    $mots = @([regex]::Matches($Expression, '[()/]|[^\s()/]+') | ForEach-Object Value)
    @(Read-Ou $mots) | Select-Object -Unique
}

function Read-Texte([string]$Fichier) { ([IO.File]::ReadAllText($Fichier) -replace "`r`n?", "`n").Trim("`n", ' ', [char]0xFEFF) }

# Les fichiers à citer pour un paquet : ses licences, moins celles qu'on ne retient pas, et ses mentions d'auteurs.
function Get-FichiersDeLicence([string]$Nom, [string]$Dossier, [string[]]$Retenues) {
    # Ceux de Slint ont un texte par licence, nommé comme elle.
    $rangees = Join-Path $Dossier 'LICENSES'
    if (Test-Path -LiteralPath $rangees) { return $Retenues | ForEach-Object { Get-Item (Join-Path $rangees "$_.*") } }
    $tous = @(Get-ChildItem -LiteralPath $Dossier -File |
            Where-Object { $_.Name -match '(?i)licen[sc]e|copying|copyright|notice|authors' -and $_.Extension -notin '.rs', '.spdx' })
    $garde = @($tous | Where-Object {
            $fichier = $_.BaseName
            $porte = @($Marques.Keys | Where-Object { $fichier -match "(?i)$($Marques[$_])" })
            -not $porte.Count -or @($porte | Where-Object { $_ -in $Retenues }).Count
        })
    if (@($garde | Where-Object Name -Match '(?i)licen[sc]e|copying').Count) { return $garde | Sort-Object Name }
    foreach ($essai in $Nom, ($Nom -split '_')[0]) {
        $fourni = Join-Path $textes "$essai.txt"
        if (Test-Path -LiteralPath $fourni) { return @(Get-Item -LiteralPath $fourni) + $garde }
    }
}

# Ce qui ne se compile pas dans Récif : essais, exemples, documentation.
$HorsDuProgramme = '^(tests?|benches|examples?|docs?|fuzz)/|(^|/)tests?(\.rs$|/)'
# « Copyright (c) 2014 Untel », en tête d'une ligne de commentaire ou de texte. Une chaîne de caractères ne compte pas.
$Avertit = [regex]::new('(?im)^[ \t/*!#]*(?:[a-z]+ ){0,3}copyright[ \t]*(?:\(c\)|©|\d{4})[^\r\n]*', 'Compiled')

function Get-Comparable([string]$Texte) { ($Texte.ToLowerInvariant() -replace '[^\p{L}\p{N}]+', ' ').Trim() }
# Qui est nommé : l'avis sans ses dates ni ses formules.
function Get-Titulaire([string]$Ligne) {
    Get-Comparable ($Ligne -replace '(?i)^.*?copyright|\(c\)|©|all rights reserved.*|see the .*|\b\d{4}\b|\b\d{1,2}/(?=\d{4})' -replace '(?i)^[\W\d]*(by|the) ')
}
function Remove-Marques([string]$Ligne) { $Ligne -replace '^\s*(//[/!]*|/?\*+/?|#+)? ?' -replace '\s*\*/\s*$' }

# Le commentaire de `$Lignes` qui contient la ligne `$Rang`, sans ses marques.
function Get-Commentaire([string[]]$Lignes, [int]$Rang) {
    $debut = $fin = $Rang
    if ($Lignes[$Rang] -match '^\s*//') {
        $dedans = { param($l) $l -match '^\s*//(?![/!])' -or -not $l.Trim() }
        while ($debut -and (& $dedans $Lignes[$debut - 1])) { $debut-- }
        while ($fin + 1 -lt $Lignes.Count -and (& $dedans $Lignes[$fin + 1])) { $fin++ }
    } else {
        while ($debut -and $Lignes[$debut] -notmatch '/\*') { $debut-- }
        while ($fin + 1 -lt $Lignes.Count -and $Lignes[$fin] -notmatch '\*/') { $fin++ }
    }
    (($Lignes[$debut..$fin] | ForEach-Object { (Remove-Marques $_).TrimEnd() }) -join "`n").Trim("`n")
}

$regles = @(Import-Csv -LiteralPath $Avis -Delimiter "`t" -Encoding utf8)
foreach ($regle in $regles) {
    if (-not ($regle.paquet -and $regle.titulaire -and $regle.suite -and $regle.pourquoi)) { throw "$Avis : règle incomplète ($($regle.paquet) $($regle.titulaire))" }
}
$servies = [Collections.Generic.HashSet[object]]::new()
function Get-Regle([string]$Nom, [string]$Quoi) {
    $regle = $regles | Where-Object { $Nom -like $_.paquet -and (Get-Comparable $Quoi).Contains((Get-Comparable $_.titulaire)) } | Select-Object -First 1
    if ($regle) { $null = $servies.Add($regle) }
    $regle
}

# Ce que le paquet reprend d'ailleurs : `Textes` à citer avec lui, `Avis` à citer en une ligne. `$Cite` est son texte à lui.
function Get-Repris([string]$Nom, [string]$Dossier, [string]$Cite) {
    $textesRepris = [Collections.Generic.List[string]]::new()
    $avis = [ordered]@{}
    # Le texte d'UnRAR est en tête des textes.
    $fichiers = [IO.Directory]::EnumerateFiles($Dossier, '*', 'AllDirectories') |
        ForEach-Object { [IO.Path]::GetRelativePath($Dossier, $_).Replace('\', '/') } | Where-Object { $_ -notmatch $HorsDuProgramme }
    [string[]]$fichiers = @($fichiers)
    [Array]::Sort($fichiers, [StringComparer]::Ordinal)
    $entier = Get-Comparable $Cite
    foreach ($fichier in $fichiers) {
        $chemin = Join-Path $Dossier $fichier
        $extension = [IO.Path]::GetExtension($fichier)
        if ($fichier -match '/' -and $fichier -notlike 'LICENSES/*' -and $extension -ne '.rs' -and
            [IO.Path]::GetFileName($fichier) -match '(?i)licen[sc]e|copying|copyright|notice') {
            $regle = Get-Regle $Nom $fichier
            if ($regle.suite -ne 'écarté') { $textesRepris.Add((Read-Texte $chemin)) }
            continue
        }
        if ($extension -notin '.rs', '.c', '.h', '.cpp', '.hpp', '.slint') { continue }
        $lu = [IO.File]::ReadAllText($chemin)
        if (-not $lu.Contains('copyright', 'OrdinalIgnoreCase')) { continue }
        foreach ($trouve in $Avertit.Matches($lu)) {
            $titulaire = Get-Titulaire $trouve.Value
            if (-not $titulaire -or $entier.Contains($titulaire)) { continue }
            $regle = Get-Regle $Nom $titulaire
            if (-not $regle) {
                $refus.Add("$Nom $version : $fichier nomme un auteur que son texte ne cite pas ($(Remove-Marques $trouve.Value)) : outils\licences\avis.tsv")
                $entier += " $titulaire"
                continue
            }
            switch ($regle.suite) {
                'écarté' { }
                'ligne' { if (-not $avis.Contains($titulaire)) { $avis[$titulaire] = (Remove-Marques $trouve.Value) -replace ' See the.*' } }
                'en-tête' {
                    $rang = [regex]::Matches($lu.Substring(0, $trouve.Index), "`n").Count
                    $textesRepris.Add((Get-Commentaire ($lu -split "`r?`n") $rang))
                }
                default { $textesRepris.Add((Read-Texte (Join-Path $textes $regle.suite))) }
            }
        }
    }
    @{ Textes = @($textesRepris | Select-Object -Unique); Avis = @($avis.Values) }
}

Push-Location -LiteralPath $repo
try {
    $lignes = if ($Arbre) { Get-Content -LiteralPath $Arbre } else {
        cargo tree --offline --locked --target x86_64-pc-windows-msvc --prefix none -e 'normal,no-proc-macro' `
            -p recif -p recif-porte -p recif-menu -f '{p}|{l}'
        if ($LASTEXITCODE) { throw 'cargo tree a échoué' }
    }
    $connus = @{}
    foreach ($paquet in (cargo metadata --offline --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json).packages) {
        $connus["$($paquet.name) $($paquet.version)"] = Split-Path -Parent $paquet.manifest_path
    }
    if ($Paquets) { Get-ChildItem -LiteralPath $Paquets -Directory | ForEach-Object { $connus[$_.Name -replace '-(?=\d)', ' '] = $_.FullName } }
    # Le texte de la bibliothèque standard est tenu à la main, d'après celui de la chaîne d'outils : il se relit quand celui-ci change.
    $duRust = Join-Path (rustc --print sysroot) 'share\doc\rust\COPYRIGHT-library.html'
    $lue = if (Test-Path -LiteralPath $duRust) { (Get-FileHash -LiteralPath $duRust -Algorithm SHA256).Hash }
} finally { Pop-Location }
$stdRust = Read-Texte (Join-Path $textes 'rust-std.txt')
if (-not $lue -or -not $stdRust.Contains($lue, 'OrdinalIgnoreCase')) {
    throw "Rust a changé de licences : relire $duRust, puis outils\licences\rust-std.txt et l'empreinte qu'il porte ($lue)"
}

$refus = [Collections.Generic.List[string]]::new()
$rangees = [Collections.Generic.List[string]]::new()
# Le même texte, à la mise en page près, ne se cite qu'une fois.
$cites = [ordered]@{}
$releves = [Collections.Generic.List[string]]::new()
$vus = [Collections.Generic.HashSet[string]]::new()
[string[]]$triees = $lignes | ForEach-Object { $_ -replace ' \(\*\)', '' } | Where-Object { $_ } | Select-Object -Unique
# Le même ordre sur tous les PC.
[Array]::Sort($triees, [StringComparer]::Ordinal)
foreach ($ligne in $triees) {
    if ($ligne -notmatch '^(?<nom>\S+) v(?<version>\S+)(?<chemin> \(.+\))?\|(?<licence>.*)$') { throw "ligne inattendue : $ligne" }
    $nom, $version, $licence = $Matches.nom, $Matches.version, $Matches.licence
    $ici = $Matches.chemin
    # Les paquets de Récif, sous sa licence. Un autre pris dans le dépôt (softbuffer) se cite comme les autres.
    if ($ici -and ($nom -eq 'recif' -or $nom -like 'recif-*')) { continue }
    if (-not $vus.Add("$nom $version")) { continue }
    $retenues = @(Select-Licence $licence)
    if (-not $retenues.Count) {
        $refus.Add("$nom $version : licence inconnue ou refusée ($(if ($licence) { $licence } else { 'aucune' }))")
        continue
    }
    $dossier = $connus["$nom $version"]
    $fichiers = @(if ($dossier) { Get-FichiersDeLicence $nom $dossier $retenues })
    if (-not $fichiers.Count) {
        $refus.Add("$nom $version : le texte de sa licence manque (outils\licences\$nom.txt)")
        continue
    }
    $source = "https://crates.io/crates/$nom/$($version -replace '\+', '%2B')"
    $note = if ($ici) { ", modifié (``crates/$(Split-Path -Leaf $dossier)``)" }
    $rangees.Add("| ``$nom`` | $version | $licence | $($retenues -join ' et ') | [source]($source)$note |")
    $texte = ($fichiers | ForEach-Object { Read-Texte $_.FullName }) -join "`n`n"
    $cle = $texte -replace '\s+', ' '
    $faux = @($retenues | Where-Object { -not $cle.Contains($Preuves[$_], 'OrdinalIgnoreCase') })
    if ($faux.Count) {
        $refus.Add("$nom $version : son texte n'est pas celui de $($faux -join ', ') ($($fichiers.Name -join ', '))")
        continue
    }
    $repris = Get-Repris $nom $dossier $texte
    if ($repris.Textes.Count) {
        $texte = @($texte) + $repris.Textes -join "`n`n----`n`n"
        $cle = $texte -replace '\s+', ' '
    }
    if ($repris.Avis.Count) { $releves.Add("$nom $version`n  $($repris.Avis -join "`n  ")") }
    if (-not $cites.Contains($cle)) { $cites[$cle] = @{ Paquets = [Collections.Generic.List[string]]::new(); Texte = $texte } }
    $cites[$cle].Paquets.Add("$nom $version")
}
if (-not $Arbre) {
    foreach ($regle in $regles | Where-Object { -not $servies.Contains($_) }) { $refus.Add("$($regle.paquet) $($regle.titulaire) : règle d'avis.tsv qui ne sert plus") }
}
if ($refus.Count) { throw "Licences à régler :`n  $($refus -join "`n  ")" }

$unrar = Join-Path ($connus.GetEnumerator() | Where-Object Key -Like 'unrar_sys *').Value 'vendor\unrar'
$dUnrar = [IO.File]::ReadAllText((Join-Path $unrar 'version.hpp'))
$dUnrar = "$([regex]::Match($dUnrar, 'RARVER_MAJOR\s+(\d+)').Groups[1].Value).$([regex]::Match($dUnrar, 'RARVER_MINOR\s+(\d+)').Groups[1].Value)"
$deSlint = ($connus.Keys -like 'slint *' -split ' ')[1]
$deLucide = @(Get-ChildItem -LiteralPath (Join-Path $repo 'app\icones\lucide') -Filter '*.svg' | ForEach-Object {
        if ([IO.File]::ReadAllText($_.FullName) -match 'lucide-static v([\d.]+)') { $Matches[1] }
    } | Select-Object -Unique) -join ', '

# Le lecteur vidéo : publié avec ses sources, absent, ou d'une licence qui ne se distribue pas (`$MpvNonPubliable`).
$lecteur = if (-not $NonPubliable) {
    @"
Les vidéos se lisent par ``libmpv`` (mpv, FFmpeg et leurs bibliothèques), qui n'est pas dans ces programmes : c'est un fichier
à part, ``$NomMpv``, posé à côté de ``recif.exe`` et chargé à la première vidéo. Elle est publiée sous la LGPL : ses fichiers
sous la 2.1 ou ultérieure, et l'ensemble, qui contient aussi du code sous Apache 2.0, sous la 3. Sa propre Release donne ses
licences (``$($NomMpv -replace '\.dll$')-licences.txt``), toutes ses sources et la recette qui la refait (``outils/lecteur``). Vous pouvez
la remplacer par votre propre version, sous le même nom : Récif la charge sans la comparer à la sienne. Une version de Récif
qui change de libmpv change ce nom : la vôtre reste, à remettre sous le nouveau. Sans ce fichier, Récif marche, la vidéo exceptée.
"@
} else {
    @"
Cette version de Récif est publiée sans lecteur vidéo : elle marche, la vidéo exceptée. Récif sait lire les vidéos par une
``libmpv`` (mpv, FFmpeg et leurs bibliothèques) posée à côté de ``recif.exe`` sous le nom ``$NomMpv`` ; ce fichier n'est ni dans
ces programmes, ni distribué avec eux.$(if ($NonPubliable -ne 'aucune') { " Celle dont se sert l'auteur ne peut pas l'être : $NonPubliable." })
"@
}
$corps = [Text.StringBuilder]::new()
function Add-Ligne([string]$Ligne = '') { $null = $corps.Append($Ligne).Append("`n") }
function Add-Texte([string]$Titre, [string]$Texte) {
    # Une clôture plus longue que toutes celles du texte.
    $cloture = '````'
    while ($Texte.Contains($cloture)) { $cloture += '`' }
    Add-Ligne "### $Titre"
    Add-Ligne
    Add-Ligne "${cloture}text"
    Add-Ligne $Texte
    Add-Ligne $cloture
    Add-Ligne
}

Add-Ligne @"
# Licences tierces

Récif est sous licence MIT (``LICENSE``). ``recif.exe``, ``recif-porte.exe`` et la DLL du menu du clic droit portent aussi le
travail d'autres auteurs, cité ici avec le texte de ses licences. Ce fichier est écrit par ``scripts/licences.ps1``.

## En dehors des paquets Rust

| Quoi | Licence | Où |
| --- | --- | --- |
| Slint $deSlint | Slint Royalty-free 2.0 | l'interface : Made with Slint, <https://slint.dev> |
| UnRAR $dUnrar | UnRAR | lire les archives RAR |
| Pictogrammes Lucide $deLucide | ISC, et MIT pour ceux de Feather | ``app/icones`` ; ceux de ``lucide-fin`` ont un trait plus fin |
| Police KingsRequin | OFL 1.1 | ``app/polices`` |
| Police Cascadia Mono | OFL 1.1 | ``app/polices`` |
| Syntaxes de bat et de Sublime Text | plusieurs, citées à la fin | colorer le code |
| Bibliothèque standard de Rust | MIT ou Apache-2.0 | les trois programmes |

UnRAR ne sert qu'à lire : son code ne peut pas servir à refaire le programme RAR ni sa compression, comme le dit le
deuxième paragraphe de sa licence, plus bas.

Les paquets ``symphonia`` sont sous MPL 2.0 et pris tels quels : le code source de chacun est à l'adresse de sa ligne, dans
la version exacte qu'on a compilée.

### Le lecteur vidéo

$lecteur

This software is based in part on the work of the Independent JPEG Group.

## Les paquets Rust

« Retenue » : la licence que Récif suit, quand le paquet en propose plusieurs.

| Paquet | Version | Licence | Retenue | Origine |
| --- | --- | --- | --- | --- |
"@.Replace("`r`n", "`n")
foreach ($rangee in $rangees) { Add-Ligne $rangee }
Add-Ligne
Add-Ligne '## Les textes'
Add-Ligne
Add-Texte 'UnRAR' (Read-Texte (Join-Path $unrar 'license.txt'))
Add-Texte 'UnRAR : remerciements et licence BSD de sa somme de contrôle' (Read-Texte (Join-Path $unrar 'acknow.txt'))
Add-Texte 'Lucide' (Read-Texte (Join-Path $repo 'app\icones\LICENCE-LUCIDE.txt'))
Add-Texte 'Feather, dont viennent des pictogrammes de Lucide' (Read-Texte (Join-Path $textes 'feather.txt'))
Add-Texte 'KingsRequin' (Read-Texte (Join-Path $repo 'app\polices\KingsRequin-OFL.txt'))
Add-Texte 'Cascadia Mono' (Read-Texte (Join-Path $repo 'app\polices\CascadiaMono-OFL.txt'))
Add-Texte 'Bibliothèque standard de Rust' $stdRust
foreach ($cite in $cites.Values) { Add-Texte ($cite.Paquets -join ', ') $cite.Texte }
if ($releves.Count) { Add-Texte "Autres auteurs nommés dans les sources, sous la licence du paquet ou l'une de celles citées ici" ($releves -join "`n") }
if (-not $NonPubliable) {
    Add-Texte 'mpv et FFmpeg : LGPL 2.1' (Read-Texte (Join-Path $textes 'LGPL-2.1.txt'))
    Add-Texte 'La libmpv entière : LGPL 3' (Read-Texte (Join-Path $textes 'LGPL-3.0.txt'))
    Add-Texte 'La GPL 3, que la LGPL 3 complète (elle ne s''applique pas à Récif)' (Read-Texte (Join-Path $textes 'GPL-3.0.txt'))
}
$syntaxes = Read-Texte (Join-Path $repo 'crates\recif-apercu\licences-syntaxes.md')
$null = $corps.Append(($syntaxes -replace '\A# ', '## ')).Append("`n")

$ecrit = $corps.ToString()
if ($Verifier) {
    $ancien = if (Test-Path -LiteralPath $Sortie) { [IO.File]::ReadAllText($Sortie) -replace "`r`n", "`n" }
    if ($ancien -cne $ecrit) { throw 'LICENCES-TIERCES.md n''est plus à jour : lancer .\scripts\licences.ps1' }
    Write-Host "LICENCES-TIERCES.md est à jour : $($rangees.Count) paquets."
} else {
    [IO.File]::WriteAllText($Sortie, $ecrit)
    Write-Host "$Sortie : $($rangees.Count) paquets, $($cites.Count) textes, $([Text.Encoding]::UTF8.GetByteCount($ecrit)) octets."
}
