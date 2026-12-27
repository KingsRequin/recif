"""Fabrique un fichier de chaque format qu'un explorateur rencontre, pour l'essai réel `video::tests::reels::formats`.

    python -I outils/medias-des-formats.py <dossier>

Ces fichiers ne sont pas versionnés : une mire et un ton de ffmpeg. Ce qu'il ne sait pas écrire vient des échantillons
publics de FFmpeg, par leur empreinte. Un fichier déjà là reste.
"""
import hashlib
import struct
import subprocess
import sys
import urllib.request
from pathlib import Path

MIRE = ["-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30:duration=4"]
TON = ["-f", "lavfi", "-i", "sine=frequency=440:duration=4"]
FICHIERS = {
    "h264.mp4": [*MIRE, *TON, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"],
    "hevc10.mkv": [*MIRE, "-c:v", "libx265", "-pix_fmt", "yuv420p10le", "-x265-params", "log-level=error"],
    "av1.mkv": [*MIRE, "-c:v", "libsvtav1", "-pix_fmt", "yuv420p"],
    "vp9.webm": [*MIRE, *TON, "-c:v", "libvpx-vp9", "-deadline", "realtime", "-c:a", "libopus"],
    "mpeg4.avi": [*MIRE, *TON, "-c:v", "mpeg4", "-c:a", "libmp3lame"],
    "anime.gif": ["-f", "lavfi", "-i", "testsrc2=size=480x270:rate=15:duration=2"],
    "aac.m4a": [*TON, "-c:a", "aac"],
    "ac3.ac3": [*TON, "-c:a", "ac3"],
    "flac.flac": [*TON, "-c:a", "flac"],
    "opus.opus": [*TON, "-c:a", "libopus"],
    "vorbis.ogg": [*TON, "-c:a", "libvorbis"],
    "mp3.mp3": [*TON, "-c:a", "libmp3lame"],
    "prores.mov": [*MIRE, *TON, "-c:v", "prores_ks", "-pix_fmt", "yuv422p10le", "-c:a", "pcm_s16le"],
    "dnxhr.mov": [*MIRE, "-c:v", "dnxhd", "-profile:v", "dnxhr_sq", "-pix_fmt", "yuv422p"],
    "mpeg2.mpg": [*MIRE, *TON, "-c:v", "mpeg2video", "-b:v", "6M", "-c:a", "mp2"],
    "camescope.m2ts": [*MIRE, *TON, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "ac3", "-f", "mpegts"],
    "wmv2.wmv": [*MIRE, *TON, "-c:v", "wmv2", "-b:v", "4M", "-c:a", "wmav2"],
    "mjpeg.avi": [*MIRE, *TON, "-c:v", "mjpeg", "-pix_fmt", "yuvj422p", "-c:a", "pcm_s16le"],
    "sorenson.flv": [*MIRE, *TON, "-c:v", "flv", "-c:a", "libmp3lame", "-ar", "44100"],
    "theora.ogv": [*MIRE, *TON, "-c:v", "libtheora", "-b:v", "4M", "-c:a", "libvorbis"],
    "telephone.3gp": [*MIRE, "-c:v", "h263", "-s", "352x288"],
    "alac.m4a": [*TON, "-c:a", "alac"],
    "wavpack.wv": [*TON, "-c:a", "wavpack"],
    "dts.dts": [*TON, "-ar", "48000", "-ac", "2", "-c:a", "dca", "-strict", "-2"],
    "eac3.eac3": [*TON, "-c:a", "eac3"],
    "pcm.wav": [*TON, "-c:a", "pcm_s16le"],
    "pcm.aiff": [*TON, "-c:a", "pcm_s16be"],
    "television.m2ts": [*TON, "-ar", "48000", "-ac", "2", "-c:a", "s302m", "-strict", "-2", "-f", "mpegts"],
    "wma.wma": [*TON, "-c:a", "wmav2"],
}
# Une vidéo par genre de sous-titres, écrits de la première à la dernière image.
SOUS_TITRES = {"subrip.mkv": "srt", "ass.mkv": "ass", "movtext.mp4": "mov_text", "webvtt.webm": "webvtt"}
ECHANTILLONS = {
    "monkeys.ape": ("lossless-audio/luckynight-partial.ape", "ce0769473b9302477c224fb1425194788bf6bab2e2dad3964d2c68a3b9711a07"),
    "trueaudio.tta": ("lossless-audio/luckynight-partial.tta", "07fbbceae1ecc315fe2ec157cabf9160b0abecde58dd208006684d6c7a63ef2c"),
    "sans-perte.wma": ("lossless-audio/luckynight-partial.wma", "33d7dc28f717abcc8ef7f35c1c836840503e2d888c3dec833c53314eba81aa1b"),
    "wmapro.wma": ("wmapro/latin_192_mulitchannel_cut.wma", "3f3a18ce22ac061d4abc38b553a1d00cfe6795d76e2366c1aa5aa7a4c8c230b8"),
    "vc1.vc1": ("vc1/SA00040.vc1", "898035e63cfe0ddb1cc2c8749d7dafdfcc1b12fe5dac7e5b65941e6c4e41c860"),
    "wmv3.rcv": ("vc1/SMM0005.rcv", "2de6e6efe960bb0d93b0bfc0229e0b3b1fcdca72eb4b3e290de5f24fafa456f9"),
}

if len(sys.argv) != 2:
    sys.exit(__doc__)
dossier = Path(sys.argv[1])
dossier.mkdir(parents=True, exist_ok=True)
texte = dossier / "texte.srt"
texte.write_text("1\n00:00:00,000 --> 00:00:04,000\nVoilà l'été\n", encoding="utf-8")
for nom, codage in SOUS_TITRES.items():
    video = ["-c:v", "libvpx-vp9", "-deadline", "realtime"] if nom.endswith("webm") else ["-c:v", "libx264", "-pix_fmt", "yuv420p"]
    FICHIERS[nom] = [*MIRE, "-i", str(texte), "-map", "0:v", "-map", "1:s", *video, "-c:s", codage, "-disposition:s:0", "default"]
for nom, options in FICHIERS.items():
    if not (dossier / nom).exists():
        subprocess.run(["ffmpeg", "-v", "error", "-y", *options, str(dossier / nom)], check=True)
    print(nom, (dossier / nom).stat().st_size, flush=True)
for nom, (chemin, empreinte) in ECHANTILLONS.items():
    if not (dossier / nom).exists():
        with urllib.request.urlopen(f"https://fate-suite.ffmpeg.org/{chemin}") as page:
            (dossier / nom).write_bytes(page.read())
    lue = hashlib.sha256((dossier / nom).read_bytes()).hexdigest()
    if lue != empreinte:
        sys.exit(f"{nom} : empreinte {lue}, et non {empreinte}")
    print(nom, (dossier / nom).stat().st_size)
# Le son d'un caméscope DV gardé seul : les 108 blocs de son de chaque image, sous l'étiquette que ffmpeg ne sait pas écrire.
son_dv = dossier / "son-dv.wav"
if not son_dv.exists():
    entree = ["-f", "lavfi", "-i", "testsrc2=size=720x576:rate=25:duration=4", *TON, "-shortest"]
    dv = subprocess.run(["ffmpeg", "-v", "error", *entree, "-target", "pal-dv", "-f", "dv", "-"], check=True, capture_output=True).stdout
    blocs = b"".join(
        dv[(debut := image + 80 * (150 * suite + 6 + 16 * rang)) : debut + 80]
        for image in range(0, len(dv), 144000) for suite in range(12) for rang in range(9)
    )
    fiche = struct.pack("<HHIIHH", 0x0216, 2, 48000, 25 * 8640, 8640, 16)
    corps = b"WAVEfmt " + struct.pack("<I", len(fiche)) + fiche + b"data" + struct.pack("<I", len(blocs)) + blocs
    son_dv.write_bytes(b"RIFF" + struct.pack("<I", len(corps)) + corps)
# Abîmé là où aucun décodeur ne veut commencer : l'en-tête que garde le conteneur.
casse = dossier / "vc1-casse.mkv"
if not casse.exists():
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", str(dossier / "vc1.vc1"), "-c", "copy", str(casse)], check=True)
    octets = bytearray(casse.read_bytes())
    debut = octets.index(b"WVC1") + 4
    octets[debut : debut + 36] = b"\xff" * 36
    casse.write_bytes(octets)
