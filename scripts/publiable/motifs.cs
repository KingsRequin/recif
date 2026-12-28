// Ce que cherche publiable.ps1 : la liste privée des motifs, la forme commune où tout se compare, et les endroits où le
// pseudo est permis. Une erreur dit la ligne en cause, jamais ce qu'elle contient.
using System;
using System.Buffers;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Enumeration;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

namespace Recif.Publiable;

public sealed class Refus(string message) : Exception(message);

/// Un texte ramené à une forme commune : minuscules sans accents, `\` et `/` confondus et jamais doublés ; blancs, fins de
/// ligne, tirets et soulignés confondus en une espace.
public sealed class Norme
{
    public string Texte = "";
    readonly List<int> finsDeLigne = [];

    static readonly string[] plies = new string[char.MaxValue + 1];

    public static Norme De(ReadOnlySpan<char> texte)
    {
        var norme = new Norme();
        // Hors ASCII, un signe donne au plus quatre lettres.
        int autres = 0;
        foreach (char c in texte) if (c >= 128) autres++;
        var sortie = ArrayPool<char>.Shared.Rent(texte.Length + 3 * autres);
        int n = 0;
        foreach (char c in texte)
        {
            if (c == '\n') norme.finsDeLigne.Add(n);
            if (c < 128)
            {
                char d = c is <= ' ' or '-' or '_' or '\x7f' ? ' ' : c == '\\' ? '/' : char.ToLowerInvariant(c);
                if (d is not (' ' or '/') || n == 0 || sortie[n - 1] != d) sortie[n++] = d;
                continue;
            }
            foreach (char d in plies[c] ??= Plier(c))
                if (d != ' ' || n == 0 || sortie[n - 1] != ' ') sortie[n++] = d;
        }
        norme.Texte = new string(sortie, 0, n);
        ArrayPool<char>.Shared.Return(sortie);
        return norme;
    }

    public int Ligne(int place)
    {
        int rang = finsDeLigne.BinarySearch(place + 1);
        return (rang < 0 ? ~rang : rang) + 1;
    }

    static string Plier(char c)
    {
        if (c is 'œ' or 'Œ') return "oe";
        if (c is 'æ' or 'Æ') return "ae";
        if (char.IsSurrogate(c)) return c.ToString();
        var genre = char.GetUnicodeCategory(c);
        // Les signes qui isolent un nom cité (U+2068, U+2069) bornent un mot ; les autres signes sans largeur n'existent pas.
        if (c is >= '\u2066' and <= '\u2069') return " ";
        if (genre == UnicodeCategory.Format) return "";
        if (genre is UnicodeCategory.DashPunctuation or UnicodeCategory.SpaceSeparator or UnicodeCategory.Control
            or UnicodeCategory.LineSeparator or UnicodeCategory.ParagraphSeparator) return " ";
        string plie;
        try { plie = c.ToString().Normalize(NormalizationForm.FormKD); }
        catch (ArgumentException) { return c.ToString(); }
        plie = string.Concat(plie.Where(d => char.GetUnicodeCategory(d) != UnicodeCategory.NonSpacingMark)).ToLowerInvariant();
        return plie.Length <= 4 ? plie : c.ToString();
    }
}

/// La forme commune réduite encore, pour ce qui s'écrit en morceaux ; `places` dit d'où vient chaque signe.
sealed class Reduite
{
    readonly StringBuilder texte = new();
    readonly List<int> places = [];

    public string Texte => texte.ToString();
    public int Place(int i) => places[i];

    void Ajouter(char c, int place) { texte.Append(c); places.Add(place); }

    /// Les lettres et les chiffres seuls, balises ôtées : un motif de plusieurs mots coupé par un commentaire, du gras ou `<b>`.
    public static Reduite Serree(string norme)
    {
        var r = new Reduite();
        for (int i = 0; i < norme.Length; i++)
        {
            if (norme[i] == '<')
            {
                int fin = norme.AsSpan(i + 1, Math.Min(300, norme.Length - i - 1)).IndexOfAny('<', '>');
                if (fin >= 0 && norme[i + 1 + fin] == '>') { i += fin + 1; continue; }
            }
            if (char.IsLetterOrDigit(norme[i])) r.Ajouter(norme[i], i);
        }
        return r;
    }

    static readonly Regex joint = new(@"(?:[""'`#>*,()\[\]{}&+/ ]|::|\.(?=(?:join|push|child)\b)|\b(?:join|push|child|pathbuf|path|new|r)\b)+", RegexOptions.Compiled);

    /// Un chemin écrit segment par segment : `join("a")`, `["C:", "a"]`.
    public static Reduite Chemin(string norme)
    {
        var r = new Reduite();
        int suite = 0;
        foreach (var j in joint.EnumerateMatches(norme))
        {
            for (; suite < j.Index; suite++) r.Ajouter(norme[suite], suite);
            r.Ajouter('/', j.Index);
            suite = j.Index + j.Length;
        }
        for (; suite < norme.Length; suite++) r.Ajouter(norme[suite], suite);
        return r;
    }
}

/// Une chaîne cherchée dans la forme commune. `Mot` : entière, sans lettre ni chiffre autour. `Court` : le début d'un nom
/// court de Windows, suivi de son chiffre. `Entier` : ce qu'une forme réduite était, déjà cherché tel quel.
record struct Forme(string Texte, int Rang, bool Mot, bool Court, string Entier = null);

public readonly record struct Trouve(int Rang, int Ligne, string Comment = null);

/// Des formes cherchées ensemble.
sealed class Formes
{
    readonly Dictionary<char, List<Forme>> parDebut = [];
    SearchValues<string> toutes;

    public void Ajouter(Forme forme)
    {
        if (!parDebut.TryGetValue(forme.Texte[0], out var liste)) parDebut[forme.Texte[0]] = liste = [];
        // Deux motifs au même nom court n'en font qu'une touche.
        if (!forme.Court || !liste.Any(f => f.Court && f.Texte == forme.Texte)) liste.Add(forme);
    }

    public void Finir()
    {
        if (parDebut.Count > 0) toutes = SearchValues.Create([.. parDebut.Values.SelectMany(f => f).Select(f => f.Texte).Distinct()], StringComparison.Ordinal);
    }

    public IEnumerable<(int Place, Forme Forme)> Chercher(string texte)
    {
        if (toutes == null) yield break;
        for (int place = 0; ; place++)
        {
            int saut = texte.AsSpan(place).IndexOfAny(toutes);
            if (saut < 0) yield break;
            place += saut;
            foreach (var forme in parDebut[texte[place]])
                if (Tient(texte, place, forme)) yield return (place, forme);
        }
    }

    static bool Tient(string texte, int place, Forme forme)
    {
        if (string.CompareOrdinal(texte, place, forme.Texte, 0, forme.Texte.Length) != 0) return false;
        int fin = place + forme.Texte.Length;
        // « type: images » n'est pas le disque E:.
        bool disque = forme.Texte.Length > 1 && forme.Texte[1] == ':';
        if ((forme.Mot || disque) && place > 0 && char.IsLetterOrDigit(texte[place - 1])) return false;
        if (forme.Court) return fin < texte.Length && char.IsAsciiDigit(texte[fin]);
        return !forme.Mot || fin == texte.Length || !char.IsLetterOrDigit(texte[fin]);
    }
}

public sealed class Motifs
{
    /// Les seuls genres que la liste des endroits permis peut laisser passer : le pseudo, public, et ce qu'attrapent des
    /// règles générales (tout courriel, toute adresse privée, tout dossier de profil).
    static readonly string[] permissibles = ["pseudo", "courriel", "reseau", "chemin"];

    readonly Dictionary<int, string> genres = [];
    readonly List<(int Rang, Regex Regle)> regles = [];
    readonly Formes formes = new(), serrees = new(), chemins = new();
    readonly List<(string Genre, string Chemin, string Contexte)> permis = [];

    public int Nombre => genres.Count;
    /// Les lignes d'attente, « # genre forme <quoi> », que personne n'a encore remplies.
    public int ARemplir { get; private set; }
    public string Genre(int rang) => genres[rang];
    internal bool EstRegle(int rang) => regles.Any(r => r.Rang == rang);
    internal Regex Regle(int rang) => regles.Single(r => r.Rang == rang).Regle;

    /// Une ligne : genre, forme (texte, mot, regle), motif. Le rang d'un motif est le numéro de sa ligne.
    public static Motifs Lire(string fichier, string fichierPermis)
    {
        var motifs = new Motifs();
        var temoins = new List<(int, string)>();
        foreach (var (ligne, n) in Lignes(fichier, "la liste des motifs"))
        {
            var mots = ligne.Split((char[])null, 3, StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
            if (mots.Length != 3) throw new Refus($"liste des motifs, ligne {n} : il faut un genre, une forme et un motif");
            // Un motif précis se refuse partout ; seule une règle générale a ses endroits permis, et le pseudo, qui est public.
            if (mots[1] != "regle" && mots[0] != "pseudo" && permissibles.Contains(mots[0]))
                throw new Refus($"liste des motifs, ligne {n} : un motif précis ne prend pas un genre qui se permet");
            motifs.genres[n] = mots[0];
            if (mots[1] == "regle") motifs.AjouterRegle(n, mots[2]);
            else if (mots[1] is "texte" or "mot")
            {
                motifs.AjouterTexte(n, mots[2], mots[1] == "mot");
                temoins.Add((n, mots[2]));
            }
            else throw new Refus($"liste des motifs, ligne {n} : forme inconnue");
        }
        motifs.ARemplir = File.ReadLines(fichier).Count(l => Regex.IsMatch(l, @"^#\s*\w+\s+(?:texte|mot|regle)\s+<"));
        if (motifs.Nombre == 0) throw new Refus("la liste des motifs est vide");
        foreach (var f in (Formes[])[motifs.formes, motifs.serrees, motifs.chemins]) f.Finir();
        motifs.LirePermis(fichierPermis);
        // Chaque texte se retrouve lui-même : une liste qui ne chercherait rien ne passe pas.
        foreach (var (rang, texte) in temoins)
            if (!motifs.Chercher(texte, null).Any(t => t.Rang == rang))
                throw new Refus($"liste des motifs, ligne {rang} : le motif ne se trouve pas lui-même");
        return motifs;
    }

    static IEnumerable<(string, int)> Lignes(string fichier, string nom)
    {
        if (!File.Exists(fichier)) throw new Refus($"{nom} manque");
        string texte;
        try { texte = new UTF8Encoding(false, true).GetString(File.ReadAllBytes(fichier)); }
        catch (ArgumentException) { throw new Refus($"{nom} n'est pas en UTF-8"); }
        int n = 0;
        foreach (var brute in texte.TrimStart('\ufeff').Split('\n'))
        {
            n++;
            var ligne = brute.Trim();
            if (ligne.Length > 0 && ligne[0] != '#') yield return (ligne, n);
        }
    }

    /// Une ligne : empreinte, état, chemin, et après deux espaces et # ce que le fichier porte.
    public static Dictionary<(string, string), Etat> LireRegardes(string fichier)
    {
        var vus = new Dictionary<(string, string), Etat>();
        foreach (var (ligne, n) in Lignes(fichier, "la liste des fichiers regardés"))
        {
            var mots = ligne.Split("  # ")[0].Split(' ', 3, StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
            if (mots.Length < 3 || !Regex.IsMatch(mots[0], "^[0-9a-f]{64}$") || mots[1] is not ("vu" or "fermé"))
                throw new Refus($"liste des fichiers regardés, ligne {n} : il faut une empreinte, « vu » ou « fermé », et un chemin");
            vus[(mots[0], mots[2])] = mots[1] == "vu" ? Etat.Vu : Etat.Ferme;
        }
        return vus;
    }

    void AjouterTexte(int rang, string texte, bool mot)
    {
        var norme = Norme.De(texte).Texte.Trim();
        if (norme.Length < 4) throw new Refus($"liste des motifs, ligne {rang} : motif trop court");
        formes.Ajouter(new Forme(norme, rang, mot, false));
        if (norme.Contains(":/") || norme.StartsWith("users/")) chemins.Ajouter(new Forme(Reduite.Chemin(norme).Texte, rang, mot, false));
        // Un bout de chemin, « /e/a », se lirait dans des mots ordinaires.
        else if ((norme.Contains(' ') || !norme.Contains('/')) && Reduite.Serree(norme).Texte is { Length: >= 7 } serree) serrees.Ajouter(new Forme(serree, rang, false, false, norme));
        // Le nom court de Windows (8.3) du dernier morceau : six signes, un tilde, un chiffre.
        var nom = texte.TrimEnd('\\', '/').Split('\\', '/')[^1];
        var tasse = Norme.De(string.Concat(nom.Where(c => c is not (' ' or '.' or '+' or ',' or ';' or '=' or '[' or ']')))).Texte;
        if (tasse.Length > 8 || (tasse.Length >= 6 && tasse.Length != nom.Length)) formes.Ajouter(new Forme(tasse[..6] + "~", rang, true, true));
    }

    void AjouterRegle(int rang, string regle)
    {
        Regex lue;
        try { lue = new Regex(regle, RegexOptions.Compiled | RegexOptions.CultureInvariant, TimeSpan.FromSeconds(20)); }
        catch (ArgumentException) { throw new Refus($"liste des motifs, ligne {rang} : règle mal écrite"); }
        if (lue.IsMatch("")) throw new Refus($"liste des motifs, ligne {rang} : cette règle prend tout");
        regles.Add((rang, lue));
    }

    /// Une ligne : genre | chemin | contexte | raison. Le contexte est le texte qui doit entourer le motif, ou `*`.
    void LirePermis(string fichier)
    {
        foreach (var (ligne, n) in Lignes(fichier, "la liste des endroits permis"))
        {
            var parts = ligne.Split('|', StringSplitOptions.TrimEntries);
            if (parts.Length != 4 || parts.Any(p => p.Length == 0))
                throw new Refus($"liste des endroits permis, ligne {n} : il faut un genre, un chemin, un contexte et une raison");
            if (!permissibles.Contains(parts[0])) throw new Refus($"liste des endroits permis, ligne {n} : ce genre ne se permet nulle part");
            if (parts[1].Trim('*', '/', '.') == "" && parts[2] == "*") throw new Refus($"liste des endroits permis, ligne {n} : elle permet tout");
            permis.Add((parts[0], parts[1], parts[2] == "*" ? null : Norme.De(parts[2]).Texte));
        }
    }

    /// Ce que porte ce texte, tel quel. `lieu` : le chemin où un motif est peut-être permis.
    List<Trouve> Chercher(string texte, string lieu) => Chercher(texte, Norme.De(texte), lieu);

    List<Trouve> Chercher(string texte, Norme norme, string lieu)
    {
        var trouves = new List<Trouve>();
        foreach (var (place, forme) in formes.Chercher(norme.Texte))
            if (forme.Court || !EstPermis(norme.Texte, place, forme.Texte.Length, forme.Rang, lieu)) trouves.Add(new Trouve(forme.Rang, norme.Ligne(place)));
        foreach (var (rang, regle) in regles)
            foreach (var trouve in regle.EnumerateMatches(texte))
            {
                var pris = Norme.De(texte.AsSpan(trouve.Index, trouve.Length)).Texte;
                if (!EstPermis(pris, 0, pris.Length, rang, lieu)) trouves.Add(new Trouve(rang, 1 + texte.AsSpan(0, trouve.Index).Count('\n')));
            }
        return trouves;
    }

    /// De même, sous tous les déguisements connus : échappé, encodé deux fois, en morceaux, en base64 ou en hexadécimal.
    /// `ouvrir` prend un base64 qui est un fichier entier, avec sa ligne, et dit s'il s'en charge.
    public List<Trouve> Partout(string texte, string lieu, Func<byte[], int, bool> ouvrir = null)
    {
        var trouves = new List<Trouve>();
        var deja = new HashSet<Trouve>();
        void Ajouter(IEnumerable<Trouve> autres, string comment)
        {
            // Dans une même lecture, chaque fois compte ; d'une lecture à l'autre, la même place ne compte qu'une fois.
            var neufs = autres.Where(t => !deja.Contains(t)).ToList();
            deja.UnionWith(neufs);
            trouves.AddRange(neufs.Select(t => t with { Comment = comment }));
        }
        foreach (var (lecture, comment) in ((string, string)[])[(texte, null), (Codages.Differentes(texte, Codages.SansEchappements(texte)), "échappé"),
            (Codages.Differentes(texte, Codages.EncodeDeuxFois(texte)), "encodé deux fois")])
        {
            if (lecture == null) continue;
            var norme = Norme.De(lecture);
            Ajouter(Chercher(lecture, norme, lieu), comment);
            foreach (var (reduite, cherchees) in ((Reduite, Formes)[])[(Reduite.Serree(norme.Texte), serrees), (Reduite.Chemin(norme.Texte), chemins)])
                Ajouter(cherchees.Chercher(reduite.Texte).Where(t => !(t.Forme.Entier is { } entier && string.CompareOrdinal(norme.Texte, reduite.Place(t.Place), entier, 0, entier.Length) == 0)
                        && !EstPermis(reduite.Texte, t.Place, t.Forme.Texte.Length, t.Forme.Rang, lieu))
                    .Select(t => new Trouve(t.Forme.Rang, norme.Ligne(reduite.Place(t.Place)))), "en morceaux");
        }
        // Les quatre départs d’un bloc base64 ont la même place. Le codage suivant
        // peut repartir du début. Ne pas recompter tout le fichier pour chaque bloc.
        int position = 0, numero = 1;
        int Ligne(int place)
        {
            if (place < position) { position = 0; numero = 1; }
            numero += texte.AsSpan(position, place - position).Count('\n');
            position = place;
            return numero;
        }
        foreach (var (octets, place, comment) in Codages.Decodes(texte))
        {
            if (ouvrir != null && octets.Length > 8 && ouvrir(octets, comment.StartsWith("base64") ? Ligne(place) : 0)) continue;
            foreach (var lu in Codages.Lectures(octets))
                foreach (var t in Chercher(lu, lieu)) trouves.Add(new Trouve(t.Rang, Ligne(place), comment));
        }
        return trouves;
    }

    bool EstPermis(string texte, int place, int longueur, int rang, string lieu)
    {
        if (lieu == null) return false;
        foreach (var (genre, chemin, contexte) in permis)
        {
            if (genre != genres[rang] || !FileSystemName.MatchesSimpleExpression(chemin, lieu)) continue;
            if (contexte == null) return true;
            // Le contexte entoure le motif ; un courriel entier peut aussi finir par le domaine permis.
            if (contexte[0] == '@' && texte.AsSpan(place, longueur).EndsWith(contexte)) return true;
            for (int d = Math.Max(0, place + longueur - contexte.Length); d <= place; d++)
                if (string.CompareOrdinal(texte, d, contexte, 0, contexte.Length) == 0) return true;
        }
        return false;
    }

    /// Vrai si ce nom et cette adresse sont ceux qu'un commit peut porter.
    public bool EstAuteur(string qui) => permis.Any(p => p.Chemin == "(commit)" && p.Contexte == Norme.De(qui).Texte);
}

/// Ce que `regardes.txt` dit d'une empreinte : `Vu`, quelqu'un l'a regardé en entier ; `Ferme`, il ne s'ouvre pas, et c'est accepté.
public enum Etat { Rien, Vu, Ferme }
