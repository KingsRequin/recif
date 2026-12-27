// Ce que publiable.ps1 fouille : la tête d'un dépôt, tout son historique, ce qu'un envoi emporte, ou des dossiers ; et ce
// qu'il en dit, sans jamais dire un motif.
using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading.Tasks;

namespace Recif.Publiable;

public sealed class Garde
{
    const string DesCommits = "(commit)", DesEtiquettes = "(étiquette)", DesReferences = "(référence)";

    readonly Motifs motifs;
    readonly Fouille fouille;
    ExpertiseDistribution expertise;
    public void Expertise(string chemin) => expertise = new ExpertiseDistribution(chemin);
    readonly System.Diagnostics.Stopwatch montre = System.Diagnostics.Stopwatch.StartNew();
    int commits;
    bool lesNomsSuffisent, avecObjets;

    public Garde(string depot, string fichierMotifs, string fichierPermis, string fichierRegardes, bool crochet)
    {
        if (string.IsNullOrEmpty(fichierMotifs))
        {
            // La liste privée vit dans le dossier principal, que ses copies de travail partagent.
            using var d = new Depot(depot, crochet);
            var git = d.Lignes("", "rev-parse", "--path-format=absolute", "--git-common-dir")[0].Trim();
            fichierMotifs = Path.Combine(Path.GetDirectoryName(Path.GetFullPath(git)), ".superpowers", "prive", "motifs.txt");
        }
        motifs = Motifs.Lire(fichierMotifs, fichierPermis);
        fouille = new Fouille(motifs, Motifs.LireRegardes(fichierRegardes));
    }

    // --- Ce qui se fouille ---

    /// Les fichiers du dernier commit, et rien d'avant.
    public void Tete(string depot)
    {
        using var d = new Depot(depot, false);
        var fichiers = new HashSet<(string, string)>();
        foreach (var ligne in d.Morceaux("", "ls-tree", "-r", "-z", "--full-tree", "HEAD"))
        {
            int nom = ligne.IndexOf('\t');
            var mots = ligne[..nom].Split(' ');
            fichiers.Add((mots[1] == "blob" ? mots[2] : null, ligne[(nom + 1)..]));
        }
        Fichiers(d, fichiers);
    }

    /// Tout ce que portent le dernier commit et les étiquettes : ce que recevrait un dépôt neuf.
    public void Historique(string depot)
    {
        using var d = new Depot(depot, false);
        var partent = new List<string> { d.Lignes("", "rev-parse", "--verify", "HEAD^{commit}")[0] };
        foreach (var ligne in d.Lignes("", "for-each-ref", "--format=%(objectname) %(refname)", "refs/tags"))
        {
            var mots = ligne.Split(' ', 2);
            Reference(mots[1]);
            partent.Add(mots[0]);
        }
        Portee(d, partent, []);
    }

    /// Un texte qui part hors de git : les notes d'une version, une description.
    public void Texte(string fichier)
    {
        byte[] octets;
        try { octets = File.ReadAllBytes(fichier); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { throw new Refus("le texte à fouiller ne se lit pas"); }
        if (octets.Length == 0) throw new Refus("rien n'a été fouillé : le texte est vide");
        fouille.Contenu(new Lieu("(texte)"), octets);
    }

    /// Vrai si le crochet de ce dépôt est bien `fichier` : un clone n'en reçoit pas, et `core.hooksPath` peut l'écarter.
    public static bool CrochetPose(string depot, string fichier)
    {
        using var d = new Depot(depot, false);
        var pose = d.Lignes("", "rev-parse", "--path-format=absolute", "--git-path", "hooks/pre-push")[0].Trim();
        return File.Exists(pose) && File.ReadAllText(pose).ReplaceLineEndings("\n") == File.ReadAllText(fichier).ReplaceLineEndings("\n");
    }

    /// Ce que git donne au crochet pre-push : une ligne par référence, « locale, objet, là-bas, objet d'avant ».
    public void Envoi(string depot, string adresse, string lignes)
    {
        using var d = new Depot(depot, true);
        var partent = new List<string>();
        foreach (var ligne in lignes.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            var mots = ligne.Split(' ');
            if (mots.Length != 4) throw new Refus("git a donné au crochet une ligne inconnue");
            Reference(mots[2]);
            if (mots[1].Trim('0') != "") partent.Add(mots[1]);
        }
        // Un nom seul peut partir : une étiquette sur un commit déjà là-bas, une branche qu'on retire. Rien du tout, quand là-bas
        // est déjà à jour.
        lesNomsSuffisent = true;
        if (partent.Count == 0) return;
        // Ce qui est déjà là-bas se demande au distant : ce que le dépôt local s'en rappelle peut être faux, ou d'un autre.
        // Sans réponse, tout se fouille.
        var labas = string.IsNullOrEmpty(adresse) ? null : d.Essayer("", "ls-remote", "--", adresse);
        var deja = labas == null ? [] : Encoding.UTF8.GetString(labas).Split('\n', StringSplitOptions.RemoveEmptyEntries)
            .Select(l => l.Split('\t')[0]).Distinct().Where(sha => d.Objet(sha) != null).ToList();
        Portee(d, partent, deja);
    }

    public void Dossiers(string[] dossiers)
    {
        foreach (var dossier in dossiers)
        {
            var racine = new DirectoryInfo(dossier);
            if (!racine.Exists) throw new Refus("un dossier à fouiller n'existe pas");
            int avant = fouille.Noms;
            Parallel.ForEach(Fouille.SansSuivreDeLien(racine).OfType<FileInfo>(), fichier =>
            {
                var lieu = new Lieu(Path.GetRelativePath(racine.FullName, fichier.FullName).Replace('\\', '/'));
                fouille.Nom(lieu, lieu.Chemin);
                byte[] octets;
                try { octets = File.ReadAllBytes(fichier.FullName); }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException)
                {
                    fouille.Refuses.Add((lieu, "ne se lit pas"));
                    return;
                }
                if (expertise != null) lieu = lieu with { Objet = Convert.ToHexStringLower(System.Security.Cryptography.SHA256.HashData(octets)) };
                fouille.Contenu(lieu, octets);
            });
            if (fouille.Noms == avant) throw new Refus("rien n'a été fouillé : un dossier est vide");
        }
    }

    /// Les commits que donnent `partent` sans `deja` : leurs messages, leurs auteurs, et chaque fichier que l'un d'eux a posé,
    /// retiré ensuite ou non.
    void Portee(Depot d, List<string> partent, List<string> deja)
    {
        avecObjets = true;
        var portee = string.Concat(partent.Select(s => s + "\n").Concat(deja.Select(s => $"^{s}\n")));
        foreach (var sha in partent.Distinct()) Etiquette(d, sha);

        var lesCommits = d.Lignes(portee, "rev-list", "--stdin");
        commits = lesCommits.Length;
        foreach (var sha in lesCommits)
        {
            var (_, octets) = d.Objet(sha) ?? throw new Refus("un commit de l'envoi n'est pas ici");
            Message(new Lieu(DesCommits, sha), octets);
        }
        // Commit par commit, contre chaque parent : `rev-list --objects` ne dirait qu'un nom par contenu.
        var fichiers = new HashSet<(string Sha, string Chemin)>();
        var morceaux = d.Morceaux(string.Concat(lesCommits.Select(s => s + "\n")),
            "diff-tree", "--stdin", "--no-commit-id", "-r", "-m", "--root", "--no-renames", "--raw", "--no-abbrev", "-z");
        for (int i = 0; i + 1 < morceaux.Length; i += 2)
        {
            var mots = morceaux[i].Split(' ');
            if (mots.Length != 5) throw new Refus("git diff-tree : réponse inconnue");
            // 160000 : un sous-module, dont le contenu ne part pas.
            fichiers.Add((mots[1] is "000000" or "160000" ? null : mots[3], morceaux[i + 1]));
        }
        // Ce qu'aucun commit n'explique : une étiquette posée sur un fichier, par exemple.
        var connus = fichiers.Select(f => f.Sha).Concat(lesCommits).ToHashSet();
        foreach (var ligne in d.Lignes(portee, "rev-list", "--objects", "--stdin"))
        {
            var mots = ligne.Split(' ', 2);
            if (!connus.Contains(mots[0]) && d.Objet(mots[0]) is ("blob", _)) fichiers.Add((mots[0], mots.Length > 1 ? mots[1] : "(sans nom)"));
        }
        Fichiers(d, fichiers);
    }

    void Reference(string nom) => fouille.Nom(new Lieu(DesReferences, null, "!" + nom), nom);

    void Etiquette(Depot d, string sha)
    {
        while (d.Objet(sha) is ("tag", var octets))
        {
            Message(new Lieu(DesEtiquettes, sha), octets);
            sha = Encoding.ASCII.GetString(octets, "object ".Length, sha.Length);
        }
    }

    static readonly Regex auteur = new(@"^(?:author|committer|tagger) ([^\n]*>) ", RegexOptions.Multiline);

    void Message(Lieu lieu, byte[] octets)
    {
        var texte = Encoding.UTF8.GetString(octets);
        int corps = texte.IndexOf("\n\n", StringComparison.Ordinal);
        var auteurs = auteur.Matches(corps < 0 ? texte : texte[..(corps + 1)]).Select(m => m.Groups[1].Value);
        if (auteurs.Any(a => !motifs.EstAuteur(a))) fouille.Refuses.Add((lieu, "son auteur n'est pas celui que permis.txt donne aux commits"));
        fouille.Contenu(lieu, octets);
    }

    void Fichiers(Depot d, HashSet<(string Sha, string Chemin)> fichiers)
    {
        foreach (var (sha, chemin) in fichiers) fouille.Nom(new Lieu(chemin, sha), chemin);
        IEnumerable<(Lieu Lieu, byte[] Octets)> Lus()
        {
            foreach (var (sha, chemin) in fichiers.Where(f => f.Sha != null))
                yield return (new Lieu(chemin, sha), (d.Objet(sha) ?? throw new Refus("un fichier de l'envoi n'est pas ici")).Octets);
        }
        // Un seul lit git ; les autres fouillent, sans prendre d'avance.
        Parallel.ForEach(Partitioner.Create(Lus(), EnumerablePartitionerOptions.NoBuffering), lu => fouille.Contenu(lu.Lieu, lu.Octets));
    }

    // --- Ce qui s'en dit ---

    /// Le nom d'un lieu, où un morceau qui porte un motif ne dit que son rang.
    string Dire(Lieu lieu)
    {
        var dit = string.Concat(Regex.Split(lieu.Chemin + lieu.Dedans, "([/!])").Select(m => Masquer(m, lieu.Chemin)));
        bool masque = dit.Contains('‹');
        if (motifs.Partout(dit, lieu.Chemin).Count > 0) (dit, masque) = ("‹nom masqué›", true);
        dit = string.Concat(dit.Select(c => char.IsControl(c) ? '?' : c));
        if (lieu.Objet == null || !(masque || avecObjets)) return dit;
        return lieu.Chemin is DesCommits or DesEtiquettes ? $"{dit} {lieu.Objet[..8]}" : $"{dit} [{lieu.Objet[..8]}]";
    }

    string Masquer(string morceau, string chemin)
    {
        var trouves = motifs.Partout(morceau, chemin);
        if (trouves.Count == 0) return morceau;
        var fin = Path.GetExtension(morceau);
        return $"‹motif {trouves[0].Rang}›" + (motifs.Partout(fin, chemin).Count == 0 ? fin : "");
    }

    static string Combien(int n, string quoi) => $"{n} {quoi}{(n > 1 ? "s" : "")}";

    /// Dit tout, et rend 0 si rien ne retient l'envoi.
    public int Conclure(Action<string> dire)
    {
        if (fouille.Contenus == 0 && fouille.Refuses.IsEmpty)
        {
            if (!lesNomsSuffisent) throw new Refus("rien n'a été fouillé");
            if (fouille.Noms == 0)
            {
                dire("Rien ne part : là-bas est déjà à jour.");
                return 0;
            }
        }
        var fait = $"{Combien(fouille.Contenus, "contenu")}, {Combien(fouille.Noms, "nom")}, {Combien(commits, "commit")}, "
            + $"{fouille.Octets / 1e6:0.0} Mo, contre {Combien(motifs.Nombre, "motif")}, en {montre.Elapsed.TotalSeconds:0.0} s";

        IEnumerable<Touche> alertes = fouille.Touches;
        var refus = fouille.Refuses.AsEnumerable();
        if (expertise != null)
        {
            alertes = alertes.GroupBy(t => (t.Lieu.Chemin, t.Lieu.Objet, t.Rang))
                .Where(g => !expertise.Verifie(g, motifs, dire)).SelectMany(g => g);
            refus = refus.Where(r => !expertise.Reference(r.Lieu, r.Pourquoi, dire));
        }
        var touches = alertes.Select(t => (Ou: Dire(t.Lieu), t.Rang, t.Ligne, t.Comment, t.Lieu)).ToList();
        if (touches.Count > 0)
        {
            dire("Des motifs personnels, par le numéro de leur ligne dans la liste :");
            foreach (var groupe in touches.GroupBy(t => (t.Ou, t.Rang)).OrderBy(g => g.Key.Ou, StringComparer.Ordinal).ThenBy(g => g.Key.Rang))
            {
                var lignes = groupe.Select(t => t.Ligne).Where(l => l > 0).Distinct().Order().ToList();
                var ou = lignes.Count == 0 ? "" : $", ligne{(lignes.Count > 1 ? "s" : "")} {string.Join(", ", lignes.Take(12))}{(lignes.Count > 12 ? "…" : "")}";
                var comment = string.Concat(groupe.Select(t => t.Comment).Where(c => c != null).Distinct().Order().Select(c => ", " + c));
                dire($"  {groupe.Key.Ou} : motif {groupe.Key.Rang} ({motifs.Genre(groupe.Key.Rang)}), {groupe.Count()} fois{ou}{comment}");
            }
        }
        var refuses = refus.Select(r => $"  {Dire(r.Lieu)} : {r.Pourquoi}").Distinct().Order(StringComparer.Ordinal).ToList();
        if (motifs.ARemplir > 0) refuses.Add($"  la liste des motifs : {Combien(motifs.ARemplir, "ligne")} à remplir");
        if (refuses.Count > 0) dire("Ce qui ne peut pas partir ainsi :");
        refuses.ForEach(dire);
        var aRegarder = fouille.ARegarder.Select(r => $"  {r.Empreinte}  {(r.Ferme ? "fermé" : "vu   ")}  {Dire(r.Lieu)}  # {r.Pourquoi}").Distinct()
            .OrderBy(l => l[75..], StringComparer.Ordinal).ToList();
        if (aRegarder.Count > 0) dire("À regarder en entier, puis à inscrire telles quelles dans scripts/publiable/regardes.txt :");
        aRegarder.ForEach(dire);

        if (touches.Count + refuses.Count + aRegarder.Count == 0)
        {
            dire($"Rien de personnel : {fait}.");
            return 0;
        }
        if (touches.Count > 0) dire("Par genre :");
        foreach (var genre in touches.GroupBy(t => motifs.Genre(t.Rang)).OrderByDescending(g => g.Count()))
        {
            int fichiers = genre.Select(t => (t.Lieu.Chemin, t.Lieu.Chemin.StartsWith('(') ? t.Lieu.Objet : null)).Distinct().Count();
            dire($"  {genre.Key,-12} {genre.Count()} fois, {Combien(fichiers, "fichier")}");
        }
        dire($"Refusé : {Combien(touches.Count, "touche")}, {refuses.Count} à corriger, {aRegarder.Count} à regarder ; {fait}.");
        return 1;
    }
}
