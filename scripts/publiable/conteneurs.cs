// Ce qu'un zip ou un tar porte en plus de ses entrées, pour publiable.ps1 : leurs champs libres peuvent cacher n'importe quoi.
using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;

namespace Recif.Publiable;

static class Conteneurs
{
    public const string Libres = "champs libres, que la garde n'ouvre pas";
    const string Caches = "octets cachés hors des entrées";

    static int Deux(ReadOnlySpan<byte> o, int place) => BinaryPrimitives.ReadUInt16LittleEndian(o[place..]);
    static uint Quatre(ReadOnlySpan<byte> o, int place) => BinaryPrimitives.ReadUInt32LittleEndian(o[place..]);

    /// Ce qu'un zip a de trop, ou rien : ses entrées, bout à bout, puis son répertoire, doivent faire tout le fichier.
    public static string Zip(byte[] octets)
    {
        try { return ZipLu(octets); }
        catch (ArgumentOutOfRangeException) { return Caches; }
    }

    static string ZipLu(byte[] octets)
    {
        var o = octets.AsSpan();
        int fin = o.LastIndexOf("PK\x05\x06"u8);
        if (fin < 0 || fin + 22 + Deux(o, fin + 20) != o.Length) return Caches;
        if (fin + 22 != o.Length) return Libres;
        int nombre = Deux(o, fin + 10);
        long repertoire = Quatre(o, fin + 16), i = repertoire;
        var entrees = new List<(long Debut, uint Taille, uint Somme, int Methode)>();
        for (int n = 0; n < nombre; n++)
        {
            var e = o[(int)i..fin];
            if (!e.StartsWith("PK\x01\x02"u8)) return Caches;
            int nom = Deux(e, 28), extra = Deux(e, 30), note = Deux(e, 32);
            if (note != 0 || !ExtraConnu(e.Slice(46 + nom, extra))) return Libres;
            entrees.Add((Quatre(e, 42), Quatre(e, 20), Quatre(e, 16), Deux(e, 10)));
            i += 46 + nom + extra + note;
        }
        if (i != fin) return Caches;
        long attendu = 0;
        uint somme = 0;
        foreach (var (debut, taille, laSomme, methode) in entrees.OrderBy(e => e.Debut).Append((repertoire, 0u, 0u, 0)))
        {
            // Une entrée écrite sans connaître sa taille la dit après elle, avec sa somme : 12 ou 16 octets, 20 ou 24 en zip64.
            long ecart = debut - attendu;
            if (ecart != 0)
            {
                if (attendu == 0 || ecart is not (12 or 16 or 20 or 24)) return Caches;
                bool marque = ecart is 16 or 24;
                if (marque && !o[(int)attendu..].StartsWith("PK\x07\x08"u8)) return Caches;
                if (Quatre(o, (int)attendu + (marque ? 4 : 0)) != somme) return Caches;
            }
            if (debut == repertoire) break;
            var e = o[(int)debut..(int)repertoire];
            int nom = Deux(e, 26), extra = Deux(e, 28), corps = 30 + nom + extra;
            if (!ExtraConnu(e.Slice(30 + nom, extra))) return Libres;
            if (methode == 8 && !FinitLa(octets, (int)debut + corps, (int)taille)) return Caches;
            (attendu, somme) = (debut + corps + taille, laSomme);
        }
        return null;
    }

    /// Les champs que posent les outils ordinaires, à leur taille : zip64, dates, identifiants Unix.
    static bool ExtraConnu(ReadOnlySpan<byte> extra)
    {
        while (extra.Length > 0)
        {
            if (extra.Length < 4) return false;
            int taille = Deux(extra, 2);
            bool connu = Deux(extra, 0) switch { 1 => taille <= 28, 0x5455 => taille <= 13, 0x5855 => taille <= 12, 0x7855 => taille <= 4, 0x7875 => taille <= 19, 0x000A => taille == 32, _ => false };
            if (!connu || extra.Length < 4 + taille) return false;
            extra = extra[(4 + taille)..];
        }
        return true;
    }

    /// Vrai si le contenu comprimé finit au dernier octet de sa place. Lu octet par octet : le décompresseur prend d'avance.
    static bool FinitLa(byte[] octets, int debut, int taille)
    {
        using var flux = new UnParUn(octets, debut, taille);
        using var clair = new DeflateStream(flux, CompressionMode.Decompress, true);
        var bloc = new byte[1 << 16];
        try { while (clair.Read(bloc) > 0) { } }
        catch (InvalidDataException) { return true; }  // l'entrée ne s'ouvre pas : c'est dit ailleurs
        return flux.Position == flux.Length;
    }

    sealed class UnParUn(byte[] octets, int debut, int taille) : MemoryStream(octets, debut, taille, false)
    {
        public override int Read(byte[] vers, int place, int nombre) => base.Read(vers, place, Math.Min(1, nombre));
        public override int Read(Span<byte> vers) => base.Read(vers.Length > 1 ? vers[..1] : vers);
    }

    /// Vrai si les en-têtes d'un tar ne disent que l'ordinaire, et si son bourrage est nul.
    public static bool TarOrdinaire(byte[] octets)
    {
        var o = octets.AsSpan();
        for (int i = 0; i + 512 <= o.Length;)
        {
            var e = o.Slice(i, 512);
            if (!e.ContainsAnyExcept((byte)0)) return !o[i..].ContainsAnyExcept((byte)0);
            foreach (var (debut, long_) in ((int, int)[])[(0, 100), (157, 100), (265, 32), (297, 32), (345, 155)])
            {
                var champ = e.Slice(debut, long_);
                int nul = champ.IndexOf((byte)0);
                if (nul >= 0 && champ[nul..].ContainsAnyExcept((byte)0)) return false;
            }
            foreach (var (debut, long_) in ((int, int)[])[(100, 24), (124, 24), (148, 8), (329, 16)])
                if (e.Slice(debut, long_).ContainsAnyExcept("01234567 \0"u8)) return false;
            if (e[500..].ContainsAnyExcept((byte)0) || !"\00125xgLK"u8.Contains(e[156])) return false;
            var chiffres = Encoding.ASCII.GetString(e.Slice(124, 12)).Trim('\0', ' ');
            long taille = chiffres == "" ? 0 : Convert.ToInt64(chiffres, 8), plein = (taille + 511) / 512 * 512;
            if (i + 512 + plein > o.Length) return false;
            var corps = o.Slice(i + 512, (int)taille);
            if (o.Slice(i + 512 + (int)taille, (int)(plein - taille)).ContainsAnyExcept((byte)0)) return false;
            if (e[156] is (byte)'x' or (byte)'g' && !PaxConnu(corps)) return false;
            i += 512 + (int)plein;
        }
        return true;
    }

    static readonly string[] clesPax = ["path", "linkpath", "size", "uid", "gid", "uname", "gname", "mtime", "atime", "ctime", "comment"];

    /// Des lignes « taille clé=valeur » d'une clé connue ; leurs valeurs se fouillent comme du texte.
    static bool PaxConnu(ReadOnlySpan<byte> corps)
    {
        while (corps.Length > 0)
        {
            int espace = corps.IndexOf((byte)' '), egal = corps.IndexOf((byte)'=');
            if (espace is < 1 or > 9 || egal < espace || !int.TryParse(corps[..espace], out int taille) || taille <= egal || taille > corps.Length) return false;
            var cle = Encoding.ASCII.GetString(corps[(espace + 1)..egal]);
            if (!(clesPax.Contains(cle) || cle.StartsWith("SCHILY.") || cle.StartsWith("LIBARCHIVE.")) || Genres.De(corps[(egal + 1)..taille]) != Genre.Texte) return false;
            corps = corps[taille..];
        }
        return true;
    }
}
