# Les essais de publiable.ps1 et de son crochet, sur des motifs inventés, dans un dépôt git temporaire. Rien ne sort du
# dossier temporaire : les envois d'essai vont à un dépôt nu posé à côté. Lancés aussi par `cargo test -p recif-porte`.
#
#   .\scripts\publiable\essais.ps1
#Requires -Version 7
param()

$ErrorActionPreference = 'Stop'
$codage = [Console]::OutputEncoding
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$garde = Join-Path (Split-Path -Parent $PSScriptRoot) 'publiable.ps1'
$banc = Join-Path ([IO.Path]::GetTempPath()) "recif-essais-publiable-$([guid]::NewGuid().ToString('N'))"
$depot = Join-Path $banc 'depot'
$distant = Join-Path $banc 'distant.git'
$listes = Join-Path $banc 'listes'
$null = New-Item -ItemType Directory $depot, $listes
$utf8 = [Text.UTF8Encoding]::new($false)
$ratees = [Collections.Generic.List[string]]::new()
$faites = 0

# La configuration git de l'utilisateur (nom, crochets, signature) n'entre pas dans les essais.
function Poser-Variable([string]$Nom, $Valeur) {
    if ($null -eq $Valeur) { Remove-Item "env:$Nom" -ErrorAction Ignore } else { Set-Item "env:$Nom" $Valeur }
}
$avant = @{}
$aMoi = @{ GIT_CONFIG_GLOBAL = (Join-Path $banc 'gitconfig'); GIT_CONFIG_NOSYSTEM = '1'; RECIF_MOTIFS = $null
    GIT_DIR = $null; GIT_WORK_TREE = $null; GIT_INDEX_FILE = $null }
foreach ($nom in $aMoi.Keys) {
    $avant[$nom] = [Environment]::GetEnvironmentVariable($nom)
    Poser-Variable $nom $aMoi[$nom]
}

function Assert([string]$Quoi, [bool]$Vrai, [string]$Dit = '') {
    $script:faites++
    if ($Vrai) { Write-Host "ok      $Quoi" } else {
        Write-Host "FAILED  $Quoi`n$Dit"
        $script:ratees.Add($Quoi)
    }
}
function Octets([string]$Nom, [byte[]]$Contenu, [string]$Racine = $depot) {
    $chemin = Join-Path $Racine $Nom
    $null = New-Item -ItemType Directory -Force (Split-Path -Parent $chemin)
    [IO.File]::WriteAllBytes($chemin, $Contenu)
}
function Texte([string]$Nom, [string]$Contenu, [string]$Racine = $depot) { Octets $Nom $utf8.GetBytes($Contenu) $Racine }
function Lancer-Git { $dit = git.exe -C $depot @args 2>&1; if ($LASTEXITCODE) { throw "git $args : $dit" }; $dit }
function Commit([string]$Message) { $null = Lancer-Git add -A; $null = Lancer-Git commit -q --allow-empty -m $Message }

# Ce que rend la garde : son code, et tout ce qu'elle dit. Jamais un motif n'y paraît : chaque appel le vérifie.
function Garde([hashtable]$Options) {
    $tout = @{ Motifs = "$listes/motifs.txt"; Permis = "$listes/permis.txt"; Regardes = "$listes/regardes.txt" } + $Options
    if (-not $tout.Contains('Dossier') -and -not $tout.Contains('Texte') -and -not $tout.Contains('Depot')) { $tout.Depot = $depot }
    $dit = (& $garde @tout *>&1 | Out-String -Width 4096)
    $rendu = [pscustomobject]@{ Code = $LASTEXITCODE; Dit = $dit }
    Assert-Muette $dit
    $rendu
}
function Assert-Muette([string]$Dit) {
    $nu = -join ($Dit.Normalize('FormD').ToCharArray() | Where-Object { [char]::GetUnicodeCategory($_) -ne 'NonSpacingMark' })
    if ($nu -match 'krakatoa9|epaves secretes|bidule.?phone|claude\.example|zorglub|rascasse') { Assert 'la sortie ne dit aucun motif' $false $Dit }
}
# Vrai si une ligne dit ce fichier et ce rang.
function Touche($Rendu, [string]$Lieu, [int]$Rang) {
    [bool]($Rendu.Dit -split "`r?`n" | Where-Object { $_ -match "^  $([regex]::Escape($Lieu))(!.*)? : motif $Rang \(" })
}

# --- De quoi fabriquer des contenus ---
function Compresser([byte[]]$Clair, [string]$Genre) {
    $sortie = [IO.MemoryStream]::new()
    $flux = if ($Genre -eq 'gzip') { [IO.Compression.GZipStream]::new($sortie, [IO.Compression.CompressionLevel]::Optimal, $true) }
    else { [IO.Compression.ZLibStream]::new($sortie, [IO.Compression.CompressionLevel]::Optimal, $true) }
    $flux.Write($Clair); $flux.Dispose()
    , $sortie.ToArray()
}
function Zip([Collections.IDictionary]$Entrees) {
    $sortie = [IO.MemoryStream]::new()
    $zip = [IO.Compression.ZipArchive]::new($sortie, 'Create', $true)
    foreach ($nom in $Entrees.Keys) {
        $flux = $zip.CreateEntry($nom).Open()
        $flux.Write([byte[]]$Entrees[$nom]); $flux.Dispose()
    }
    $zip.Dispose()
    , $sortie.ToArray()
}
function GrosBoutiste([uint32]$n) { $o = [BitConverter]::GetBytes($n); [array]::Reverse($o); , $o }
# Un PNG d'un pixel, avec ces morceaux ; les sommes de contrôle, que la garde ne lit pas, sont nulles.
function Png([object[]]$Morceaux = @()) {
    $tout = [Collections.Generic.List[byte]]::new([byte[]](0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A))
    $ihdr = [byte[]](0, 0, 0, 1, 0, 0, 0, 1, 8, 0, 0, 0, 0)
    foreach ($m in @(, @('IHDR', $ihdr)) + $Morceaux + @(, @('IDAT', (Compresser ([byte[]](0, 0)) 'zlib'))) + @(, @('IEND', [byte[]]@()))) {
        $tout.AddRange([byte[]](GrosBoutiste $m[1].Length)); $tout.AddRange([Text.Encoding]::ASCII.GetBytes($m[0]))
        $tout.AddRange([byte[]]$m[1]); $tout.AddRange([byte[]](0, 0, 0, 0))
    }
    , $tout.ToArray()
}
# Un gzip au champ FEXTRA, des zip et un tar qui portent autre chose que leurs entrées.
function Champ-Gzip { $o = Compresser (Ascii 'rien') 'gzip'; $o[3] = 4; , ([byte[]]$o[0..9] + [byte[]](4, 0, 65, 66, 0, 0) + [byte[]]$o[10..($o.Length - 1)]) }
function Zip-Note([string]$Note) { $o = Zip @{ 'a.txt' = (Ascii 'rien') }; $o[$o.Length - 2] = $Note.Length; , ($o + (Ascii $Note)) }
# Huit octets de plus dans la seule entrée (offsets 18 et 28 de son en-tête, 20 et 16 du répertoire).
function Zip-Plus([int]$Champ, [int]$Place) {
    $o = [Collections.Generic.List[byte]]::new([byte[]](Zip @{ 'a.txt' = (Ascii 'rien') }))
    $repertoire = [BitConverter]::ToInt32($o.ToArray(), $o.Count - 6)
    $o[$o.Count - 6] += 8
    if ($Champ -eq 28) { $o[28] = 8 } else { $o[18] += 8; $o[$repertoire + 20] += 8 }
    $o.InsertRange($(if ($Place) { $Place } else { $repertoire }), [byte[]](0x99, 0x99, 4, 0, 1, 2, 3, 4))
    , $o.ToArray()
}
function Zip-Champ { , (Zip-Plus 28 35) }
function Zip-Apres { , (Zip-Plus 18 0) }
function Tar-Bourre([int]$Place) {
    $sortie = [IO.MemoryStream]::new()
    $ecrit = [Formats.Tar.TarWriter]::new($sortie, [Formats.Tar.TarEntryFormat]::Ustar, $true)
    $entree = [Formats.Tar.UstarTarEntry]::new('RegularFile', 'a.txt'); $entree.DataStream = [IO.MemoryStream]::new((Ascii 'rien'))
    $ecrit.WriteEntry($entree); $ecrit.Dispose()
    $o = $sortie.ToArray(); $o[$Place] = 65; , $o
}
function Hasard([int]$Taille, [int]$Graine) { $o = [byte[]]::new($Taille); [Random]::new($Graine).NextBytes($o); , $o }
function Ascii([string]$t) { , [Text.Encoding]::Latin1.GetBytes($t) }
function Utf16be([string]$t) { , [Text.Encoding]::BigEndianUnicode.GetBytes($t) }
# Le même zlib, annoncé avec une fenêtre plus petite : l'en-tête reste divisible par 31.
function Fenetre([byte[]]$Zlib, [int]$Debut) { $o = [byte[]]$Zlib.Clone(); $o[0] = $Debut; $o[1] = 31 - ($Debut * 256) % 31; , $o }
function Empreinte([byte[]]$Contenu) { [Convert]::ToHexStringLower([Security.Cryptography.SHA256]::HashData($Contenu)) }
function Utf16([string]$t) { , [Text.Encoding]::Unicode.GetBytes($t) }

try {
    $null = git config --file (Join-Path $banc 'gitconfig') user.name 'Zorglub'
    $null = git config --file (Join-Path $banc 'gitconfig') user.email '1+Zorglub@users.noreply.github.com'
    $null = git config --file (Join-Path $banc 'gitconfig') init.defaultBranch 'main'
    $null = git config --file (Join-Path $banc 'gitconfig') core.autocrlf 'false'
    $null = git init -q $depot
    $null = git init -q --bare $distant

    $motifs = @'
# Le rang est le numéro de la ligne.
pseudo     mot    Zorglub
profil     texte  Users\Zorglub
serveur    texte  krakatoa9
telephone  texte  Bidule Phone 12
dossier    texte  Z:\Épaves Secrètes
session    regle  claude\.example/code/session_[A-Za-z0-9]+
cle        regle  essai_[A-Z0-9]{20}
courriel   regle  [A-Za-z0-9._+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+
compte     texte  rascasse.bleue
profil     regle  dossier-[a-z]{6}
'@
    Texte 'motifs.txt' $motifs $listes
    $permis = @'
# genre | chemin | contexte | raison
pseudo | LICENSE | * | l'auteur
pseudo | (commit) | Zorglub <1+Zorglub@users.noreply.github.com> | l'auteur des commits, à son adresse masquée
pseudo | (étiquette) | Zorglub <1+Zorglub@users.noreply.github.com> | de même, pour une étiquette
courriel | (commit) | @users.noreply.github.com | l'adresse masquée
courriel | (étiquette) | @users.noreply.github.com | de même
courriel | LICENSE | * | les auteurs
courriel | recif-*.zip!LICENCES-TIERCES.md | * | les auteurs dans l'archive
pseudo | *.md | github.com/zorglub/recif/ | l'adresse du dépôt
pseudo | scripts/publiable/permis.txt | * | cette liste
courriel | scripts/publiable/permis.txt | * | cette liste
'@
    Texte 'permis.txt' $permis $listes
    Texte 'regardes.txt' "# empreinte état chemin`n" $listes

    $long = Ascii ('ici ' * 9 + 'krakatoa9' + ' ici' * 9)
    $serre = Compresser $long 'zlib'
    # --- Chaque façon d'écrire un motif, chacune dans son fichier ---
    $cas = [ordered]@{
        'casse.txt' = 4, (Ascii 'vers KrAkAtOa9 !')
        'accents.txt' = 6, (Ascii 'z:/epaves secretes/x')
        'accents-separes.txt' = 6, $utf8.GetBytes('Z:\Épaves Secrètes'.Normalize('FormD'))
        'accents-1252.txt' = 6, (Ascii 'Z:\Épaves Secrètes')
        'accents-json.json' = 6, (Ascii '"Z:\\\u00c9paves Secr\u00e8tes"')
        'barres-doublees.txt' = 6, $utf8.GetBytes('Z:\\\\Épaves Secrètes')
        'profil-git-bash.txt' = 3, (Ascii '/c/Users/Zorglub/x')
        'profil-long.txt' = 3, (Ascii '\\?\C:\Users\zorglub\x')
        'pourcent.txt' = 6, (Ascii 'file:///Z%3A/%C3%89paves%20Secr%C3%A8tes')
        'coupe.md' = 5, (Ascii "un Bidule`r`nPhone 12")
        'tirets.txt' = 5, (Ascii 'bidule-phone_12.png')
        'nom-court.txt' = 6, (Ascii 'Z:\EPAVES~1\x')
        'utf16le.txt' = 6, (Utf16 'Z:\Épaves Secrètes')
        'utf16be.txt' = 4, [Text.Encoding]::BigEndianUnicode.GetBytes('vers krakatoa9.')
        'utf16-decale.bin' = 4, ([byte[]](, 7) + (Utf16 'vers krakatoa9.'))
        'base64-0.txt' = 4, (Ascii ([Convert]::ToBase64String((Ascii 'ssh krakatoa9 ls'))))
        'lignes-encodees.txt' = 4, (Ascii ("ici`n" + [Convert]::ToHexString((Ascii 'krakatoa9')) + "`n`n" + [Convert]::ToBase64String((Ascii 'ssh krakatoa9 ls'))))
        'base64-1.txt' = 4, (Ascii ([Convert]::ToBase64String((Ascii 'a ssh krakatoa9 ls'))))
        'base64-utf16.txt' = 4, (Ascii ('-EncodedCommand ' + [Convert]::ToBase64String((Utf16 'ssh krakatoa9'))))
        'base64-coupe.txt' = 4, (Ascii ([Convert]::ToBase64String((Ascii ('x' * 50 + 'krakatoa9' + 'y' * 80)), 'InsertLineBreaks')))
        'base64-colle.txt' = 4, (Ascii ('ab/' + [Convert]::ToBase64String((Ascii 'ssh krakatoa9 ls'))))
        'session.txt' = 7, (Ascii 'https://claude.example/code/session_01Ab')
        'cle.txt' = 8, (Ascii 'jeton = essai_ABCDEFGHIJ0123456789')
        'archive.zip' = 4, (Zip @{ 'dedans.txt' = (Ascii 'krakatoa9') })
        'recif-0.1.0.zip' = 9, (Zip @{ 'autre.txt' = (Ascii 'quelqu.un@exemple.test') })
        'archive-nom.zip' = 4, (Zip @{ 'krakatoa9/a.txt' = (Ascii 'rien') })
        'poupee.zip' = 4, (Zip @{ 'autre.zip' = (Zip @{ 'dedans.txt' = (Ascii ('-' * 90 + 'krakatoa9')) }) })
        'lettre.docx' = 5, (Zip @{ 'word/document.xml' = (Ascii '<w:t>Bidule Phone 12</w:t>'); 'docProps/core.xml' = (Ascii '<x/>') })
        'texte.gz' = 4, (Compresser (Ascii 'krakatoa9') 'gzip')
        'programme.exe' = 3, ((Ascii 'MZ') + (Hasard 5000 1) + (Ascii 'C:\Users\Zorglub\.cargo\x.rs') + (Hasard 5000 2))
        'large.dll' = 4, ((Ascii 'MZ') + (Hasard 5001 3) + (Utf16 'krakatoa9') + (Hasard 5000 4))
        'document.pdf' = 4, ((Ascii "%PDF-1.7`nstream`r`n") + (Compresser (Ascii ('(' + 'abc ' * 40 + 'krakatoa9)')) 'zlib') + (Ascii "`nendstream"))
        'texte.png' = 4, (Png @(, @('tEXt', (Ascii "Author`0krakatoa9"))))
        'texte-comprime.png' = 4, (Png @(, @('zTXt', ((Ascii "Comment`0`0") + (Compresser (Ascii ('ici ' * 9 + 'krakatoa9')) 'zlib')))))
        'texte-inter.png' = 6, (Png @(, @('iTXt', ((Ascii "XML`0`u{1}`0fr`0clé`0") + (Compresser $utf8.GetBytes('ici Z:\Épaves Secrètes') 'zlib')))))
        'photo.jpg' = 5, ((Ascii "`u{FF}`u{D8}`u{FF}`u{E1}  Exif`0`0II*`0") + (Hasard 50 5) + (Utf16 'Bidule Phone 12') + (Ascii "`u{FF}`u{D9}"))
        'dessin.svg' = 4, (Ascii ('<image href="data:image/png;base64,' + [Convert]::ToBase64String((Png @(, @('zTXt', ((Ascii "Comment`0`0") + (Compresser (Ascii ('ici ' * 9 + 'krakatoa9')) 'zlib')))))) + '"/>'))
        'deux-fois.txt' = 4, (Ascii '%0A krakatoa9')
        'LICENSE' = 3, (Ascii 'Zorglub, moi@exemple.test, rascasse.bleue@exemple.test, C:\Users\Zorglub')
        # L'UTF-16 dans l'autre sens, jusqu'au dernier signe.
        'be-fin.txt' = 4, (Utf16be 'vers krakatoa9')
        'be-marque.txt' = 4, ([byte[]](0xFE, 0xFF) + (Utf16be 'vers krakatoa9'))
        'be-suivi.txt' = 4, (Utf16be 'krakatoa9…')
        'be-decale.bin' = 4, ([byte[]](, 7) + (Utf16be 'krakatoa9—'))
        'auteur.pdf' = 4, ((Ascii "%PDF-1.4`n/Author (`u{FE}`u{FF}") + (Utf16be 'krakatoa9') + (Ascii ')'))
        'utf32.txt' = 4, ([byte[]](0xFF, 0xFE, 0, 0) + [Text.Encoding]::UTF32.GetBytes('krakatoa9'))
        # zlib à petite fenêtre, et un zlib en base64.
        'petite-fenetre.png' = 4, (Png @(, @('zTXt', ((Ascii "Comment`0`0") + (Fenetre $serre 0x48)))))
        'acrobat.pdf' = 4, ((Ascii "%PDF-1.7`nstream`r`n") + (Fenetre $serre 0x48) + (Ascii "`nendstream"))
        'zlib-base64.txt' = 4, (Ascii ([Convert]::ToBase64String($serre)))
        # Archives et images cachées dans autre chose.
        'zip-colle.exe' = 4, ((Ascii 'MZ') + (Hasard 3000 11) + (Zip @{ 'dedans.txt' = $long }))
        'gzip-colle.exe' = 4, ((Ascii 'MZ') + (Hasard 3000 12) + (Compresser $long 'gzip'))
        'extension.crx' = 4, ((Ascii "Cr24`u{3}`0`0`0") + (Hasard 40 13) + (Zip @{ 'dedans.txt' = $long }))
        'suite.png' = 4, ((Png) + (Zip @{ 'dedans.txt' = $long }))
        # Un échappement de chaque sorte.
        'rust-u.rs' = 6, (Ascii 'Z:\\\u{c9}paves Secr\u{e8}tes')
        'rust-x.rs' = 6, (Ascii 'Z:\\\xc3\x89paves Secr\xc3\xa8tes')
        'octal.txt' = 6, (Ascii '"Z:/\303\211paves Secr\303\250tes"')
        'entites.html' = 6, (Ascii 'Z:&#92;&Eacute;paves&nbsp;Secr&#232;tes')
        'entites-hexa.xml' = 6, (Ascii 'Z:&#x5C;&#xC9;paves Secr&#xE8;tes')
        'pourcent-1252.txt' = 6, (Ascii 'Z:/%C9paves%20Secr%E8tes')
        'pourcent-deux.txt' = 6, (Ascii 'Z%253A%255C%25C3%2589paves%2520Secr%25C3%25A8tes')
        'plus.txt' = 5, (Ascii 'q=bidule+phone+12')
        'ligne-ecrite.rs' = 5, (Ascii 'Bidule\nPhone 12')
        'cp850.txt' = 6, ([byte[]](0x5A, 0x3A, 0x5C, 0x90) + (Ascii 'paves Secr') + [byte[]](, 0x8A) + (Ascii 'tes'))
        'double.txt' = 6, $utf8.GetBytes([Text.Encoding]::GetEncoding(1252).GetString($utf8.GetBytes('Z:\Épaves Secrètes')))
        'hexa.txt' = 4, (Ascii ([Convert]::ToHexString((Ascii 'ssh krakatoa9'))))
        'export.reg' = 4, (Ascii ('"x"=hex(2):' + (((Utf16 'krakatoa9') | ForEach-Object { '{0:x2}' -f $_ }) -join ',').Insert(30, "\`r`n  ")))
        'base64-court.txt' = 4, (Ascii (([Convert]::ToBase64String((Ascii ('x' * 41 + 'krakatoa9' + 'y' * 30))) -split '(.{40})' | Where-Object { $_ } | ForEach-Object { "  '$_'," }) -join "`n"))
        # Coupé par autre chose qu'un blanc.
        'commentaire.rs' = 5, (Ascii "/// un Bidule`n/// Phone 12")
        'commentaire.ps1' = 5, (Ascii "# un Bidule`n# Phone 12")
        'citation.md' = 5, (Ascii "> un Bidule`n> Phone 12")
        'gras.md' = 5, (Ascii 'un **Bidule** Phone **12**')
        'colle.rs' = 5, (Ascii 'struct BidulePhone12;')
        'balises.docx' = 5, (Zip @{ 'word/document.xml' = (Ascii '<w:t>Bidule</w:t></w:r><w:r><w:t>Phone 12</w:t>') })
        'morceaux.rs' = 6, $utf8.GetBytes('Path::new(r"Z:\").join("Épaves Secrètes")')
        'segments.rs' = 6, $utf8.GetBytes('["Z:", "Épaves Secrètes"]')
        'profil.rs' = 3, (Ascii 'racine.join("Users").join("Zorglub")')
        'mot-gras.md' = 4, (Ascii 'vers **kraka**toa9')
        'mot-tspan.html' = 4, (Ascii '<tspan>kraka</tspan><tspan>toa9</tspan>')
        'mot-concat.rs' = 4, (Ascii 'concat!("kraka", "toa9")')
        'mot-lettres.rs' = 4, (Ascii "['k', 'r', 'a', 'k', 'a', 't', 'o', 'a', '9']")
        'mot-tiret.txt' = 4, (Ascii 'kraka-toa9')
        'courrier.eml' = 6, (Ascii 'Z:/=C3=89paves Secr=C3=A8tes')
        'riche.txt' = 6, (Ascii "Z:/\'c9paves Secr\'e8tes")
        'decimal.rs' = 4, (Ascii ('[' + ((Ascii 'krakatoa9') -join ', ') + ']'))
        'courriel.txt' = 9, (Ascii 'quelqu.un@exemple.test')
        'pseudo.md' = 2, (Ascii 'github.com/zorglub/recif/, par Zorglub')
    }
    foreach ($nom in $cas.Keys) { Octets $nom $cas[$nom][1] }
    # Le 7z passe par le tar.exe de Windows, comme dans la garde.
    Texte 'a-ranger/dedans.txt' ('=' * 90 + 'krakatoa9') $banc
    & "$env:SystemRoot\System32\tar.exe" -a -cf (Join-Path $depot 'archive.7z') -C (Join-Path $banc 'a-ranger') 'dedans.txt'
    & "$env:SystemRoot\System32\tar.exe" -a -cf (Join-Path $depot 'archive.tar.gz') -C (Join-Path $banc 'a-ranger') 'dedans.txt'
    # Un nom de compte dans l'en-tête d'un tar comprimé.
    $tar = [IO.MemoryStream]::new()
    $ecrit = [Formats.Tar.TarWriter]::new($tar, [Formats.Tar.TarEntryFormat]::Pax, $true)
    $entree = [Formats.Tar.PaxTarEntry]::new('RegularFile', 'a.txt'); $entree.UserName = 'krakatoa9'; $ecrit.WriteEntry($entree)
    $ecrit.WriteEntry([Formats.Tar.PaxTarEntry]::new('Directory', 'vide-bidule-phone-12/')); $ecrit.Dispose()
    Octets 'compte.tar' $tar.ToArray() $banc
    & "$env:SystemRoot\System32\tar.exe" --format pax -cJf (Join-Path $depot 'compte.tar.xz') "@$(Join-Path $banc 'compte.tar')"
    Texte 'dossier-krakatoa9/simple.txt' 'rien'
    Octets 'krakatoa%39.png' (Png)
    Texte 'Bidule%20Phone%2012.txt' 'rien'
    $innocents = [ordered]@{
        'innocent.txt' = Ascii 'Zorglubien, krakatoa 7, Z:\Epaves, essai_court, users/autre, EPAVES~x'
        'permis.md' = Ascii 'voir github.com/Zorglub/recif/'
        'recif-0.2.0.zip' = Zip @{ 'LICENCES-TIERCES.md' = (Ascii 'quelqu.un@exemple.test') }
    }
    foreach ($nom in $innocents.Keys) { Octets $nom $innocents[$nom] }
    Commit 'Premier'

    $vu = Garde @{ Tete = $true }
    Assert 'des motifs partout : refusé' ($vu.Code -eq 1) $vu.Dit
    foreach ($nom in $cas.Keys) { Assert "trouvé dans $nom" (Touche $vu $nom $cas[$nom][0]) }
    Assert 'trouvé dans archive.7z' (Touche $vu 'archive.7z' 4)
    Assert 'trouvé dans archive.tar.gz' (Touche $vu 'archive.tar.gz' 4)
    Assert 'trouvé dans un nom, qui ne se dit pas' ($vu.Dit -match '(?m)^  ‹motif 4›/simple\.txt \[[0-9a-f]{8}\] : motif 4 \(serveur\), .*dans le nom') $vu.Dit
    Assert 'trouvé dans un en-tête de tar.xz' (Touche $vu 'compte.tar.xz' 4) $vu.Dit
    Assert 'trouvé dans un dossier vide de tar.xz' (Touche $vu 'compte.tar.xz' 5) $vu.Dit
    Assert 'un nom échappé est trouvé, et ne se dit pas' ($vu.Dit -match 'motif 5 .*dans le nom' -and $vu.Dit -notmatch 'krakatoa%39|Bidule%20') $vu.Dit
    foreach ($nom in $innocents.Keys) { Assert "rien dans $nom" ($vu.Dit -notmatch "(?m)^  $([regex]::Escape($nom))") $vu.Dit }
    Assert 'son courriel ne se permet pas là où les autres le sont' ((Touche $vu 'LICENSE' 10) -and -not (Touche $vu 'LICENSE' 9)) $vu.Dit
    Assert 'le pseudo permis dans LICENSE' (-not (Touche $vu 'LICENSE' 2)) $vu.Dit
    Assert 'le pseudo compté une fois hors du contexte permis' ($vu.Dit -match '(?m)^  pseudo\.md : motif 2 \(pseudo\), 1 fois') $vu.Dit
    Assert 'un échappement ne fait rien compter deux fois' ($vu.Dit -match '(?m)^  deux-fois\.txt : motif 4 \(serveur\), 1 fois') $vu.Dit
    Assert 'la ligne est dite' ($vu.Dit -match '(?m)^  coupe\.md : motif 5 .*ligne 1') $vu.Dit
    Assert 'les numéros restent justes au changement de codage' ($vu.Dit -match '(?m)^  lignes-encodees\.txt : motif 4 .*lignes 2, 4') $vu.Dit
    Assert 'compte par genre' ($vu.Dit -match '(?m)^  serveur\s+\d+ fois, \d+ fichiers') $vu.Dit

    # --- Les images, et ce qui ne s'ouvre pas ---
    Remove-Item -Recurse (Join-Path $depot '*')
    $image = Png @(, @('tEXt', (Ascii "Comment`0une mer calme")))
    $empreinte = Empreinte $image
    Octets 'mer.png' $image
    Octets 'paquet.zip' (Zip @{ 'mer.png' = $image })
    Texte 'lisez.txt' 'bonjour'
    Octets 'propre.gz' (Compresser (Ascii 'rien') 'gzip')
    Texte 'a-ranger/propre.txt' 'rien' $banc
    foreach ($format in 'pax', 'ustar', 'gnutar') {
        & "$env:SystemRoot\System32\tar.exe" --format $format -cf (Join-Path $depot "propre-$format.tar") -C (Join-Path $banc 'a-ranger') 'propre.txt' 2>$null
    }
    Octets 'marque.txt' ([byte[]](0xFF, 0xFE) + (Utf16 "Été : « œuf » — 3 €`r`n"))
    Octets 'code.rs' (Ascii 'let svg = "<svg>"; let p = "%PDF"; // GPSLatitude')
    Commit 'Propre'
    $null = Lancer-Git archive --format=tar -o "$depot/propre-git.tar" HEAD lisez.txt; Commit 'Propre aussi'
    $vu = Garde @{ Tete = $true }
    Assert 'une image que personne n''a regardée : refusée' ($vu.Code -eq 1 -and $vu.Dit -match "$empreinte  vu     mer\.png" -and $vu.Dit -match "$empreinte  vu     paquet\.zip!mer\.png") $vu.Dit
    Texte 'regardes.txt' "$empreinte vu mer.png`n" $listes
    $vu = Garde @{ Tete = $true }
    Assert 'regardée, mais ailleurs : refusée' ($vu.Code -eq 1 -and $vu.Dit -match 'vu     paquet\.zip!mer\.png' -and $vu.Dit -notmatch 'vu     mer\.png') $vu.Dit
    Texte 'regardes.txt' "$empreinte vu mer.png  # image`n$empreinte vu paquet.zip!mer.png  # image`n" $listes
    $vu = Garde @{ Tete = $true }
    Assert 'la même, regardée : passe' ($vu.Code -eq 0) $vu.Dit
    Texte 'regardes.txt' "$empreinte fermé mer.png`n$(Empreinte ([IO.File]::ReadAllBytes("$depot/paquet.zip"))) fermé paquet.zip`n" $listes
    $vu = Garde @{ Tete = $true }
    Assert '« fermé » ne vaut pas pour ce qui s''ouvre' ($vu.Code -eq 1 -and $vu.Dit -match 'vu     mer\.png' -and $vu.Dit -match 'vu     paquet\.zip!mer\.png') $vu.Dit
    Remove-Item "$depot/paquet.zip"
    $lfs = Ascii "version https://git-lfs.github.com/spec/v1`noid sha256:0"
    Octets 'gros.bin' $lfs; Commit 'LFS'
    Texte 'regardes.txt' "$empreinte vu mer.png`n$(Empreinte $lfs) fermé gros.bin`n" $listes
    $vu = Garde @{ Tete = $true }
    Assert 'un fichier laissé à git-lfs, même inscrit : refusé' ($vu.Code -eq 1 -and $vu.Dit -match 'gros\.bin : .*git-lfs') $vu.Dit
    Remove-Item "$depot/gros.bin"
    Texte 'motifs.txt' "$motifs`n# identite mot <son nom>`n" $listes
    $vu = Garde @{ Tete = $true }
    Assert 'une ligne à remplir dans la liste : refusé' ($vu.Code -eq 1 -and $vu.Dit -match 'à remplir') $vu.Dit
    Texte 'motifs.txt' $motifs $listes
    Octets 'mer.png' ($image + [byte[]](, 0))
    Commit 'Image changée'
    $vu = Garde @{ Tete = $true }
    Assert 'la même, changée d''un octet : refusée' ($vu.Code -eq 1 -and $vu.Dit -match '  mer\.png') $vu.Dit
    Octets 'mer.png' $image

    $gps = (Ascii "`u{FF}`u{D8}`u{FF}`u{E1}  Exif`0`0II*`0") + [byte[]](8, 0, 0, 0, 1, 0, 0x25, 0x88, 4, 0, 1, 0, 0, 0, 26, 0, 0, 0, 0, 0, 0, 0)
    $sceau = Empreinte $gps
    $film = (Ascii "`0`0`0`u{18}ftypmp42") + (Hasard 40 14) + (Ascii "`u{A9}xyz`0`u{12}+12.3456-001.2345/")
    $calque = Png @(, @('iTXt', ((Ascii "XML:com.adobe.xmp`0`u{1}`0`0`0") + (Compresser (Ascii ('<exif:GPS' + 'Latitude>12,34N</exif:GPS' + 'Latitude>')) 'zlib'))))
    Texte 'regardes.txt' "$empreinte vu mer.png`n$sceau vu lieu.jpg`n$(Empreinte $film) vu film.mp4`n$(Empreinte $calque) vu calque.png`n" $listes
    # Un EXIF qui dit l'appareil et le logiciel, suivi d'un second répertoire, celui de la vignette.
    $vignette = (Ascii "`u{FF}`u{D8}`u{FF}`u{E1}`0`u{40}Exif`0`0II*`0") + [byte[]](8, 0, 0, 0, 2, 0) + [byte[]](0x10, 1, 2, 0, 1, 0, 0, 0, 65, 0, 0, 0) +
        [byte[]](0x31, 1, 2, 0, 1, 0, 0, 0, 66, 0, 0, 0) + [byte[]](40, 0, 0, 0) + (Hasard 60 25)
    foreach ($essai in @(
            @('zip abîmé', 'abime.zip', [byte[]]((Ascii 'PK') + [byte[]](3, 4) + (Hasard 200 6)), 'ne s''ouvre pas'),
            @('7z abîmé', 'abime.7z', [byte[]]([byte[]](0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C) + (Hasard 200 7)), 'ne s''ouvre pas'),
            @('gzip abîmé', 'abime.gz', [byte[]]([byte[]](0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 3) + (Hasard 200 8)), 'ne s''ouvre pas'),
            @('fichier laissé à git-lfs', 'gros.bin', (Ascii "version https://git-lfs.github.com/spec/v1`noid sha256:0"), 'git-lfs'),
            @('installeur comprimé', 'pose.exe', (Ascii "MZ`0 Inno Setup Setup Data (6.1.0)"), 'installeur'),
            @('paquet .lzma', 'x.lzma', ([byte[]](0x5D, 0, 0, 0x80, 0) + (Hasard 200 15)), 'genre inconnu'),
            @('paquet .lz4', 'x.lz4', ([byte[]](4, 0x22, 0x4D, 0x18) + (Hasard 200 16)), 'genre inconnu'),
            @('paquet .msi', 'x.msi', ([byte[]](0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1) + (Hasard 200 17)), 'genre inconnu'),
            @('paquet .deb', 'x.deb', (Ascii "!<arch>`ndebian-binary `u{1}"), 'genre inconnu'),
            @('binaire d''essai', 'essai.bin', (Hasard 200 18), 'genre inconnu'),
            @('PDF qui commence plus loin', 'loin.pdf', (Ascii "rien`n%PDF-1.4`n<~87cURD]~>"), 'PDF'),
            @('binaire derrière une marque UTF-16', 'marque.txt', ([byte[]](0xFF, 0xFE) + (Utf16 (-join (0x4E00..0x4E60 | ForEach-Object { [char]$_ })))), 'genre inconnu'),
            @('image écrite en chiffres', 'carre.ppm', (Ascii "P3`n# rien`n1 1`n255`n1 2 3`n"), 'image'),
            @('image écrite en C', 'carre.xpm', (Ascii "/* XPM */`nstatic char *x[] = {`"1 1 1 1`"};"), 'image'),
            @('dessin SVG', 'trait.svg', (Ascii "<?xml version=`"1.0`"?>`n<!-- a -->`n<svg><path d=`"M0 0h1`"/></svg>"), 'dessin'),
            @('page qui dessine', 'page.html', (Ascii '<!doctype html><p><svg><path d="M0 0h1"/></svg>'), 'dessin'),
            @('texte mis en page', 'lettre.rtf', (Ascii '{\rtf1 rien}'), 'genre inconnu'),
            @('champ libre d''un gzip', 'champ.gz', (Champ-Gzip), 'champs libres'),
            @('commentaire d''un zip', 'note.zip', (Zip-Note 'commentaire'), 'champs libres'),
            @('champ libre d''une entrée de zip', 'champ.zip', (Zip-Champ), 'champs libres'),
            @('octets après la fin d''une entrée de zip', 'apres.zip', (Zip-Apres), 'cachés'),
            @('bourrage d''un tar', 'bourre.tar', (Tar-Bourre 1000), 'champs libres'),
            @('fin d''en-tête d''un tar', 'entete.tar', (Tar-Bourre 505), 'champs libres'),
            @('position dans un .xmp', 'photo.xmp', (Ascii ('<x exif:GPS' + 'Latitude="12,34N"/>')), 'position'),
            @('position dans un .gpx', 'balade.gpx', (Ascii ('<gpx><trk' + 'pt lat="12.3" lon="4.5"/></gpx>')), 'position'),
            @('programme', 'simple.exe', ((Ascii 'MZ') + (Hasard 200 19)), 'programme'),
            @('image dans un programme', 'pose-image.exe', ((Ascii 'MZ') + (Hasard 200 20) + $image), 'renferme 1 image'),
            @('pochette d''un son', 'chanson.mp3', ((Ascii 'ID3') + (Hasard 60 21) + $image), 'renferme 1 image'),
            @('octets après une image', 'recadree.png', ($image + (Hasard 50 22)), 'cachés après la fin'),
            @('octets après une photo', 'photo.jpg', ((Ascii "`u{FF}`u{D8}`u{FF}`u{E0}`0`u{4}ab`u{FF}`u{DA}`0`u{2}xyz`u{FF}`u{D9}") + (Hasard 50 23)), 'cachés après la fin'),
            @('octets devant un zip', 'colle.zip', ((Ascii 'PK') + [byte[]](3, 4) + (Hasard 40 24) + (Zip @{ 'a.txt' = (Ascii 'rien') })), 'cachés hors des entrées'),
            @('zTXt qui ne s''ouvre pas', 'fermee.png', (Png @(, @('zTXt', (Ascii "Comment`0`0abcdef")))), 'champ zTXt'),
            @('vignette d''une photo', 'vignette.jpg', $vignette, 'vignette'),
            @('appareil et logiciel nommés', 'vignette.jpg', $vignette, 'appareil.*logiciel'),
            @('position dans une vidéo, même regardée', 'film.mp4', $film, 'position'),
            @('position dans un XMP comprimé, même regardée', 'calque.png', $calque, 'position'),
            @('position dans une photo, même regardée', 'lieu.jpg', [byte[]]$gps, 'position'))) {
        Octets $essai[1] $essai[2]
        Commit $essai[0]
        $vu = Garde @{ Tete = $true }
        Assert "$($essai[0]) : refusé" ($vu.Code -eq 1 -and $vu.Dit -match "(?m)^  .*$([regex]::Escape($essai[1])) .*$($essai[3])") $vu.Dit
        Remove-Item (Join-Path $depot $essai[1])
    }

    # Une entrée fautive n'arrête pas la fouille, et une archive inscrite comme fermée dit encore ses motifs.
    $mauvais = Zip ([ordered]@{ 'a.txt' = (Ascii ('abc' * 90)); 'b.txt' = $long })
    foreach ($i in 36..44) { $mauvais[$i] = 0xFF }
    Octets 'a-moitie.zip' $mauvais
    Texte 'regardes.txt' "$empreinte vu mer.png`n$(Empreinte $mauvais) fermé a-moitie.zip`n" $listes
    Commit 'À moitié'
    $vu = Garde @{ Tete = $true }
    Assert 'la seconde entrée d''un zip abîmé et inscrit est fouillée' ($vu.Code -eq 1 -and (Touche $vu 'a-moitie.zip' 4)) $vu.Dit
    Octets 'a-moitie.zip' (Zip @{ 'x' = (Ascii 'rien') }); Octets 'abime.7z' ([byte[]](0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C) + (Hasard 200 7))
    $scelle = Empreinte ([IO.File]::ReadAllBytes("$depot/abime.7z"))
    Commit 'Fermé'
    Texte 'regardes.txt' "$empreinte vu mer.png`n$scelle vu abime.7z`n" $listes
    $vu = Garde @{ Tete = $true }
    Assert 'regardé ne vaut pas pour ce qui ne s''ouvre pas' ($vu.Code -eq 1 -and $vu.Dit -match "$scelle  fermé  abime\.7z") $vu.Dit
    Texte 'regardes.txt' "$empreinte vu mer.png`n$scelle fermé abime.7z`n" $listes
    $vu = Garde @{ Tete = $true }
    Assert 'fermé, accepté : passe' ($vu.Code -eq 0) $vu.Dit
    Assert 'la garde rappelle le crochet absent' ($vu.Dit -match 'crochet n''est pas posé') $vu.Dit

    # --- L'historique, les messages, les étiquettes, les auteurs ---
    Remove-Item -Recurse -Force $depot
    $null = git init -q $depot
    Texte 'lisez.txt' 'bonjour'
    Commit 'Un'
    $vu = Garde @{}
    Assert 'un historique propre : passe' ($vu.Code -eq 0) $vu.Dit
    $propre = Lancer-Git rev-parse HEAD
    function Assert-Historique([string]$Quoi, [string]$Attendu, [scriptblock]$Geste) {
        & $Geste
        $vu = Garde @{}
        Assert "$Quoi : refusé" ($vu.Code -eq 1 -and $vu.Dit -match $Attendu) $vu.Dit
        $null = Lancer-Git reset -q --hard $propre
        $null = Lancer-Git tag -l | ForEach-Object { if ($_) { Lancer-Git tag -d $_ } }
    }
    Assert-Historique 'fichier retiré ensuite' '(?m)^  passage\.txt \[?.*: motif 4' {
        Texte 'passage.txt' 'krakatoa9'; Commit 'Deux'; Remove-Item "$depot/passage.txt"; Commit 'Trois'
        $tete = Garde @{ Tete = $true }
        Assert 'et la tête seule passe' ($tete.Code -eq 0) $tete.Dit
    }
    Assert-Historique 'nom changé ensuite' 'dans le nom' {
        Texte 'krakatoa9.txt' 'bonjour'; Commit 'Deux'; Lancer-Git mv krakatoa9.txt x.txt; Commit 'Trois'
    }
    Assert-Historique 'message' '\(commit\) [0-9a-f]{8} : motif 4' { Commit 'Répare krakatoa9' }
    Assert-Historique 'lien de session dans un message' 'motif 7 \(session\)' { Commit "x`n`nVoir: https://claude.example/code/session_01Ab" }
    Assert-Historique 'pseudo dans un message' 'motif 2 \(pseudo\)' { Commit 'Merci Zorglub' }
    Assert-Historique 'vrai nom d''auteur' 'auteur' { $null = Lancer-Git -c user.name=Quelqu.un commit -q --allow-empty -m Deux }
    Assert-Historique 'autre adresse masquée' 'auteur' { $null = Lancer-Git -c user.email=2+Autre@users.noreply.github.com commit -q --allow-empty -m Deux }
    Assert-Historique 'courriel inconnu dans un message' 'motif 9 \(courriel\)' { Commit "x`n`nMerci à quelqu.un@exemple.test" }
    Assert-Historique 'adresse non masquée' 'auteur' { $null = Lancer-Git -c user.email=moi@exemple.test commit -q --allow-empty -m Deux }
    Assert-Historique 'message d''étiquette' '\(étiquette\).* : motif 4' { $null = Lancer-Git tag -a v1 -m 'pour krakatoa9' }
    Assert-Historique 'nom d''étiquette' 'motif 4.*dans le nom' { $null = Lancer-Git tag krakatoa9 }
    Assert-Historique 'fusion' 'dans-la-fusion\.txt.* : motif 4' {
        $null = Lancer-Git checkout -q -b cote; Commit 'Côté'; $null = Lancer-Git checkout -q main; Commit 'Deux'
        $null = Lancer-Git merge -q --no-ff --no-commit cote; Texte 'dans-la-fusion.txt' 'krakatoa9'; Commit 'Fusion'
        Remove-Item "$depot/dans-la-fusion.txt"; Commit 'Après'; $null = Lancer-Git branch -D cote
    }

    # --- Un dossier de fichiers à publier ---
    $dist = Join-Path $banc 'dist'
    $null = New-Item -ItemType Directory $dist
    $vu = Garde @{ Dossier = $dist }
    Assert 'un dossier vide : rien de fouillé, échec' ($vu.Code -eq 2) $vu.Dit
    Texte 'sous/SHA256SUMS' 'abc' $dist
    $vu = Garde @{ Dossier = $dist }
    Assert 'un dossier propre : passe' ($vu.Code -eq 0) $vu.Dit
    $tenu = [IO.File]::Open("$dist/sous/SHA256SUMS", 'Open', 'Read', 'None')
    $vu = Garde @{ Dossier = $dist }
    $tenu.Dispose()
    Assert 'un fichier qui ne se lit pas : échec' ($vu.Code -ne 0) $vu.Dit
    Octets 'recif.exe' $cas['programme.exe'][1] $dist
    $vu = Garde @{ Dossier = $dist }
    Assert 'un programme qui dit le profil : refusé' ($vu.Code -eq 1 -and (Touche $vu 'recif.exe' 3)) $vu.Dit
    Remove-Item "$dist/recif.exe"
    Texte 'licence.txt' 'avis@example.org' $dist
    $sha = (Get-FileHash "$dist/licence.txt").Hash.ToLowerInvariant()
    $revue = "$listes/expertise.txt"
    Texte 'expertise.txt' "$sha 9 1 licence.txt  # auteur de la bibliothèque" $listes
    $vu = Garde @{ Dossier = $dist; Expertise = $revue }
    Assert 'un courriel public vérifié à cette empreinte' ($vu.Code -eq 0) $vu.Dit
    Texte 'licence.txt' 'autre@example.org' $dist
    $vu = Garde @{ Dossier = $dist; Expertise = $revue }
    Assert 'à courriel changé, expertise périmée' ($vu.Code -eq 1) $vu.Dit
    Texte 'licence.txt' 'krakatoa9' $dist
    $sha = (Get-FileHash "$dist/licence.txt").Hash.ToLowerInvariant()
    Texte 'expertise.txt' "$sha 4 1 licence.txt  # interdit" $listes
    $vu = Garde @{ Dossier = $dist; Expertise = $revue }
    Assert 'aucune expertise pour le vrai serveur' ($vu.Code -eq 1) $vu.Dit
    Remove-Item "$dist/licence.txt"
    foreach ($casProfil in @(
        @('dossier-abcdef', 11, 0),
        @('Users\Zorglub', 3, 1)
    )) {
        $octets = Ascii ("MZ`0 Inno Setup Setup Data (6.1.0)`0" + $casProfil[0])
        Octets 'installation.exe' $octets $dist
        $sha = Empreinte $octets
        Texte 'regardes.txt' "$sha vu installation.exe  # installeur examiné" $listes
        Texte 'expertise.txt' "$sha $($casProfil[1]) 1 installation.exe  # alerte vérifiée dans le binaire" $listes
        $vu = Garde @{ Dossier = $dist; Expertise = $revue }
        Assert "installeur, alerte de profil $($casProfil[1])" ($vu.Code -eq $casProfil[2]) $vu.Dit
    }
    Remove-Item "$dist/installation.exe"
    # La règle témoin reconnaît les octets du conteneur, puis aussi le texte extrait.
    Texte 'motifs.txt' "$motifs`nprojet regle ^PK|projet-temoin`n" $listes
    foreach ($contenu in 'ordinaire', 'projet-temoin') {
        $octets = Zip @{ 'note.txt' = (Ascii $contenu) }
        Octets 'archive.zip' $octets $dist
        $sha = Empreinte $octets
        Texte 'expertise.txt' "$sha 12 1 archive.zip  # conteneur vérifié" $listes
        $vu = Garde @{ Dossier = $dist; Expertise = $revue }
        Assert "expertise du zip, contenu $contenu" ($vu.Code -eq [int]($contenu -ne 'ordinaire')) $vu.Dit
    }
    Remove-Item "$dist/archive.zip"
    # LZMA2 brut de « test du flux de compression » répété, dans un bloc solide Inno.
    # La règle témoin repère trois octets du flux. Elle reste bloquante hors compression.
    $flux = [Convert]::FromHexString('e06fff005c5d003a194ace1cf6bd729b00865040913777dc295ab97e5aaffea00ea7380c822cf3e9599bd84bf1020ba72b00099404a500686035e64c6d00d673b2d5afdf9e01cbba0ac79b4cb52d12c4e363874916bba86c3102792d1dc24e3861fa0000')
    Texte 'motifs.txt' "$motifs`nprojet regle \x3a\x19J`n" $listes
    foreach ($cas in 'comprimé', 'avant', 'après', 'tronqué', 'brut', 'mixte') {
        $marque = [byte[]](58,25,74)
        $bloc = switch ($cas) {
            'avant' { $marque + $flux }
            'après' { $flux + $marque }
            'tronqué' { $flux[0..30] }
            'brut' { [byte[]](1,0,2) + $marque + 0 }
            'mixte' { $flux[0..($flux.Length - 2)] + [byte[]](2,0,2) + $marque + 0 }
            default { $flux }
        }
        $octets = [byte[]]($utf8.GetBytes("MZ`0Été à la mer 🌊`0zlb`u{1a}`u{10}") + $bloc + (Ascii "Inno Setup Setup Data (6.1.0)`0"))
        Octets 'installation.exe' $octets $dist
        $sha = Empreinte $octets
        Texte 'regardes.txt' "$sha vu installation.exe  # installeur examiné" $listes
        $vu = Garde @{ Dossier = $dist }
        Assert "Inno sans expertise, $cas" ($vu.Code -eq 1 -and (Touche $vu 'installation.exe' 12)) $vu.Dit
        $nombre = if ($cas -in 'avant','après','mixte') { 2 } else { 1 }
        Texte 'expertise.txt' "$sha 12 $nombre installation.exe  # flux vérifié après décompression" $listes
        $vu = Garde @{ Dossier = $dist; Expertise = $revue }
        Assert "Inno avec expertise, $cas" ($vu.Code -eq [int]($cas -ne 'comprimé')) $vu.Dit
    }
    Remove-Item "$dist/installation.exe"
    Texte 'motifs.txt' $motifs $listes
    Texte 'regardes.txt' "# empreinte état chemin`n" $listes

    # --- Un texte qui part hors de git ---
    foreach ($essai in @(@('propre', 'Récif 1.0', 0), @('à motif', 'corrigé sur krakatoa9', 1), @('au lien de session', 'https:\/\/claude.example\/code\/session_01Ab', 1), @('vide', '', 2))) {
        Texte 'notes.md' $essai[1] $banc
        $vu = Garde @{ Texte = (Join-Path $banc 'notes.md') }
        Assert "notes de version, texte $($essai[0])" ($vu.Code -eq $essai[2]) $vu.Dit
    }
    $vu = Garde @{ Dossier = (Join-Path $banc 'absent') }
    Assert 'un dossier absent : échec' ($vu.Code -eq 2) $vu.Dit

    # --- La liste elle-même ---
    foreach ($essai in @(
            @('absente', $null), @('vide', ''), @('sans aucun motif', "# rien`n`n"),
            @('motif trop court', "serveur texte ab`n"), @('forme inconnue', "serveur flou krakatoa9`n"),
            @('ligne incomplète', "serveur krakatoa9`n"), @('règle mal écrite', "cle regle (abc`n"),
            @('règle qui prend tout', "cle regle x*`n"),
            @('motif précis d''un genre qui se permet', "courriel texte rascasse.bleue`n"), @('fichier du mauvais codage', $null))) {
        Remove-Item "$listes/motifs.txt" -ErrorAction Ignore
        if ($null -ne $essai[1]) { Texte 'motifs.txt' $essai[1] $listes }
        if ($essai[0] -like '*codage') { Octets 'motifs.txt' (Ascii "dossier texte Épaves Secrètes") $listes }
        $vu = Garde @{ Tete = $true }
        Assert "liste, $($essai[0]) : échec" ($vu.Code -eq 2) $vu.Dit
    }
    Texte 'motifs.txt' $motifs $listes
    foreach ($essai in @(@('tout permettre', 'pseudo | * | * | pratique'), @('sans raison', 'pseudo | LICENSE | * |'), @('un genre qui ne se permet pas', 'serveur | a.txt | * | x'))) {
        Texte 'permis.txt' $essai[1] $listes
        $vu = Garde @{ Tete = $true }
        Assert "endroits permis, $($essai[0]) : échec" ($vu.Code -eq 2) $vu.Dit
    }
    Texte 'permis.txt' $permis $listes
    $vu = Garde @{ Depot = $dist; Tete = $true }
    Assert 'hors d''un dépôt : échec' ($vu.Code -eq 2) $vu.Dit

    # --- Le crochet, par de vrais envois vers le dépôt nu d'à côté ---
    $null = New-Item -ItemType Directory -Force "$depot/scripts/publiable", "$depot/.superpowers/prive"
    $ici = Split-Path -Parent $garde
    Copy-Item $garde "$depot/scripts/"
    Copy-Item (Join-Path $ici 'publiable/*') "$depot/scripts/publiable/" -Exclude 'essais.ps1'
    Copy-Item (Join-Path $ici 'publiable/pre-push') "$depot/.git/hooks/pre-push"
    Texte '.git/hooks/pre-push' ([IO.File]::ReadAllText("$depot/.git/hooks/pre-push").Replace("`r", ''))
    Texte '.gitignore' ".superpowers/`n"
    Texte 'scripts/publiable/permis.txt' $permis
    Texte 'scripts/publiable/regardes.txt' "$empreinte vu mer.png`n"
    Commit 'La garde'
    $null = Lancer-Git remote add origin $distant
    function Envoi([string]$Quoi, [bool]$Part, [string]$Attendu, [string[]]$Refs) {
        $dit = (git -C $depot push origin @Refs 2>&1 | Out-String -Width 4096)
        $code = $LASTEXITCODE
        Assert-Muette ($dit -replace [regex]::Escape($banc), '')
        Assert "envoi, $Quoi" (($code -eq 0) -eq $Part -and $dit -match $Attendu) $dit
    }
    Envoi 'sans liste : refusé' $false 'liste des motifs' 'main'
    Texte '.superpowers/prive/motifs.txt' $motifs
    Envoi 'propre : part' $true 'Rien de personnel' 'main'
    Texte 'neuf.txt' 'bonjour'; Commit 'Neuf'
    Envoi 'le suivant ne fouille que le neuf' $true '1 commit' 'main'
    Commit 'Un mot de krakatoa9'
    Envoi 'message : refusé' $false 'motif 4' 'main'
    $null = Lancer-Git reset -q --hard HEAD~1
    Texte 'neuf.txt' 'krakatoa9'; Commit 'A'; Texte 'neuf.txt' 'bonjour'; Commit 'B'
    Envoi 'passé par un commit du milieu : refusé' $false 'neuf\.txt.*motif 4' 'main'
    $null = Lancer-Git reset -q --hard HEAD~2
    Envoi 'nom de branche : refusé' $false 'motif 4.*dans le nom' 'main:refs/heads/pour-krakatoa9'
    $null = Lancer-Git tag -a v1 -m 'pour krakatoa9'
    Envoi 'message d''étiquette : refusé' $false 'motif 4' 'v1'
    $null = Lancer-Git tag -d v1; $null = Lancer-Git tag -a v1 -m 'Récif'
    Envoi 'étiquette propre : part' $true 'Rien de personnel' 'v1'
    # Un souvenir faux de ce qui est là-bas ne fait rien sauter.
    Texte 'oubli.txt' 'krakatoa9'; Commit 'Oubli'
    $null = Lancer-Git update-ref refs/remotes/origin/main HEAD
    Envoi 'le souvenir local de là-bas ne compte pas : refusé' $false 'oubli\.txt.*motif 4' 'main'
    $null = Lancer-Git reset -q --hard HEAD~1
    # C'est la garde commitée qui juge, pas celle de l'arbre de travail.
    Texte 'fuite.txt' 'krakatoa9'; Commit 'Fuite'
    $script = [IO.File]::ReadAllBytes("$depot/scripts/publiable.ps1")
    Texte 'scripts/publiable.ps1' 'exit 0'
    Envoi 'garde affaiblie sans commit : refusé' $false 'fuite\.txt.*motif 4' 'main'
    Octets 'scripts/publiable.ps1' $script
    $null = Lancer-Git reset -q --hard HEAD~1
    Envoi 'déjà à jour : passe' $true '.' 'main'
    Push-Location $depot
    $dit = ('' | & sh.exe .git/hooks/pre-push origin $distant 2>&1 | Out-String); $code = $LASTEXITCODE
    Pop-Location
    Assert 'le crochet, sans rien à envoyer : passe' ($code -eq 0 -and $dit -match 'déjà à jour') $dit
    Assert 'le crochet rappelle qu''un clone ne l''a pas' ($dit -match 'clone') $dit
    $null = Lancer-Git rm -q --cached scripts/publiable.ps1; $null = Lancer-Git commit -q -m 'Sans garde'
    Envoi 'sans le script commité : refusé' $false '.' 'main:refs/heads/autre'
    Assert 'rien de refusé n''est arrivé là-bas' ((git -C $distant log --all --format=%s) -join '|' -eq 'Neuf|La garde|Un')
} finally {
    foreach ($nom in $avant.Keys) { Poser-Variable $nom $avant[$nom] }
    Remove-Item -LiteralPath $banc -Recurse -Force -ErrorAction SilentlyContinue
}
Write-Host "$faites essais, $($ratees.Count) ratés"
[Console]::OutputEncoding = $codage
if ($ratees.Count) { exit 1 }
exit 0
