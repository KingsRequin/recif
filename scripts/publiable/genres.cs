// Ce qu'est un contenu, pour publiable.ps1. La liste est fermée : ce que la garde sait ouvrir en entier (texte, zip, gzip, tar)
// passe une fois fouillé ; tout le reste se fouille aussi, au mieux, mais se regarde et s'inscrit par son empreinte.
using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Text.Unicode;

namespace Recif.Publiable;

enum Genre { Texte, Zip, Gzip, Tar, Png, Image, Dessin, Pdf, Media, Archive, Programme, Inconnu }

static class Genres
{
    public static bool SOuvreEnEntier(Genre genre) => genre is Genre.Texte or Genre.Zip or Genre.Gzip or Genre.Tar;

    public static string Nom(Genre genre) => genre switch
    {
        Genre.Png or Genre.Image => "image", Genre.Dessin => "dessin", Genre.Pdf => "PDF", Genre.Media => "son ou vidéo", Genre.Programme => "programme",
        Genre.Archive => "archive, ouverte sans ses en-têtes", _ => "genre inconnu",
    };

    public static Genre De(ReadOnlySpan<byte> o)
    {
        if (o.StartsWith((ReadOnlySpan<byte>)[0x89, 0x50, 0x4E, 0x47])) return Genre.Png;
        if (o.StartsWith((ReadOnlySpan<byte>)[0xFF, 0xD8, 0xFF]) || o.StartsWith("GIF8"u8) || (o.StartsWith("RIFF"u8) && o.Length > 12 && o[8..].StartsWith("WEBP"u8))
            || o.StartsWith("II*\0"u8) || o.StartsWith("MM\0*"u8) || o.StartsWith((ReadOnlySpan<byte>)[0, 0, 1, 0]) || o.StartsWith("8BPS"u8)
            || (o.StartsWith("BM"u8) && o.Length > 26 && BinaryPrimitives.ReadUInt32LittleEndian(o[2..]) == o.Length)) return Genre.Image;
        // Un PDF se lit même s'il commence plus loin.
        if (o[..Math.Min(1024, o.Length)].IndexOf("%PDF-"u8) >= 0) return Genre.Pdf;
        if (o.StartsWith("PK\x03\x04"u8) || o.StartsWith("PK\x05\x06"u8)) return Genre.Zip;
        if (o.StartsWith((ReadOnlySpan<byte>)[0x1F, 0x8B, 8])) return Genre.Gzip;
        if (o.Length > 262 && o[257..].StartsWith("ustar"u8)) return Genre.Tar;
        foreach (var (_, debut) in archives) if (o.StartsWith(debut)) return Genre.Archive;
        if (o.StartsWith("BZh"u8) && o.Length > 10 && o[4] == 0x31 && o[5] == 0x41) return Genre.Archive;
        if (o.StartsWith("ID3"u8) || o.StartsWith("OggS"u8) || o.StartsWith("fLaC"u8) || (o.Length > 12 && o[4..].StartsWith("ftyp"u8))
            || o.StartsWith((ReadOnlySpan<byte>)[0x1A, 0x45, 0xDF, 0xA3]) || o.StartsWith("RIFF"u8)) return Genre.Media;
        if (EstTexte(o)) return Imitateur(Encoding.UTF8.GetString(o)) ?? Genre.Texte;
        return o.StartsWith("MZ"u8) ? Genre.Programme : Genre.Inconnu;
    }

    static readonly (string Nom, byte[] Debut)[] archives =
    [
        ("7z", [0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]), ("rar", [0x52, 0x61, 0x72, 0x21, 0x1A, 7]), ("xz", [0xFD, 0x37, 0x7A, 0x58, 0x5A, 0]),
        ("zstd", [0x28, 0xB5, 0x2F, 0xFD]), ("cab", [0x4D, 0x53, 0x43, 0x46, 0, 0, 0, 0]),
    ];

    /// Vrai pour un texte entier : UTF-8 juste, ou UTF-16 qui le dit, sans signe de commande hors des blancs.
    /// Presque toute paire d'octets est un signe d'UTF-16 : il en faut neuf sur dix de nos écritures.
    static bool EstTexte(ReadOnlySpan<byte> o)
    {
        if (o.StartsWith((ReadOnlySpan<byte>)[0xFF, 0xFE]) || o.StartsWith((ReadOnlySpan<byte>)[0xFE, 0xFF]))
        {
            try
            {
                var texte = new UnicodeEncoding(o[0] == 0xFE, false, true).GetString(o[2..]);
                return !texte.Any(c => char.IsControl(c) && c is not ('\t' or '\n' or '\r' or '\f'))
                    && texte.Count(c => c is < '\u0250' or >= '\u2000' and < '\u2600') >= 0.9 * texte.Length;
            }
            catch (ArgumentException) { return false; }
        }
        foreach (byte b in o) if (b < ' ' && b is not ((byte)'\t' or (byte)'\n' or (byte)'\r' or (byte)'\f')) return false;
        return Utf8.IsValid(o);
    }

    static readonly Regex dessin = new(@"\A\uFEFF?\s*<(?s:.*)<svg\b|\A\uFEFF?\s*<svg\b", RegexOptions.Compiled | RegexOptions.IgnoreCase);
    static readonly Regex image = new(@"\A\s*P[1-6]\s+(?:#.*\s+)*\d+\s+\d+\s|\A\s*(?:/\*\s*XPM\s*\*/|static (?:const )?(?:unsigned )?char ?\*|#define \w+_width \d)", RegexOptions.Compiled);
    static readonly Regex autre = new(@"\A\s*(?:\{\\rtf|%!PS|solid\b.*\s+facet normal\b|begin [0-7]{3} |<~)", RegexOptions.Compiled);

    /// Ce qui s'écrit en lettres mais se regarde : un dessin, une image en chiffres, une mise en page, un fichier codé.
    static Genre? Imitateur(string texte) => dessin.IsMatch(texte) ? Genre.Dessin : image.IsMatch(texte) ? Genre.Image : autre.IsMatch(texte) ? Genre.Inconnu : null;

    // --- Ce qu'un regard ne voit pas ---

    /// Les marques d'archives que porte un binaire, ailleurs qu'à son début, et ses images entières : de quoi le regarder mieux.
    public static bool Installeur(byte[] octets) => octets.AsSpan().IndexOf("Inno Setup Setup Data"u8) >= 0;

    public static IEnumerable<string> Renferme(byte[] octets)
    {
        int images = Compter(octets, [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
        foreach (byte suite in (byte[])[0xE0, 0xE1, 0xDB]) images += Compter(octets, [0xFF, 0xD8, 0xFF, suite]);
        if (images > 0) yield return $"renferme {images} image{(images > 1 ? "s" : "")}";
        foreach (var (nom, debut) in archives) if (Compter(octets, debut) > 0) yield return $"renferme un {nom}, qui ne s'ouvre pas";
        if (Installeur(octets)) yield return "installeur comprimé : ce qu'il pose se fouille à part";
    }

    static int Compter(ReadOnlySpan<byte> octets, ReadOnlySpan<byte> marque) => octets.Length < 2 ? 0 : octets[1..].Count(marque);

    /// Les champs que porte un fichier, sans leur valeur.
    public static IEnumerable<string> Champs(Genre genre, byte[] octets)
    {
        if (genre is Genre.Png or Genre.Image)
        {
            var marques = Exif(octets);
            foreach (var (marque, nom) in champsExif) if (marques.Contains(marque)) yield return nom;
            if (octets.AsSpan().IndexOf("<x:xmpmeta"u8) >= 0) yield return "XMP";
        }
        if (genre == Genre.Pdf)
            foreach (var (marque, nom) in champsPdf) if (octets.AsSpan().IndexOf(Encoding.ASCII.GetBytes(marque)) >= 0) yield return nom;
        if (genre == Genre.Media && (octets.AsSpan().StartsWith("ID3"u8) || octets.AsSpan().IndexOf("ilst"u8) >= 0 || octets.AsSpan().IndexOf("vorbis"u8) >= 0))
            yield return "étiquettes";
    }

    const int Vignette = -1, Position = 0x8825;
    static readonly (int, string)[] champsExif =
    [
        (0x10F, "marque de l'appareil"), (0x110, "appareil"), (0x131, "logiciel"), (0x132, "date"), (0x13B, "auteur"), (0x8298, "droits"),
        (0x9C9B, "titre"), (0x9C9D, "auteur"), (Vignette, "vignette, peut-être d'avant un recadrage"),
    ];
    static readonly (string, string)[] champsPdf =
        [("/Author", "auteur"), ("/Title", "titre"), ("/Creator", "logiciel"), ("/Producer", "logiciel"), ("/CreationDate", "date"), ("/EmbeddedFile", "fichier joint")];

    static readonly Regex position = new("GPSLatitude|location\\.ISO6709|\u00a9xyz|\u00a9 ?xyz", RegexOptions.Compiled);

    /// Dans un texte, un code peut nommer le champ : il faut sa valeur, ou un point d'un trajet.
    static readonly Regex positionEcrite = new(@"GPS(?:Latitude|Longitude|Position)[^\w\n]{1,6}-?\d|<(?:trkpt|wpt|rtept)\b[^>]*\blat\s*=|<coordinates>\s*-?\d", RegexOptions.Compiled);

    /// Vrai si un texte sorti d'un fichier dit où il a été fait.
    public static bool DitUnePosition(byte[] octets) => position.IsMatch(Encoding.Latin1.GetString(octets));

    public static bool DitUnePosition(Genre genre, byte[] octets) =>
        genre is Genre.Texte or Genre.Dessin ? positionEcrite.IsMatch(Encoding.UTF8.GetString(octets)) : genre is Genre.Png or Genre.Image or Genre.Pdf or Genre.Media && (DitUnePosition(octets) || (genre != Genre.Media && Exif(octets).Contains(Position)));

    /// Les marques du premier répertoire de chaque EXIF, et `Vignette` s'il en a un second.
    static HashSet<int> Exif(byte[] octets)
    {
        var marques = new HashSet<int>();
        foreach (bool petit in (bool[])[true, false])
        {
            var reste = octets.AsSpan();
            for (int i; (i = reste.IndexOf(petit ? "II*\0"u8 : "MM\0*"u8)) >= 0; reste = reste[(i + 4)..])
            {
                var tiff = reste[i..];
                if (tiff.Length < 10) break;
                uint place = petit ? BinaryPrimitives.ReadUInt32LittleEndian(tiff[4..]) : BinaryPrimitives.ReadUInt32BigEndian(tiff[4..]);
                if (place > tiff.Length - 2) continue;
                var repertoire = tiff[(int)place..];
                int nombre = Deux(repertoire, petit), fin = 2 + 12 * nombre;
                for (int n = 0; n < nombre && 2 + 12 * n + 2 <= repertoire.Length; n++) marques.Add(Deux(repertoire[(2 + 12 * n)..], petit));
                if (nombre is > 0 and < 200 && fin + 4 <= repertoire.Length && repertoire.Slice(fin, 4).ContainsAnyExcept((byte)0)) marques.Add(Vignette);
            }
        }
        return marques;
    }

    static int Deux(ReadOnlySpan<byte> o, bool petit) => petit ? BinaryPrimitives.ReadUInt16LittleEndian(o) : BinaryPrimitives.ReadUInt16BigEndian(o);

    /// Où finit une image, ou rien si ce n'est pas sûr. Après, rien ne se montre : ce qui suit est caché.
    public static int? Fin(ReadOnlySpan<byte> o)
    {
        if (o.StartsWith("RIFF"u8)) return (int)Math.Min(int.MaxValue, 8L + BinaryPrimitives.ReadUInt32LittleEndian(o[4..]));
        if (!o.StartsWith((ReadOnlySpan<byte>)[0xFF, 0xD8])) return null;
        for (int i = 2; i + 4 <= o.Length;)
        {
            if (o[i] != 0xFF) return i;
            byte marque = o[i + 1];
            if (marque == 0xFF) { i++; continue; }
            if (marque == 0xD9) return i + 2;
            i += 2 + BinaryPrimitives.ReadUInt16BigEndian(o[(i + 2)..]);
            // Les pixels durent jusqu'à une marque qui n'est ni un zéro d'échappement, ni une reprise.
            if (marque == 0xDA) while (i + 1 < o.Length && (o[i] != 0xFF || o[i + 1] is 0 or (>= 0xD0 and <= 0xD7))) i++;
            if (i + 2 == o.Length && o[i] == 0xFF && o[i + 1] == 0xD9) return o.Length;
        }
        return null;
    }
}
