# Compte les chemins de compilation restés dans des programmes : ceux du compte, de cargo, de rustup et du dépôt de ce PC,
# sous leur nom long, leur nom court ou celui de Git Bash ; et, de n'importe quel PC, tout dossier de compte et tout chemin
# d'un disque vers un fichier de code. Il ne montre que des nombres, jamais un chemin. Sort 1 s'il en reste un, ou si un
# fichier ne se lit pas comme un programme de Récif. Il ne juge pas les dossiers que Récif propose lui-même, ni le nom du
# compte écrit seul, qui peut être un mot ordinaire.
#   .\scripts\chemins.ps1 [programme…]     (sans rien : les trois programmes de target\publie)
#Requires -Version 7
param([Parameter(ValueFromRemainingArguments)][string[]]$Programmes)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'dossiers-de-compilation.ps1')
if (-not $Programmes) {
    $Programmes = 'recif.exe', 'recif-porte.exe', 'recif_menu.dll' | ForEach-Object { Join-Path $Depot 'target\publie' $_ }
}

# Deux motifs par genre, pour un octet par lettre et pour deux, dans un texte où chaque caractère vaut un octet. Une barre
# y vaut l'autre, doublée ou non, et `c:` se dit aussi /c, /mnt/c ou /cygdrive/c.
function Get-Motif([string]$chemin) {
    $disque, $suite = $chemin.TrimEnd('\', '/') -split '[\\/]+'
    $octets = $suite | ForEach-Object { [Text.Encoding]::Latin1.GetString([Text.Encoding]::UTF8.GetBytes($_)).ToLowerInvariant() }
    $lettre = $disque.TrimEnd(':').ToLowerInvariant()
    (@("(?:${lettre}:|/(?:mnt/|cygdrive/)?$lettre)") + @($octets | ForEach-Object { [regex]::Escape($_) })) -join '[\\/]+'
}
# Le même, en UTF-16 : chaque unité suivie de son second octet. Tout chemin de Windows s'y écrit.
function ConvertTo-Large([string]$texte) {
    [regex]::Escape([Text.Encoding]::Latin1.GetString([Text.Encoding]::Unicode.GetBytes($texte)).ToLowerInvariant())
}
function Get-MotifLarge([string]$chemin) {
    $disque, $suite = $chemin.TrimEnd('\', '/') -split '[\\/]+'
    $lettre = $disque.TrimEnd(':')
    $debut = "(?:$(ConvertTo-Large "${lettre}:")|$(ConvertTo-Large '/')(?:$(ConvertTo-Large 'mnt/')|$(ConvertTo-Large 'cygdrive/'))?$(ConvertTo-Large $lettre))"
    (@($debut) + @($suite | ForEach-Object { ConvertTo-Large $_ })) -join '(?:[\\/]\x00)+'
}

$lieux = [ordered]@{
    compte = $env:USERPROFILE
    cargo  = $DossierCargo
    rustup = $DossierRustup
    depot  = $Depot
    sortie = $DossierCible
}
$motifs = [ordered]@{}
$systeme = New-Object -ComObject Scripting.FileSystemObject
foreach ($genre in $lieux.Keys) {
    # Le nom court (QUELQU~1), là où le disque en donne un.
    $noms = @($lieux[$genre]; if (Test-Path -LiteralPath $lieux[$genre]) { $systeme.GetFolder($lieux[$genre]).ShortPath }) |
        Where-Object { $_ } | Sort-Object -Unique
    $motifs[$genre] = (@($noms | ForEach-Object { Get-Motif $_ }) -join '|'), (@($noms | ForEach-Object { Get-MotifLarge $_ }) -join '|')
}
# Le compte de n'importe quel PC, celui d'une machine de compilation compris.
$motifs['comptes'] = @(
    '(?:[a-z]:|/[a-z])[\\/]+users[\\/]+[^\x00-\x20"<>|*?:\\/]'
    "(?:[a-z]\x00:\x00|/\x00[a-z]\x00)(?:[\\/]\x00)+$(ConvertTo-Large 'users')(?:[\\/]\x00)+[^\x00-\x20`"<>|*?:\\/]"
)
# De n'importe quel PC : un disque, puis un fichier de code, d'objet ou de débogage. Rust colle ses textes bout à bout : rien
# ne sépare forcément l'extension de la suite. Une adresse (http://…) n'en est pas un. En un octet par lettre, puis en deux.
$sures = 'rs', 'slint', 'cpp', 'cxx', 'hpp', 'pdb', 'rlib'
$courtes = 'c', 'cc', 'h', 'asm', 'obj', 'lib'
$interdits = '\x00-\x1f"<>|*?:'
$large = { param($noms) ($noms | ForEach-Object { ($_.ToCharArray() | ForEach-Object { "$_\x00" }) -join '' }) -join '|' }
$motifs['source'] = @(
    "(?<=[a-z]):[\\/](?!/)[^$interdits]{1,250}?\.(?:$($sures -join '|')|(?:$($courtes -join '|'))(?![a-z0-9]))"
    "(?<=[a-z]\x00):\x00[\\/]\x00(?!/)(?:[^$interdits]\x00){1,250}?\.\x00(?:$(& $large $sures)|(?:$(& $large $courtes))(?![a-z0-9]\x00))"
)

# En C# : PowerShell fait relire par l'antivirus chaque texte donné à une méthode, 7 s pour 50 Mo. Tout en minuscules, plutôt
# qu'une recherche sans casse.
Add-Type -TypeDefinition @'
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
public static class Chemins {
    public static int[] Compter(string programme, string[] motifs) {
        var texte = Encoding.Latin1.GetString(File.ReadAllBytes(programme)).ToLowerInvariant();
        // Rien de lu ne prouve rien : un programme, et un texte que chacun des trois contient.
        if (!texte.StartsWith("mz") || !texte.Contains("recif")) return null;
        return motifs.Select(m => Regex.Matches(texte, m, RegexOptions.CultureInvariant).Count).ToArray();
    }
}
'@
$tous = [string[]]($motifs.Values | ForEach-Object { $_ })
$reste = 0
foreach ($programme in $Programmes) {
    $nombres = [Chemins]::Compter((Resolve-Path -LiteralPath $programme).ProviderPath, $tous)
    if (-not $nombres) { throw "$(Split-Path -Leaf $programme) ne se lit pas comme un programme de Récif" }
    $rang = 0
    $comptes = foreach ($genre in $motifs.Keys) {
        "$genre $($nombres[$rang] + $nombres[$rang + 1])"
        $rang += 2
    }
    $reste += ($nombres | Measure-Object -Sum).Sum
    Write-Host ('{0,-16} {1}' -f (Split-Path -Leaf $programme), ($comptes -join ', '))
}
if ($reste) {
    Write-Host 'Des chemins de compilation restent : ne pas publier. Un chemin compté dans deux genres compte deux fois.'
    exit 1
}
Write-Host 'Aucun chemin de compilation.'
exit 0
