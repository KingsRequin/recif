// Les codages et les déguisements d'un texte, pour publiable.ps1.
using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Linq;
using System.Net;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Text.Unicode;

namespace Recif.Publiable;

static class Codages
{
    const string Haut1252 = "€\u0081‚ƒ„…†‡ˆ‰Š‹Œ\u008dŽ\u008f\u0090‘’“”•–—˜™š›œ\u009džŸ";

    /// UTF-8, où un octet qui n'en est pas se lit en Windows-1252.
    public static string Utf8Ou1252(ReadOnlySpan<byte> octets)
    {
        var sortie = new char[octets.Length];
        int n = 0;
        while (octets.Length > 0)
        {
            int ascii = octets.IndexOfAnyInRange((byte)0x80, (byte)0xFF);
            if (ascii < 0) ascii = octets.Length;
            Encoding.ASCII.GetChars(octets[..ascii], sortie.AsSpan(n));
            n += ascii;
            octets = octets[ascii..];
            if (octets.Length == 0) break;
            if (Rune.DecodeFromUtf8(octets, out var rune, out int lus) == System.Buffers.OperationStatus.Done) n += rune.EncodeToUtf16(sortie.AsSpan(n));
            else
            {
                lus = 1;
                sortie[n++] = octets[0] < 0xA0 ? Haut1252[octets[0] - 0x80] : (char)octets[0];
            }
            octets = octets[lus..];
        }
        return new string(sortie, 0, n);
    }

    static readonly Encoding console = CodePagesEncodingProvider.Instance.GetEncoding(850);

    /// Chaque façon de lire ces octets. Un octet nul peut dire de l'UTF-16, dans les deux sens et aux deux décalages ; un texte
    /// qui n'est pas de l'UTF-8 peut venir de la console de Windows.
    public static IEnumerable<string> Lectures(ReadOnlyMemory<byte> octets)
    {
        yield return Utf8Ou1252(octets.Span);
        if (octets.Span.IndexOf((byte)0) < 0)
        {
            if (!Utf8.IsValid(octets.Span)) yield return console.GetString(octets.Span);
            yield break;
        }
        foreach (var quatre in (Encoding[])[Encoding.UTF32, new UTF32Encoding(true, true)])
            if (octets.Span.StartsWith(quatre.Preamble)) yield return quatre.GetString(octets.Span);
        for (int decalage = 0; decalage < 2; decalage++)
        {
            if (octets.Length < decalage + 2) yield break;
            var paires = octets.Slice(decalage, (octets.Length - decalage) & ~1);
            yield return new string(MemoryMarshal.Cast<byte, char>(paires.Span));
            yield return string.Create(paires.Length / 2, paires, (sortie, p) =>
                BinaryPrimitives.ReverseEndianness(MemoryMarshal.Cast<byte, ushort>(p.Span), MemoryMarshal.Cast<char, ushort>(sortie)));
        }
    }

    static readonly Regex echappement = new(
        @"\\u\{(?<n>[0-9a-fA-F]{1,6})\}|\\u(?<n>[0-9a-fA-F]{4})|(?<x>(?:\\x[0-9a-fA-F]{2})+)|(?<o>(?:\\[0-3][0-7]{2})+)|(?<x>(?:%[0-9a-fA-F]{2})+)"
        + @"|(?<x>(?:=[0-9A-F]{2})+)|(?<x>(?:\\'[0-9a-fA-F]{2})+)|\\(?<s>[\\/])|(?<b>\\[nrt])|(?<e>&(?:\#[0-9]{1,7}|\#[xX][0-9a-fA-F]{1,6}|[a-zA-Z][a-zA-Z0-9]{1,30});)", RegexOptions.Compiled);

    /// Le texte sans ses échappements (`\u00e9`, `\u{e9}`, `\xc3`, `\303`, `%C3`, `&eacute;`, `\n`), défaits jusqu'au dernier ; rien
    /// s'il n'en a pas. Une fin de ligne échappée devient une espace : le numéro des lignes ne change pas.
    public static string SansEchappements(string texte)
    {
        string clair = null;
        for (int tour = 0; tour < 5; tour++)
        {
            var avant = clair ?? texte;
            if (!echappement.IsMatch(avant)) break;
            var apres = echappement.Replace(avant, Defaire);
            if (apres == avant) break;
            clair = apres;
        }
        return clair;
    }

    /// Les lignes de `clair` qui diffèrent de `texte`, avec leurs voisines ; les autres, déjà cherchées, se vident sans changer
    /// le compte des lignes.
    public static string Differentes(string texte, string clair)
    {
        if (clair == null) return null;
        string[] avant = texte.Split('\n'), apres = clair.Split('\n');
        if (avant.Length != apres.Length) return clair;
        var differe = new bool[avant.Length + 2];
        for (int i = 0; i < avant.Length; i++) differe[i + 1] = avant[i] != apres[i];
        for (int i = 0; i < apres.Length; i++) if (!differe[i] && !differe[i + 1] && !differe[i + 2]) apres[i] = "";
        return string.Join('\n', apres);
    }

    static string Defaire(Match m)
    {
        string dit;
        if (m.Groups["n"].Success)
        {
            int n = Convert.ToInt32(m.Groups["n"].Value, 16);
            dit = Rune.IsValid(n) ? new Rune(n).ToString() : m.Value;
        }
        else if (m.Groups["x"].Success) dit = Utf8Ou1252(Convert.FromHexString(m.Value.Replace("\\x", "").Replace("\\'", "").Replace("%", "").Replace("=", "")));
        else if (m.Groups["o"].Success) dit = Utf8Ou1252(m.Value.Split('\\', StringSplitOptions.RemoveEmptyEntries).Select(o => Convert.ToByte(o, 8)).ToArray());
        else if (m.Groups["s"].Success) dit = m.Groups["s"].Value;
        else if (m.Groups["b"].Success) dit = " ";
        else dit = WebUtility.HtmlDecode(m.Value);
        return dit.Replace('\n', ' ');
    }

    /// Un UTF-8 pris pour du Windows-1252 et encodé de nouveau (« Ã© »), remis droit ; rien si le texte n'en a pas.
    public static string EncodeDeuxFois(string texte)
    {
        if (texte.AsSpan().IndexOfAny('Ã', 'Â') < 0) return null;
        var octets = new List<byte>(texte.Length);
        foreach (char c in texte)
        {
            int haut = c < 0x80 || c is >= '\u00a0' and <= '\u00ff' ? c : Haut1252.IndexOf(c) is >= 0 and var i ? 0x80 + i : ' ';
            octets.Add((byte)haut);
        }
        return Utf8Ou1252(CollectionsMarshal.AsSpan(octets));
    }

    static bool EstBase64(char c) => char.IsAsciiLetterOrDigit(c) || c is '+' or '/' or '-' or '_';

    static readonly Regex hexadecimal = new(@"(?:(?:0x|\\x)?[0-9a-fA-F]{2}[,;:\s\\]{0,8}){5,}", RegexOptions.Compiled);

    static readonly Regex decimal_ = new(@"(?:(?<!\d)(?:9|1[03]|3[2-9]|[4-9]\d|1\d\d|2[0-4]\d|25[0-5])(?:u8)?[,;\s]{1,8}){5,}(?:\d{2,3}(?!\d))?", RegexOptions.Compiled);

    /// Ce que disent les suites de base64 et d'hexadécimal de ce texte. Un nom ou un chemin peut toucher le début d'un base64 :
    /// les quatre départs se lisent.
    public static IEnumerable<(byte[] Octets, int Place, string Comment)> Decodes(string texte)
    {
        foreach (var (suite, place) in SuitesBase64(texte))
            for (int depart = 0; depart < 4; depart++)
            {
                int longueur = (suite.Length - depart) / 4 * 4;
                // La fin sans ses signes `=` : deux ou trois lettres disent encore un ou deux octets.
                int fin = suite.Length - depart - longueur;
                if (longueur + fin < 4) break;
                var bloc = suite.Substring(depart, fin >= 2 ? longueur + fin : longueur);
                yield return (Convert.FromBase64String(bloc.PadRight((bloc.Length + 3) / 4 * 4, '=')), place, "base64");
            }
        foreach (Match m in hexadecimal.Matches(texte))
        {
            var chiffres = string.Concat(m.Value.Replace("0x", "").Where(char.IsAsciiHexDigit));
            yield return (Convert.FromHexString(chiffres.AsSpan(0, chiffres.Length & ~1)), m.Index, "hexadécimal");
        }
        foreach (Match m in decimal_.Matches(texte))
            yield return (Regex.Matches(m.Value.Replace("u8", ""), @"\d+").Select(n => (byte)int.Parse(n.Value)).ToArray(), m.Index, "décimal");
    }

    /// Les suites de huit lettres au moins ; une suite coupée en lignes, entre guillemets ou non, se recolle.
    static IEnumerable<(string, int)> SuitesBase64(string texte)
    {
        var suite = new StringBuilder();
        for (int i = 0; i < texte.Length;)
        {
            if (!EstBase64(texte[i])) { i++; continue; }
            int debut = i;
            suite.Clear();
            while (true)
            {
                int ligne = i;
                while (i < texte.Length && EstBase64(texte[i])) i++;
                suite.Append(texte, ligne, i - ligne);
                if (i - ligne < 20) break;
                int suivante = i;
                bool autreLigne = false;
                while (suivante < texte.Length && texte[suivante] is '\r' or '\n' or ' ' or '\t' or '"' or '\'' or ',' or '\\' or '#' or '*' or '>')
                    autreLigne |= texte[suivante++] == '\n';
                if (!autreLigne || suivante >= texte.Length || !EstBase64(texte[suivante])) break;
                i = suivante;
            }
            if (suite.Length >= 8) yield return (suite.Replace('-', '+').Replace('_', '/').ToString(), debut);
        }
    }
}
