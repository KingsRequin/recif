"""Contraste APCA (0.0.98G-4g) de couples texte/fond.

    python -I apca.py <texte> <fond> [<texte> <fond> ...]

Une couleur s'écrit #RGB, #RRGGBB, ou #RRGGBBAA+#RRGGBB pour une couleur transparente posée sur
une autre (la couleur réellement vue est calculée). Exemple :
    python -I apca.py "#ECEFF2" "#1C1F23" "#FFFFFF" "#3A6EA580+#101418"

Seuils de Récif : tout texte Lc 75 au moins ; une icône seule porteuse de sens Lc 60.
"""
import sys

sys.stdout.reconfigure(encoding="utf-8")  # pyright: ignore[reportAttributeAccessIssue]


def rvb(texte: str) -> tuple[float, float, float]:
    """Couleur vue, en 0..1, après composition éventuelle d'une couleur transparente sur une base."""
    if "+" in texte:
        dessus, dessous = texte.split("+", 1)
        haut = dessus.strip().lstrip("#")
        if len(haut) != 8:
            sys.exit(f"Couleur transparente attendue en #RRGGBBAA : {dessus}")
        a = int(haut[6:8], 16) / 255
        h = rvb("#" + haut[:6])
        b = rvb(dessous)
        return tuple(a * x + (1 - a) * y for x, y in zip(h, b))  # type: ignore[return-value]
    h = texte.strip().lstrip("#")
    if len(h) == 3:
        h = "".join(c * 2 for c in h)
    if len(h) != 6:
        sys.exit(f"Couleur illisible : {texte}")
    return tuple(int(h[i:i + 2], 16) / 255 for i in (0, 2, 4))  # type: ignore[return-value]


def luminance(c: tuple[float, float, float]) -> float:
    r, g, b = c
    y = 0.2126729 * r ** 2.4 + 0.7151522 * g ** 2.4 + 0.0721750 * b ** 2.4
    return y + (0.022 - y) ** 1.414 if y < 0.022 else y


def lc(texte: str, fond: str) -> float:
    yt, yf = luminance(rvb(texte)), luminance(rvb(fond))
    if abs(yf - yt) < 0.0005:
        return 0.0
    if yf > yt:  # texte sombre sur fond clair
        s = (yf ** 0.56 - yt ** 0.57) * 1.14
        return 0.0 if s < 0.1 else (s - 0.027) * 100
    s = (yf ** 0.65 - yt ** 0.62) * 1.14  # texte clair sur fond sombre
    return 0.0 if s > -0.1 else (s + 0.027) * 100


def hexa(c: tuple[float, float, float]) -> str:
    return "#" + "".join(f"{round(x * 255):02X}" for x in c)


if __name__ == "__main__":
    args = sys.argv[1:]
    if not args or len(args) % 2:
        sys.exit(__doc__)
    for t, f in zip(args[::2], args[1::2]):
        v = abs(lc(t, f))
        note = "texte OK" if v >= 75 else ("icône seule OK" if v >= 60 else "TROP FAIBLE")
        print(f"Lc {v:5.1f}  {note:13}  texte {t} ({hexa(rvb(t))})  sur  {f} ({hexa(rvb(f))})")
