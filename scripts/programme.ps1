# Lit un programme de Windows 64 bits (PE32+) sans le lancer (chargé par « . ») : controler.ps1 et
# outils\comparer-variantes.ps1.
#Requires -Version 7

# `Machine` (0x8664 : x64), `Sections` (nom, adresse, taille et place dans le fichier) et `Bibliotheques`, celles qu'il
# demande au lancement ou plus tard, en minuscules.
function Read-Programme([string]$Fichier) {
    $octets = [IO.File]::ReadAllBytes($Fichier)
    $u16 = { param($place) [int][BitConverter]::ToUInt16($octets, $place) }
    $u32 = { param($place) [int64][BitConverter]::ToUInt32($octets, $place) }
    $entete = if ($octets.Length -gt 0x40 -and $octets[0] -eq 0x4d -and $octets[1] -eq 0x5a) { & $u32 0x3c }
    if (-not $entete -or (& $u32 $entete) -ne 0x4550 -or (& $u16 ($entete + 24)) -ne 0x20b) {
        throw "$(Split-Path -Leaf $Fichier) n'est pas un programme 64 bits"
    }
    $table = $entete + 24 + (& $u16 ($entete + 20))
    $sections = foreach ($n in 0..((& $u16 ($entete + 6)) - 1)) {
        $ici = $table + 40 * $n
        [pscustomobject]@{
            Nom     = [Text.Encoding]::ASCII.GetString($octets, $ici, 8).TrimEnd([char]0)
            Adresse = & $u32 ($ici + 12)
            Taille  = & $u32 ($ici + 16)
            Place   = & $u32 ($ici + 20)
        }
    }
    $placer = {
        param($adresse)
        $s = $sections | Where-Object { $adresse -ge $_.Adresse -and $adresse -lt $_.Adresse + $_.Taille } | Select-Object -First 1
        if (-not $s) { throw 'une adresse hors des sections' }
        $adresse - $s.Adresse + $s.Place
    }
    # Les tables des imports, puis des imports différés : le pas de leurs lignes, et où s'y trouve l'adresse du nom.
    $noms = foreach ($t in @(1, 20, 12), @(13, 32, 4)) {
        $adresse = & $u32 ($entete + 24 + 112 + 8 * $t[0])
        if (-not $adresse) { continue }
        for ($ligne = & $placer $adresse; ($nom = & $u32 ($ligne + $t[2])); $ligne += $t[1]) {
            $debut = & $placer $nom
            $fin = [Array]::IndexOf($octets, [byte]0, [int]$debut)
            [Text.Encoding]::ASCII.GetString($octets, $debut, $fin - $debut).ToLowerInvariant()
        }
    }
    [pscustomobject]@{ Machine = & $u16 ($entete + 4); Sections = @($sections); Bibliotheques = @($noms) }
}
