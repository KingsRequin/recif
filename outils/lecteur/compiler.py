"""Compile la libmpv de Récif : LGPL, réduite à la lecture de fichiers, en une seule DLL. Windows x64, Python 3.12, git.

    python -I -X utf8 outils/lecteur/compiler.py <dossier de travail> [--coeurs N]

Tout est fixé : sources.tsv (les sources), chaine.tsv (compilateur et outils, sans rien d'installé), composants.txt (ce que
FFmpeg sait lire). Le dossier de travail (chemin court, sans espace ; 6 Go) garde les paquets et chaque étape finie : relancé,
le script reprend. `construit/` et `pose/` effacés, il refait tout. À la fin, dans `rendu/` : la DLL, nommée par son
empreinte, l'archive de ses sources et de cette recette, et ce qui les accompagne dans la même Release. avis.py passe avant de rendre quoi que ce soit.
"""
import argparse
import hashlib
import os
import shutil
import subprocess
import sys
import tarfile
import zipfile
from pathlib import Path

ICI = Path(__file__).resolve().parent
sys.path.insert(0, str(ICI))
import avis  # noqa: E402
import sources  # noqa: E402

RECETTE = ["compiler.py", "sources.py", "avis.py", "sources.tsv", "chaine.tsv", "execution.tsv", "composants.txt", "formules.tsv", "exceptions.tsv"]

# Où vont les sources dont une autre a besoin chez elle.
CHEZ = {
    "fast_float": "libplacebo/3rdparty/fast_float",
    "jinja": "libplacebo/3rdparty/jinja",
    "markupsafe": "libplacebo/3rdparty/markupsafe",
    "vulkan-headers": "libplacebo/3rdparty/Vulkan-Headers",
    "glslang": "shaderc/third_party/glslang",
    "spirv-tools": "shaderc/third_party/spirv-tools",
    "spirv-headers": "shaderc/third_party/spirv-headers",
}

# Les licences de ce que la DLL contient, à donner avec elle. Sous « ou ultérieure », les fichiers de LGPL 2.1 s'accordent avec ceux
# d'Apache 2.0 par la LGPL 3, qui complète la GPL 3 : c'est elle que suit la DLL entière.
LICENCES = (
    ("mpv, FFmpeg, FriBidi, libplacebo : LGPL 2.1 ou ultérieure", "construit/ffmpeg/COPYING.LGPLv2.1"),
    ("la DLL entière : LGPL 3", "construit/ffmpeg/COPYING.LGPLv3"),
    ("la GPL 3, que la LGPL 3 complète", "construit/ffmpeg/COPYING.GPLv3"),
    ("mpv : auteurs et fichiers", "construit/mpv/Copyright"),
    ("FFmpeg : fichiers d'une autre licence (this software is based in part on the work of the Independent JPEG Group)", "construit/ffmpeg/LICENSE.md"),
    ("dav1d", "construit/dav1d/COPYING"),
    ("libass", "construit/libass/COPYING"),
    ("FreeType : ce fichier emploie le travail du FreeType Project (https://freetype.org)", "construit/freetype/docs/FTL.TXT"),
    ("HarfBuzz", "construit/harfbuzz/COPYING"),
    ("zlib", "construit/zlib/LICENSE"),
    ("fast_float", "construit/libplacebo/3rdparty/fast_float/LICENSE-MIT"),
    ("shaderc, SPIRV-Tools, SPIRV-Cross : Apache 2.0", "construit/shaderc/LICENSE"),
    ("glslang", "construit/shaderc/third_party/glslang/LICENSE.txt"),
    ("SPIRV-Headers", "construit/shaderc/third_party/spirv-headers/LICENSE"),
    ("LLVM (libc++, compiler-rt)", "outils/llvm-mingw/*/LICENSE.TXT"),
    ("mingw-w64", "outils/llvm-mingw/*/x86_64-w64-mingw32/share/mingw32/COPYING.MinGW-w64-runtime.txt"),
    ("winpthreads", "outils/llvm-mingw/*/x86_64-w64-mingw32/share/mingw32/COPYING.winpthreads.txt"),
)
# Ce dont on lit les sources, sans le compiler : la chaîne le donne déjà compilé.
PARTIES = {
    "llvm-project": ("compiler-rt/lib/builtins/", "libc/", "libcxx/include/", "libcxx/src/", "libcxxabi/include/", "libcxxabi/src/",
                     "libunwind/include/", "libunwind/src/"),
    "mingw-w64": ("mingw-w64-crt/", "mingw-w64-headers/", "mingw-w64-libraries/winpthreads/"),
}
# Nos seules retouches : fichier, ce qu'il dit, ce qu'il dira. La LGPL veut que chaque fichier changé le dise, avec la date.
# - mpv.rc : les propriétés de la DLL annonceraient la GPL de mpv entier, faux avec `-Dgpl=false`.
# - vd_lavc.c : un fichier abîmé dont aucun décodeur ne veut ferait essayer le décodeur du processeur sans fin (relevé dans 0.42.0 et dans cette version).
RETOUCHES = [
    ("mpv/osdep/mpv.rc", "mpv is distributed under the terms of the GNU General Public License Version 2 or later.",
     "Built for Recif with -Dgpl=false: GNU Lesser General Public License Version 2.1 or later."),
    ("mpv/osdep/mpv.rc", " * This file is part of mpv.\n",
     " * This file is part of mpv.\n * Changed for Recif on 2026-12-27: the licence and the name of the file.\n"),
    ("mpv/osdep/mpv.rc", '"OriginalFilename", "mpv.exe"', '"OriginalFilename", "libmpv-2.dll"'),
    ("mpv/video/decode/vd_lavc.c", " * This file is part of mpv.\n",
     " * This file is part of mpv.\n * Changed for Recif on 2026-12-27: give up when the software decoder fails too.\n"),
    ("mpv/video/decode/vd_lavc.c", "} while (!ctx->avctx);\n    }\n", "} while (!ctx->avctx && ctx->use_hwdec);\n    }\n"),
    ("mpv/video/decode/vd_lavc.c", "} while (!ctx->avctx);\n\n", "} while (!ctx->avctx && ctx->use_hwdec);\n\n"),
]

# Un fichier piégé doit faire tomber Récif plutôt que d'écrire dans sa pile ; une fonction que rien n'appelle s'en va.
DRAPEAUX = ["-fstack-protector-strong", "-ffunction-sections", "-fdata-sections"]


LISEZ_MOI = """{nom}.dll : libmpv pour Récif, un lecteur vidéo sous LGPL 3 (textes et auteurs : {nom}-licences.txt).
Elle se remplace : une libmpv x64 à vous, posée sous le même nom à côté de recif.exe, est prise telle quelle.
Pour la refaire sous Windows x64, avec Python 3.12, git et 6 Go libres : mettre colis/ dans un dossier neuf au chemin court,
sans espace ni accent, puis : python -I -X utf8 recette/compiler.py <ce dossier>. Le compilateur et ses outils se téléchargent seuls.
La DLL est alors dans <ce dossier>/rendu, la même à l'octet près. Ce que nous changeons aux sources est dans RETOUCHES (compiler.py).
"""


class Atelier:
    def __init__(self, travail: Path, coeurs: int):
        self.travail, self.coeurs = travail, coeurs
        self.colis, self.outils = travail / "colis", travail / "outils"
        self.construit, self.pose, self.rendu = travail / "construit", travail / "pose", travail / "rendu"
        self.msys = self.outils / "msys2" / "msys64"
        self.meson = self.outils / "meson" / "meson-1.13.1" / "meson.py"
        self.env: dict[str, str] = {}

    # --- Outils et sources ---

    def preparer(self) -> None:
        for paquet in sources.lire_manifeste(ICI / "chaine.tsv"):
            fichier = sources.prendre(*paquet, dans=self.colis)
            ou = "msys2/msys64" if paquet[0] in ("make", "pkgconf", "diffutils") else paquet[0]
            self.une_fois(f"outil-{paquet[0]}", lambda: extraire(fichier, self.outils / ou))
        for paquet in sources.lire_manifeste(ICI / "sources.tsv"):
            fichier = sources.prendre(*paquet, dans=self.colis)
            ou = self.construit / CHEZ.get(paquet[0], paquet[0])
            self.une_fois(f"source-{paquet[0]}", lambda: extraire(fichier, ou, sans_racine=True))
        for paquet in sources.lire_manifeste(ICI / "execution.tsv"):
            fichier = sources.prendre(*paquet, dans=self.colis)
            self.une_fois(f"source-{paquet[0]}", lambda: extraire(fichier, self.construit / "execution" / paquet[0], sans_racine=True, seulement=PARTIES[paquet[0]]))
        # Clang a le sien ; celui de mingw-w64, venu de GCC sous GPL (avec une exception), ne s'ouvre jamais, mais Clang le dirait lu.
        next(self.outils.glob("llvm-mingw/*/include")).joinpath("stdarg.h").unlink(missing_ok=True)
        (self.construit / "execution/mingw-w64/mingw-w64-headers/crt/stdarg.h").unlink(missing_ok=True)
        self.une_fois("source-retouches", self.retoucher)
        # Rien d'installé sur le PC ne sert : ni compilateur, ni outil, ni variable.
        (self.travail / "tmp").mkdir(exist_ok=True)
        chemins = [
            next(self.outils.glob("llvm-mingw/*/bin")),
            next(self.outils.glob("cmake/*/bin")),
            next(self.outils.glob("nasm/*/nasm.exe")).parent,
            self.outils / "ninja",
            self.msys / "usr" / "bin",
            Path(os.environ["SystemRoot"], "System32"),
        ]
        drapeaux = " ".join([*DRAPEAUX, f"-ffile-prefix-map={self.travail.as_posix()}=."])
        self.env = {
            "PATH": ";".join(map(str, chemins)),
            "SystemRoot": os.environ["SystemRoot"],
            "TEMP": str(self.travail / "tmp"),
            "TMP": str(self.travail / "tmp"),
            "CC": "clang",
            "CXX": "clang++",
            "CFLAGS": drapeaux,
            "CXXFLAGS": drapeaux,
            "PKG_CONFIG_LIBDIR": self.a_la_msys(self.pose / "lib" / "pkgconfig"),
            "SOURCE_DATE_EPOCH": "1798329600",
            "LC_ALL": "C",
            "PYTHONUTF8": "1",
        }

    def retoucher(self) -> None:
        for nom, ancien, nouveau in RETOUCHES:
            fichier = self.construit / nom
            texte = fichier.read_text(encoding="utf-8")
            if texte.count(ancien) != 1:
                sys.exit(f"{nom} n'est plus celui que RETOUCHES change")
            fichier.write_text(texte.replace(ancien, nouveau), encoding="utf-8", newline="\n")

    def une_fois(self, nom: str, faire) -> None:
        fait = self.construit / ".faits" / nom if not nom.startswith("outil-") else self.outils / ".faits" / nom
        if fait.exists():
            return
        print(f"== {nom}", flush=True)
        faire()
        fait.parent.mkdir(parents=True, exist_ok=True)
        fait.touch()

    def a_la_msys(self, chemin: Path) -> str:
        return f"/{chemin.drive[0].lower()}{chemin.as_posix()[2:]}"

    def lancer(self, *mots, dans: Path) -> None:
        journal = self.travail / "journal.txt"
        with journal.open("a", encoding="utf-8") as sortie:
            print(">", *mots, file=sortie, flush=True)
            code = subprocess.run([str(m) for m in mots], cwd=dans, env=self.env, stdin=subprocess.DEVNULL, stdout=sortie,
                                  stderr=subprocess.STDOUT, check=False, executable=shutil.which(str(mots[0]), path=self.env["PATH"])).returncode
        if code:
            fin = journal.read_text(encoding="utf-8", errors="replace").splitlines()[-40:]
            sys.exit("\n".join([*fin, f"ÉCHEC ({code}), voir {journal}"]))

    # --- Façons de compiler ---

    def par_meson(self, nom: str, *options: str, installer: bool = True) -> None:
        def faire():
            source = self.construit / nom
            natif = self.construit / "natif.ini"
            natif.write_text(
                "[binaries]\nc = 'clang'\ncpp = 'clang++'\nar = 'llvm-ar'\nstrip = 'llvm-strip'\nwindres = 'llvm-windres'\n"
                "pkg-config = 'pkgconf'\nnasm = 'nasm'\n", encoding="utf-8")
            self.lancer(sys.executable, "-I", self.meson, "setup", "recif", ".", f"--prefix={self.pose.as_posix() if installer else 'C:/recif'}", "--libdir=lib",
                        "--buildtype=release", "--default-library=static", "--wrap-mode=nodownload", "-Dauto_features=disabled",
                        "--native-file=../natif.ini", *options, dans=source)
            self.lancer("ninja", "-C", "recif", f"-j{self.coeurs}", dans=source)
            if installer:
                self.lancer(sys.executable, "-I", self.meson, "install", "-C", "recif", "--no-rebuild", dans=source)
        self.une_fois(nom, faire)

    def par_cmake(self, nom: str, *options: str) -> None:
        def faire():
            source = self.construit / nom
            self.lancer("cmake", "-G", "Ninja", "-S", ".", "-B", "recif", "-DCMAKE_BUILD_TYPE=Release", "-DBUILD_SHARED_LIBS=OFF",
                        "-DCMAKE_EXPORT_COMPILE_COMMANDS=ON", f"-DCMAKE_INSTALL_PREFIX={self.pose.as_posix()}",
                        "-DCMAKE_INSTALL_LIBDIR=lib", f"-DPython3_EXECUTABLE={Path(sys.executable).as_posix()}",
                        f"-DPython_EXECUTABLE={Path(sys.executable).as_posix()}", *options, dans=source)
            self.lancer("ninja", "-C", "recif", f"-j{self.coeurs}", dans=source)
            self.lancer("cmake", "--install", "recif", dans=source)
        self.une_fois(nom, faire)

    def ffmpeg(self) -> None:
        source = self.construit / "ffmpeg"
        choix = []
        for ligne in (ICI / "composants.txt").read_text(encoding="utf-8").splitlines():
            if ligne and not ligne.startswith("#"):
                genre, *noms = ligne.split()
                choix += [f"--enable-{genre}={nom}" for nom in noms]
        debut = (self.travail / "journal.txt").stat().st_size if (self.travail / "journal.txt").exists() else 0
        # Ni `--enable-gpl`, ni `--enable-nonfree`. Le préfixe se lit dans la DLL : il ne dit rien du PC.
        self.lancer("sh", "./configure", "--prefix=/recif", "--target-os=mingw64", "--arch=x86_64", "--cc=clang", "--cxx=clang++",
                    "--ar=llvm-ar", "--nm=llvm-nm", "--ranlib=llvm-ranlib", "--strip=llvm-strip", "--windres=llvm-windres",
                    "--pkg-config=pkgconf", "--pkg-config-flags=--static", f"--extra-cflags={' '.join(DRAPEAUX)}",
                    "--extra-ldflags=-static", "--enable-static", "--disable-shared", "--disable-debug", "--disable-doc", "--disable-programs",
                    "--disable-autodetect", "--disable-everything", "--disable-network", "--disable-avdevice", "--enable-w32threads",
                    "--enable-d3d11va", "--enable-zlib", "--enable-libdav1d", *choix, dans=source)
        with (self.travail / "journal.txt").open("rb") as lu:
            lu.seek(debut)
            dit = lu.read().decode("utf-8", errors="replace")
        inconnus = [ligne for ligne in dit.splitlines() if "did not match anything" in ligne]
        if inconnus:
            sys.exit("\n".join(["composants.txt nomme ce que FFmpeg ne connaît pas :", *inconnus]))
        if "License: LGPL version 2.1 or later" not in dit:
            sys.exit("FFmpeg ne se dit pas « LGPL version 2.1 or later »")
        self.lancer("make", f"-j{self.coeurs}", dans=source)
        self.lancer("make", "install", f"DESTDIR={self.a_la_msys(self.travail / 'pose-ffmpeg')}", dans=source)
        shutil.copytree(self.travail / "pose-ffmpeg" / "recif", self.pose, dirs_exist_ok=True)
        shutil.rmtree(self.travail / "pose-ffmpeg")
        for fiche in (self.pose / "lib" / "pkgconfig").glob("lib*.pc"):
            fiche.write_text(fiche.read_text(encoding="utf-8").replace("/recif", self.pose.as_posix()), encoding="utf-8", newline="\n")

    # --- La suite entière ---

    def compiler(self) -> Path:
        self.par_cmake("zlib", "-DZLIB_BUILD_SHARED=OFF", "-DZLIB_BUILD_TESTING=OFF")
        self.une_fois("fiche-zlib", self.fiche_zlib)
        self.par_meson("freetype", "-Dzlib=system", "-Dpng=disabled", "-Dharfbuzz=disabled")
        self.par_meson("fribidi", "-Ddocs=false", "-Dbin=false", "-Dtests=false")
        self.par_meson("harfbuzz", "-Dfreetype=enabled", "-Dtests=disabled", "-Ddocs=disabled", "-Dutilities=disabled",
                       "-Dsubset=disabled", "-Draster=disabled", "-Dvector=disabled", "-Dgpu=disabled")
        self.par_meson("libass", "-Dasm=enabled", "-Ddirectwrite=enabled")
        self.par_meson("dav1d", "-Denable_asm=true", "-Denable_tools=false", "-Denable_tests=false")
        self.par_cmake("spirv-cross", "-DSPIRV_CROSS_CLI=OFF", "-DSPIRV_CROSS_ENABLE_TESTS=OFF", "-DSPIRV_CROSS_ENABLE_MSL=OFF",
                       "-DSPIRV_CROSS_ENABLE_CPP=OFF", "-DSPIRV_CROSS_ENABLE_REFLECT=OFF", "-DSPIRV_CROSS_ENABLE_UTIL=OFF")
        self.par_cmake("shaderc", "-DSHADERC_SKIP_TESTS=ON", "-DSHADERC_SKIP_EXAMPLES=ON", "-DSHADERC_SKIP_EXECUTABLES=ON",
                       "-DSHADERC_SKIP_COPYRIGHT_CHECK=ON", "-DSHADERC_ENABLE_HLSL=OFF", "-DENABLE_HLSL=OFF", "-DSPIRV_SKIP_EXECUTABLES=ON",
                       "-DSPIRV_SKIP_TESTS=ON", "-DSPIRV_WERROR=OFF", "-DSHADERC_ENABLE_WERROR_COMPILE=OFF", "-DENABLE_GLSLANG_BINARIES=OFF")
        self.une_fois("fiches-nuanceurs", self.fiches_nuanceurs)
        self.par_meson("libplacebo", "-Dd3d11=enabled", "-Dshaderc=enabled", "-Dvulkan=disabled", "-Dopengl=disabled", "-Dglslang=disabled",
                       "-Dlcms=disabled", "-Ddovi=enabled", "-Ddemos=false", "-Dtests=false")
        self.une_fois("ffmpeg", self.ffmpeg)
        # mpv garde ses options dans la DLL : prise où elle se compile, elle ne dit rien du PC.
        # La carte dit quels objets de mingw-w64 et de LLVM y sont : avis.py la lit.
        # `-static` : les bibliothèques d'exécution du compilateur aussi sont dans la DLL. Ni date ni symboles.
        lien = "['-static', '-s', '-lc++', '-Wl,--gc-sections', '-Wl,--no-insert-timestamp', '-Wl,-Map,recif.map']"
        self.par_meson("mpv", "-Dgpl=false", "-Dlibmpv=true", "-Dcplayer=false", "-Dbuild-date=false", "--default-library=shared",
                       "--prefer-static", "-Dgl=disabled", "-Dd3d11=enabled", "-Dshaderc=enabled", "-Dspirv-cross=enabled",
                       "-Dd3d-hwaccel=enabled", "-Dwasapi=enabled", "-Dwin32-threads=enabled", "-Dvector=enabled", "-Dzlib=enabled",
                       f"-Dc_link_args={lien}", installer=False)
        return self.construit / "mpv" / "recif" / "libmpv-2.dll"

    def fiche(self, nom: str, version: str, libs: str, cflags: str = "") -> None:
        (self.pose / "lib" / "pkgconfig" / f"{nom}.pc").write_text(
            f"prefix={self.pose.as_posix()}\nName: {nom}\nDescription: {nom}\nVersion: {version}\n"
            f"Libs: -L${{prefix}}/lib {libs}\nCflags: -I${{prefix}}/include {cflags}\n", encoding="utf-8", newline="\n")

    def fiche_zlib(self) -> None:
        (self.pose / "lib" / "pkgconfig").mkdir(parents=True, exist_ok=True)
        nom = next(f.stem[3:] for f in (self.pose / "lib").glob("libz*.a"))
        self.fiche("zlib", "1.4", f"-l{nom}")

    def fiches_nuanceurs(self) -> None:
        # mpv et libplacebo cherchent la version partagée de SPIRV-Cross : la statique a la même API.
        self.fiche("spirv-cross-c-shared", "0.70.0", "-lspirv-cross-c -lspirv-cross-hlsl -lspirv-cross-glsl -lspirv-cross-core -lc++",
                   "-I${prefix}/include/spirv_cross")
        self.fiche("shaderc", "2026.5", "-lshaderc_combined -lc++")

    # --- Ce qui sort ---

    def rendre(self, dll: Path) -> None:
        octets = dll.read_bytes()
        for trace in {str(self.travail), self.travail.as_posix(), self.a_la_msys(self.travail)}:
            # Les messages de `assert` sont en UTF-16.
            if any(trace.lower().encode(codage) in octets.lower() for codage in ("utf-8", "utf-16-le")):
                sys.exit(f"la DLL porte le chemin {trace}")
        licences = textes_des_licences(self.travail)
        preuve, avis_cites = avis.controler(self.travail, licences)
        empreinte = hashlib.sha256(octets).hexdigest()
        nom = f"libmpv-{empreinte[:12]}"
        self.rendu.mkdir(exist_ok=True)
        (self.rendu / f"{nom}.dll").write_bytes(octets)
        (self.rendu / f"{nom}-preuve.txt").write_text(preuve, encoding="utf-8", newline="\n")
        (self.rendu / f"{nom}-licences.txt").write_text(licences + avis_cites, encoding="utf-8", newline="\n")
        (self.rendu / f"{nom}-LISEZ-MOI.txt").write_text(LISEZ_MOI.format(nom=nom), encoding="utf-8", newline="\n")
        archive = self.rendu / f"{nom}-sources.tar"
        with tarfile.open(archive, "w", format=tarfile.PAX_FORMAT) as sortie:
            def ajouter(fichier: Path, sous: str) -> None:
                fiche = tarfile.TarInfo(f"{nom}-sources/{sous}{fichier.name}")
                fiche.size, fiche.mtime = fichier.stat().st_size, int(self.env["SOURCE_DATE_EPOCH"])
                with fichier.open("rb") as lu:
                    sortie.addfile(fiche, lu)
            for f in RECETTE:
                ajouter(ICI / f, "recette/")
            # Dans le dépôt, la licence est à la racine ; dans l'archive, à côté de la recette.
            ajouter(next(f for f in (ICI / "LICENSE", ICI.parents[1] / "LICENSE") if f.exists()), "recette/")
            for f in ("preuve", "licences", "LISEZ-MOI"):
                ajouter(self.rendu / f"{nom}-{f}.txt", "")
            for paquet in sources.lire_manifeste(ICI / "sources.tsv"):
                ajouter(sources.prendre(*paquet, dans=self.colis), "colis/")
        sommes = "".join(f"{hashlib.sha256(f.read_bytes()).hexdigest()}  {f.name}\n" for f in sorted(self.rendu.glob(f"{nom}*")) if f.name != f"{nom}-SHA256SUMS")
        (self.rendu / f"{nom}-SHA256SUMS").write_text(sommes, encoding="utf-8", newline="\n")
        print(sommes)


def textes_des_licences(travail: Path) -> str:
    return "".join(
        f"{'=' * 80}\n{titre}\n{'=' * 80}\n\n{next(travail.glob(motif)).read_text(encoding='utf-8', errors='replace').strip()}\n\n"
        for titre, motif in LICENCES)


def extraire(fichier: Path, ou: Path, sans_racine: bool = False, seulement: tuple[str, ...] = ("",)) -> None:
    ou.mkdir(parents=True, exist_ok=True)
    if fichier.suffix == ".zip":
        with zipfile.ZipFile(fichier) as lu:
            lu.extractall(ou)
    elif sans_racine:
        with tarfile.open(fichier) as lu:
            for membre in lu:
                _, _, reste = membre.name.partition("/")
                if reste and reste.startswith(seulement):
                    lu.extract(membre.replace(name=reste, deep=False), ou, filter="data")
    else:
        # Celui de Windows lit aussi le zstd, et les liens de MSYS2.
        subprocess.run([Path(os.environ["SystemRoot"], "System32", "tar.exe"), "-xf", fichier, "-C", ou], check=True)


def main() -> None:
    lu = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    lu.add_argument("travail", type=Path)
    lu.add_argument("--coeurs", type=int, default=max(1, (os.cpu_count() or 2) // 2))
    demande = lu.parse_args()
    travail = demande.travail.absolute()
    if " " in str(travail) or not str(travail).isascii():
        sys.exit("le chemin du dossier de travail doit être sans espace ni accent")
    atelier = Atelier(travail, demande.coeurs)
    atelier.preparer()
    atelier.rendre(atelier.compiler())


if __name__ == "__main__":
    main()
