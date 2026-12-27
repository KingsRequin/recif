# La garde de tout envoi public (R3027) : elle refuse ce qui porte un motif personnel. Elle fouille les noms, les textes
# dans chaque codage, les métadonnées des images, les archives, les programmes, les messages, les auteurs et les étiquettes de
# git. Elle dit le fichier et le rang du motif, jamais le motif.
#
#   .\scripts\publiable.ps1                    tout l'historique du dernier commit, et les étiquettes : ce que recevrait un
#                                              dépôt neuf
#   .\scripts\publiable.ps1 -Tete              les fichiers du dernier commit seulement
#   .\scripts\publiable.ps1 -Dossier dist      des fichiers à joindre à une Release
#   .\scripts\publiable.ps1 -Texte notes.md    un texte qui part hors de git : notes de version, description
#
# Le code rendu : 0, rien ; 1, refusé ; 2, la garde n'a pas pu faire son travail. Seul 0 laisse partir.
#
# La liste des genres est fermée : textes, zip, gzip et tar s'ouvrent en entier. Tout le reste, un exe compris, et tout octet
# caché après la fin d'un fichier, se fouille au mieux, puis se regarde et s'inscrit par son empreinte.
#
# Trois listes. `.superpowers/prive/motifs.txt`, hors de git : une ligne par motif, « genre forme motif », où la forme est
# `texte`, `mot` (entier) ou `regle` (expression régulière) ; le rang est le numéro de la ligne. `publiable/permis.txt` : où le
# pseudo, un courriel ou une adresse d'exemple peuvent paraître, et pourquoi. `publiable/regardes.txt` : l'empreinte de chaque
# fichier que quelqu'un a regardé en entier, puisqu'un texte dans des pixels ne se cherche pas.
#
# Le crochet `publiable/pre-push`, copié dans `.git/hooks`, la lance avant chaque envoi. Un clone ne le reçoit pas.
#Requires -Version 7
[CmdletBinding(DefaultParameterSetName = 'Historique')]
param(
  [Parameter(Mandatory, ParameterSetName = 'Tete')] [switch] $Tete,
  [Parameter(Mandatory, ParameterSetName = 'Dossier')] [string[]] $Dossier,
  [Parameter(ParameterSetName = 'Dossier')] [string] $Expertise,
  [Parameter(Mandatory, ParameterSetName = 'Texte')] [string] $Texte,
  [Parameter(Mandatory, ParameterSetName = 'Crochet')] [switch] $Crochet,
  [Parameter(ParameterSetName = 'Crochet')] [string] $Adresse,
  [string] $Depot = (Split-Path -Parent $PSScriptRoot),
  [string] $Motifs,
  [string] $Permis = (Join-Path $PSScriptRoot 'publiable/permis.txt'),
  [string] $Regardes = (Join-Path $PSScriptRoot 'publiable/regardes.txt')
)

$ErrorActionPreference = 'Stop'
# Git montre la sortie d'un crochet telle quelle.
if ($Crochet) { [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false) }
try {
  if (-not ('Recif.Publiable.Garde' -as [type])) {
    Add-Type -Path (Get-ChildItem (Join-Path $PSScriptRoot 'publiable/*.cs')).FullName -CompilerOptions '-optimize+' -IgnoreWarnings
  }
  # Un chemin relatif part du dossier courant de PowerShell, que .NET ne connaît pas.
  $entiers = { param($chemins) , [string[]]@($chemins | ForEach-Object { $PSCmdlet.GetUnresolvedProviderPathFromPSPath($_) }) }
  $garde = [Recif.Publiable.Garde]::new($Depot, $Motifs, $Permis, $Regardes, $Crochet)
  switch ($PSCmdlet.ParameterSetName) {
    'Tete' { $garde.Tete($Depot) }
    'Dossier' {
      if ($Expertise) { $garde.Expertise((& $entiers $Expertise)[0]) }
      $garde.Dossiers((& $entiers $Dossier))
    }
    'Texte' { $garde.Texte((& $entiers $Texte)[0]) }
    'Crochet' { $garde.Envoi($Depot, $Adresse, [Console]::In.ReadToEnd()) }
    default { $garde.Historique($Depot) }
  }
  $code = $garde.Conclure({ param($ligne) Write-Host $ligne })
  $pose = 'cp scripts/publiable/pre-push "$(git rev-parse --git-path hooks/pre-push)"'
  if ($Crochet) { Write-Host "Un clone de ce dépôt n'a pas ce crochet : l'y poser par  $pose" }
  elseif ($PSCmdlet.ParameterSetName -in 'Tete', 'Historique' -and
    -not [Recif.Publiable.Garde]::CrochetPose($Depot, (Join-Path $PSScriptRoot 'publiable/pre-push'))) {
    Write-Host "Le crochet n'est pas posé ici, ou n'est plus celui-ci : rien ne garde les envois. Le poser par  $pose"
  }
} catch {
  # Une erreur de Windows ou de .NET peut citer un chemin : seuls nos propres messages se disent.
  $cause = $_.Exception
  while ($cause.InnerException) { $cause = $cause.InnerException }
  $dit = if ($cause.GetType().FullName -eq 'Recif.Publiable.Refus') { $cause.Message }
  else { "erreur imprévue ($($cause.GetType().Name), ligne $($_.InvocationInfo.ScriptLineNumber))" }
  Write-Host "La garde n'a pas pu fouiller : $dit. Rien ne doit partir."
  $code = 2
}
exit $code
