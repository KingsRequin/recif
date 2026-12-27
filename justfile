# Recettes communes : `just verifier`, `just installer`, `just rendu` (détails dans CLAUDE.md).
set windows-shell := ["pwsh.exe", "-NoLogo", "-NoProfile", "-Command"]

# Mise en forme (rustfmt --check), clippy (-D warnings) puis tous les tests du workspace
verifier:
    .\scripts\verifier.ps1

# Pose la DLL du lecteur vidéo dans vendor\mpv, son empreinte vérifiée (R274)
mpv:
    .\scripts\mpv.ps1

# Compile en release et installe Récif (%LOCALAPPDATA%\Programs\Recif\), avec la DLL de mpv ; sans
# elle (hors ligne), Récif s'installe quand même, et la vidéo dit qu'elle manque
installer:
    try { .\scripts\mpv.ps1 } catch { Write-Warning "Lecteur vidéo : $_" }
    .\scripts\install.ps1

# De même, sans toucher au clic droit de Windows, au paquet, à l'interrupteur ni à la porte
installer-sans-lien:
    try { .\scripts\mpv.ps1 } catch { Write-Warning "Lecteur vidéo : $_" }
    .\scripts\install.ps1 -SansLien

# Rend outils/rendus/<nom>.toml hors écran à 1,0 et 1,5 dans target/rendus (thème sombre ou clair)
rendu nom theme="sombre":
    .\scripts\rendu.ps1 -Noms {{nom}} -Theme {{theme}}

# Rend chaque scénario de outils/rendus en sombre, puis quelques-uns en clair (scripts/rendu.ps1)
rendu-tout:
    .\scripts\rendu.ps1 -Tout

# Cherche des défauts par les essais par règles, d'une graine neuve et avec plus de tirages que la suite
# ordinaire : `just chercher`, `just chercher 100`, `just chercher 20 123456` pour rejouer
chercher fois="20" graine="0":
    .\scripts\chercher.ps1 -Fois {{fois}} -Graine {{graine}}
