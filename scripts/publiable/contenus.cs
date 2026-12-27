// Ce que publiable.ps1 fouille dans un contenu : son texte dans chaque codage, puis ce qu'il renferme. Rien ne passe sous
// silence : ce que la garde n'ouvre pas en entier, ou qui cache une suite d'octets, se regarde et s'inscrit.
using System;
using System.Buffers;
using System.Buffers.Binary;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Diagnostics;
using System.Formats.Tar;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;

namespace Recif.Publiable;

/// Un endroit fouillé. `Entier` décide où un texte est permis, entrée par entrée dans une archive.
/// `Objet` retrouve dans git un nom qui ne se dit pas.
public sealed record Lieu(string Chemin, string Objet = null, string Dedans = "")
{
    public string Entier => Chemin + Dedans;
    public Lieu Dans(string nom) => this with { Dedans = $"{Dedans}!{nom}" };
}

/// Ce qui empêche d'ouvrir un contenu ; son message peut se dire.
sealed class NeSOuvrePas(string pourquoi) : IOException(pourquoi);

public sealed record Touche(Lieu Lieu, int Rang, int Ligne, string Comment);

public sealed record ARegarder(Lieu Lieu, string Empreinte, bool Ferme, string Pourquoi);

public sealed class Fouille(Motifs motifs, Dictionary<(string Empreinte, string Chemin), Etat> regardes)
{
    const long ClairAuPlus = 1L << 30;
    const int ProfondeurAuPlus = 6;

    public readonly ConcurrentBag<Touche> Touches = [];
    public readonly ConcurrentBag<ARegarder> ARegarder = [];
    /// Ce qu'aucune inscription ne laisse passer.
    public readonly ConcurrentBag<(Lieu Lieu, string Pourquoi)> Refuses = [];
    public int Contenus, Noms;
    public long Octets;

    /// Un contenu en cours de fouille : où il est, son état inscrit (ou celui de ce qui le renferme), et ce qui reste à dire.
    sealed class Sujet(Lieu lieu, int profondeur, Etat etat)
    {
        public readonly Lieu Lieu = lieu;
        public readonly int Profondeur = profondeur;
        public Etat Etat = etat;
        public readonly List<string> Regards = [], Echecs = [];
    }

    public void Nom(Lieu lieu, string nom)
    {
        Interlocked.Increment(ref Noms);
        foreach (var rang in motifs.Partout(nom, lieu.Chemin).Select(t => t.Rang).Distinct())
            Touches.Add(new Touche(lieu, rang, 0, "dans le nom"));
    }

    public void Contenu(Lieu lieu, byte[] octets)
    {
        Interlocked.Increment(ref Contenus);
        Interlocked.Add(ref Octets, octets.Length);
        Contenu(new Sujet(lieu, 0, Etat.Rien), octets);
    }

    void Contenu(Sujet s, byte[] octets)
    {
        var genre = Genres.De(octets);
        var empreinte = Convert.ToHexStringLower(SHA256.HashData(octets));
        // Regardé à cet endroit, un fichier l'est avec ce qu'il renferme ; ses textes se fouillent quand même. « Fermé » ne vaut
        // que pour lui : ce qui s'en ouvre reste à regarder.
        regardes.TryGetValue((empreinte, s.Lieu.Entier), out var inscrit);
        if (inscrit == Etat.Vu) s.Etat = Etat.Vu;
        if (!Genres.SOuvreEnEntier(genre)) s.Regards.Add(Genres.Nom(genre));

        if (s.Profondeur > ProfondeurAuPlus) s.Echecs.Add("trop de contenus emboîtés");
        else
        {
            if (genre != Genre.Png) Textes(s, octets, null, genre == Genre.Texte);
            if (Genres.DitUnePosition(genre, octets)) Refuses.Add((s.Lieu, Situe));
            s.Regards.AddRange(Genres.Champs(genre, octets));
            Tenter(s, () => Ouvrir(s, genre, octets));
        }
        if (s.Echecs.Count > 0 ? inscrit != Etat.Ferme : s.Regards.Count > 0 && s.Etat != Etat.Vu)
            ARegarder.Add(new ARegarder(s.Lieu, empreinte, s.Echecs.Count > 0, string.Join(", ", s.Echecs.Select(e => "ne s'ouvre pas : " + e).Concat(s.Regards).Distinct())));
    }

    internal const string Situe = "dit la position où il a été fait";

    void Ouvrir(Sujet s, Genre genre, byte[] octets)
    {
        switch (genre)
        {
            case Genre.Texte:
                if (octets.AsSpan().StartsWith("version https://git-lfs"u8)) Refuses.Add((s.Lieu, "son contenu est laissé à git-lfs"));
                break;
            case Genre.Zip: Zip(s, octets); break;
            case Genre.Gzip: Gzip(s, octets); break;
            case Genre.Tar: Tar(s, octets); break;
            case Genre.Archive: ParWindows(s, octets); break;
            case Genre.Png: Png(s, octets); break;
            default:
                s.Regards.AddRange(Genres.Renferme(octets));
                if (genre == Genre.Image && Genres.Fin(octets) is { } fin && fin < octets.Length) s.Regards.Add(Suite(octets.Length - fin));
                Renfermes(s, octets);
                break;
        }
    }

    static string Suite(long octets) => $"{octets} octets cachés après la fin";

    /// Ce qui ne s'ouvre pas se note, et la fouille continue. Le message de l'erreur peut citer un nom : seuls les nôtres se disent.
    static void Tenter(Sujet s, Action geste)
    {
        try { geste(); }
        catch (Exception e) when (e is IOException or InvalidDataException or NotSupportedException or UnauthorizedAccessException or ArgumentException)
        {
            s.Echecs.Add(e is NeSOuvrePas ? e.Message : "abîmé, chiffré ou inconnu");
        }
    }

    // --- Les textes ---

    void Textes(Sujet s, byte[] octets, string comment, bool lignes = false)
    {
        int lecture = 0;
        // La même place, lue sous plusieurs codages, ne compte qu'une fois.
        var deja = new HashSet<(int, int)>();
        foreach (var texte in Codages.Lectures(octets))
        {
            var codage = lecture++ > 0 ? "autre codage" : null;
            bool Ouvrir(byte[] clair, int ligne)
            {
                if (Zlib(clair, 0) is { Length: >= 4 } degonfle) Textes(s, degonfle, "base64, comprimé");
                if (clair.Length < 32 || Genres.De(clair) is Genre.Texte or Genre.Inconnu or Genre.Programme) return false;
                var dedans = new Sujet(s.Lieu.Dans(ligne > 0 && lignes ? $"base64 ligne {ligne}" : "base64"), s.Profondeur + 1, s.Etat);
                Contenu(dedans, clair);
                return true;
            }
            var trouves = motifs.Partout(texte, s.Lieu.Entier, Ouvrir).Where(t => !deja.Contains((t.Rang, t.Ligne))).ToList();
            foreach (var t in trouves)
                Touches.Add(new Touche(s.Lieu, t.Rang, lignes ? t.Ligne : 0, string.Join(", ", ((string[])[comment, codage, t.Comment]).Where(c => c != null)) is { Length: > 0 } dit ? dit : null));
            deja.UnionWith(trouves.Select(t => (t.Rang, t.Ligne)));
        }
    }

    /// Un texte sorti d'une image, d'un PDF ou d'un programme.
    void Degonfle(Sujet s, byte[] clair, string comment)
    {
        if (comment != null && Genres.DitUnePosition(clair)) Refuses.Add((s.Lieu, Situe));
        Textes(s, clair, comment ?? "comprimé");
    }

    // --- Ce qu'un contenu renferme ---

    static byte[] Lire(Stream flux)
    {
        using (flux)
        {
            var sortie = new MemoryStream();
            var bloc = new byte[1 << 16];
            for (int lus; (lus = flux.Read(bloc)) > 0;)
            {
                sortie.Write(bloc, 0, lus);
                if (sortie.Length > ClairAuPlus) throw new NeSOuvrePas("plus d'un gigaoctet une fois ouvert");
            }
            return sortie.ToArray();
        }
    }

    void Entree(Sujet s, string nom, Func<byte[]> lire)
    {
        var dedans = s.Lieu.Dans(nom);
        Nom(dedans, nom);
        // Une entrée fautive n'empêche pas de fouiller les suivantes.
        Tenter(s, () => { if (lire() is { } octets) Contenu(new Sujet(dedans, s.Profondeur + 1, s.Etat), octets); });
    }

    void Zip(Sujet s, byte[] octets)
    {
        if (Conteneurs.Zip(octets) is { } cache) s.Regards.Add(cache);
        using var zip = new ZipArchive(new MemoryStream(octets));
        foreach (var entree in zip.Entries)
            Entree(s, entree.FullName, () => entree.IsEncrypted ? throw new NeSOuvrePas("archive chiffrée") : entree.Length == 0 && entree.FullName.EndsWith('/') ? null : Lire(entree.Open()));
    }

    void Gzip(Sujet s, byte[] octets)
    {
        var clair = Lire(new GZipStream(new MemoryStream(octets), CompressionMode.Decompress));
        // Un nom d'origine se fouille comme texte ; un autre champ ne se lit pas.
        if ((octets[3] & ~8) != 0) s.Regards.Add(Conteneurs.Libres);
        // La fin d'un gzip dit la somme et la taille de son contenu : si ce n'est pas le nôtre, quelque chose suit.
        var fin = octets.AsSpan(octets.Length - 8);
        if (BinaryPrimitives.ReadUInt32LittleEndian(fin) != Crc32(clair) || BinaryPrimitives.ReadUInt32LittleEndian(fin[4..]) != (uint)clair.Length)
            s.Regards.Add("octets cachés après la fin");
        Contenu(new Sujet(s.Lieu.Dans("gzip"), s.Profondeur + 1, s.Etat), clair);
    }

    public static uint Crc32(byte[] octets)
    {
        uint crc = uint.MaxValue;
        foreach (byte b in octets) crc = (crc >> 8) ^ table[(byte)crc ^ b];
        return ~crc;
    }

    static readonly uint[] table = Enumerable.Range(0, 256).Select(n =>
    {
        uint c = (uint)n;
        for (int k = 0; k < 8; k++) c = (c & 1) != 0 ? 0xEDB88320 ^ (c >> 1) : c >> 1;
        return c;
    }).ToArray();

    void Tar(Sujet s, byte[] octets)
    {
        var flux = new MemoryStream(octets);
        using var tar = new TarReader(flux);
        while (tar.GetNextEntry() is { } entree) Entree(s, entree.Name, () => entree.DataStream == null ? null : Lire(entree.DataStream));
        if (!Conteneurs.TarOrdinaire(octets)) s.Regards.Add(Conteneurs.Libres);
        if (octets.AsSpan((int)Math.Min(flux.Position, octets.Length)).ContainsAnyExcept((byte)0)) s.Regards.Add("octets cachés après la fin");
    }

    /// 7z, rar, xz, bz2, zst, cab : le tar.exe de Windows les récrit en tar, qui garde les noms, les dossiers vides et les comptes.
    void ParWindows(Sujet s, byte[] octets)
    {
        var dossier = Directory.CreateTempSubdirectory("recif-publiable-");
        try
        {
            string archive = Path.Combine(dossier.FullName, "archive"), recrite = Path.Combine(dossier.FullName, "recrite");
            File.WriteAllBytes(archive, octets);
            var depart = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory, "tar.exe"))
            {
                UseShellExecute = false, CreateNoWindow = true, RedirectStandardError = true, RedirectStandardOutput = true, RedirectStandardInput = true,
            };
            foreach (var a in (string[])["--format", "pax", "-cf", recrite, "@" + archive]) depart.ArgumentList.Add(a);
            using var tar = Process.Start(depart);
            tar.StandardInput.Close();
            tar.OutputDataReceived += (_, _) => { };
            tar.ErrorDataReceived += (_, _) => { };
            tar.BeginOutputReadLine();
            tar.BeginErrorReadLine();
            if (!tar.WaitForExit(60_000)) { tar.Kill(); throw new NeSOuvrePas("plus d'une minute pour l'ouvrir"); }
            // Ce qu'un échec a laissé se fouille quand même.
            var clair = File.Exists(recrite) ? File.ReadAllBytes(recrite) : [];
            bool vide = !clair.AsSpan().ContainsAnyExcept((byte)0);
            if (!vide) Contenu(new Sujet(s.Lieu.Dans("tar"), s.Profondeur + 1, s.Etat), clair);
            if (tar.ExitCode != 0) throw new IOException();
            if (vide) throw new NeSOuvrePas("archive vide");
        }
        finally { dossier.Delete(true); }
    }

    /// Les fichiers et les dossiers, à toute profondeur.
    public static IEnumerable<FileSystemInfo> SansSuivreDeLien(DirectoryInfo dossier)
    {
        foreach (var element in dossier.EnumerateFileSystemInfos("*", new EnumerationOptions { AttributesToSkip = 0, IgnoreInaccessible = false }))
        {
            if (element.Attributes.HasFlag(FileAttributes.ReparsePoint)) throw new NeSOuvrePas("un lien, qui n'est pas suivi");
            yield return element;
            if (element is DirectoryInfo sous) foreach (var f in SansSuivreDeLien(sous)) yield return f;
        }
    }

    /// Les morceaux d'un PNG qui ne disent que ses pixels et leurs couleurs.
    static readonly string[] ordinaires = ["IHDR", "PLTE", "IDAT", "IEND", "sRGB", "gAMA", "pHYs", "cHRM", "tRNS", "sBIT", "bKGD"];

    /// Un PNG, morceau par morceau. Les pixels ne se fouillent pas : l'image se regarde.
    void Png(Sujet s, byte[] octets)
    {
        for (int i = 8; i + 12 <= octets.Length;)
        {
            uint taille = BinaryPrimitives.ReadUInt32BigEndian(octets.AsSpan(i));
            if (taille > octets.Length - i - 12) break;
            var nom = Encoding.ASCII.GetString(octets, i + 4, 4);
            var corps = octets[(i + 8)..(i + 8 + (int)taille)];
            i += (int)taille + 12;
            if (nom != "IDAT") Textes(s, corps, null);
            if (!ordinaires.Contains(nom)) s.Regards.Add(nom.All(char.IsAsciiLetter) ? "champ " + nom : "champ inconnu");
            // Les textes, `eXIf` et les profils de couleur, comprimés, commencent après leur nom.
            int debut = nom switch
            {
                "zTXt" or "iCCP" => Apres(corps, 0) + 1,
                "iTXt" when Apres(corps, 0) is var fin && fin + 1 < corps.Length && corps[fin] == 1 => Apres(corps, Apres(corps, fin + 2)),
                _ => -1,
            };
            if (debut >= 0) Degonfle(s, Zlib(corps, debut) ?? throw new NeSOuvrePas($"champ {nom}"), nom);
            if (nom != "IEND") continue;
            if (i < octets.Length)
            {
                s.Regards.Add(Suite(octets.Length - i));
                var suite = octets[i..];
                Contenu(new Sujet(s.Lieu.Dans("après la fin"), s.Profondeur + 1, s.Etat), suite);
            }
            return;
        }
        throw new NeSOuvrePas("image coupée");
    }

    /// La place qui suit le prochain octet nul.
    static int Apres(byte[] octets, int debut)
    {
        int saut = debut > octets.Length ? -1 : octets.AsSpan(debut).IndexOf((byte)0);
        return saut < 0 ? octets.Length : debut + saut + 1;
    }

    static readonly SearchValues<byte> debutsComprimes = SearchValues.Create([0x08, 0x18, 0x28, 0x38, 0x48, 0x58, 0x68, 0x78, 0x1F, (byte)'P']);

    /// Ce qui s'ouvre au milieu d'un binaire : les morceaux zlib d'un PDF ou d'une police, un gzip, les entrées d'un zip collé.
    void Renfermes(Sujet s, byte[] octets)
    {
        for (int i = 0; i + 8 < octets.Length; i++)
        {
            int saut = octets.AsSpan(i, octets.Length - i - 8).IndexOfAny(debutsComprimes);
            if (saut < 0) return;
            i += saut;
            var ici = octets.AsSpan(i);
            byte[] clair = null;
            if (ici[0] == 0x1F) clair = ici[1] == 0x8B && ici[2] == 8 && ici[3] < 0x20 ? Essayer(octets, i, f => new GZipStream(f, CompressionMode.Decompress)) : null;
            else if (ici[0] == 'P')
            {
                if (!ici.StartsWith("PK\x03\x04"u8) || ici.Length < 30) continue;
                int nom = BinaryPrimitives.ReadUInt16LittleEndian(ici[26..]), debut = i + 30 + nom + BinaryPrimitives.ReadUInt16LittleEndian(ici[28..]);
                if (debut >= octets.Length) continue;
                Nom(s.Lieu.Dans("zip"), Codages.Utf8Ou1252(octets.AsSpan(i + 30, nom)));
                if (ici[8] != 0) clair = Essayer(octets, debut, f => new DeflateStream(f, CompressionMode.Decompress));
            }
            else clair = Zlib(octets, i);
            if (clair is not { Length: >= 4 }) continue;
            // Un fichier entier, dans ce binaire, se fouille comme un fichier.
            if (Genres.De(clair) is Genre.Zip or Genre.Gzip or Genre.Tar or Genre.Archive) Contenu(new Sujet(s.Lieu.Dans("comprimé"), s.Profondeur + 1, s.Etat), clair);
            else Degonfle(s, clair, Genres.De(octets) is Genre.Programme or Genre.Inconnu ? null : "comprimé");
        }
    }

    /// Le zlib qui commence ici, si c'en est un : huit pour la méthode, et un en-tête divisible par 31.
    static byte[] Zlib(byte[] octets, int debut)
    {
        if (debut + 2 > octets.Length || (octets[debut] & 0x8F) != 8 || (octets[debut + 1] & 0x20) != 0 || ((octets[debut] << 8) | octets[debut + 1]) % 31 != 0) return null;
        return Essayer(octets, debut, f => new ZLibStream(f, CompressionMode.Decompress));
    }

    [ThreadStatic] static byte[] bloc;

    /// Ce qui se lit avant la première faute, ou rien.
    static byte[] Essayer(byte[] octets, int debut, Func<Stream, Stream> ouvrir)
    {
        bloc ??= new byte[1 << 16];
        MemoryStream clair = null;
        try
        {
            using var flux = ouvrir(new MemoryStream(octets, debut, octets.Length - debut, false));
            for (int lus; (lus = flux.Read(bloc)) > 0 && (clair?.Length ?? 0) < ClairAuPlus;) (clair ??= new MemoryStream()).Write(bloc, 0, lus);
        }
        catch (Exception e) when (e is InvalidDataException or IOException) { }
        return clair?.ToArray();
    }
}
