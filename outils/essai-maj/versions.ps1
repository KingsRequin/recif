# Ne modifier que le paquet de l'exe. Les dépendances restent celles du verrou du dépôt.
function Get-FichiersDeVersion([string]$App, [string]$Verrou, [string]$Version) {
    $heritage = [regex]'(?m)^version\.workspace = true(?=\r?$)'
    $numero = [regex]'(?m)^(name = "recif"\r?\n)version = "\d+\.\d+\.\d+"(?=\r?$)'
    if ($heritage.Matches($App).Count -ne 1) { throw 'app/Cargo.toml : version héritée introuvable ou ambiguë' }
    if ($numero.Matches($Verrou).Count -ne 1) { throw 'Cargo.lock : paquet recif introuvable ou ambigu' }
    $ligne = 'version = "' + $Version + '"'
    @{ App = $heritage.Replace($App, $ligne); Verrou = $numero.Replace($Verrou, '$1' + $ligne) }
}
