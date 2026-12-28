// Réservé aux dossiers de distribution. Une ligne privée par alerte expliquée après contrôle indépendant :
// SHA256 du fichier livré, rang du motif, nombre exact, chemin relatif  # justification
// Le rang zéro désigne une référence de test GPS dans une archive de sources, chemin intérieur compris.
using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Recif.Publiable;

sealed class ExpertiseDistribution
{
    readonly HashSet<string> controles = new(StringComparer.Ordinal);
    readonly ConcurrentDictionary<string, Genre> conteneurs = new();

    public Lieu Identifier(Lieu lieu, byte[] octets)
    {
        var empreinte = Convert.ToHexStringLower(System.Security.Cryptography.SHA256.HashData(octets));
        var type = Genres.De(octets);
        if (type == Genre.Zip || (type == Genre.Programme && Genres.Installeur(octets)))
            conteneurs.TryAdd(empreinte, type);
        return lieu with { Objet = empreinte };
    }

    public ExpertiseDistribution(string chemin)
    {
        foreach (var ligne in File.ReadLines(chemin))
        {
            if (string.IsNullOrWhiteSpace(ligne) || ligne.StartsWith('#')) continue;
            var champs = ligne.Split("  # ", 2);
            if (champs.Length != 2 || string.IsNullOrWhiteSpace(champs[1])
                || !Regex.IsMatch(champs[0], @"^[a-f0-9]{64} [0-9]+ [1-9][0-9]* .+$"))
                throw new Refus("expertise de distribution mal écrite");
            controles.Add(champs[0]);
        }
    }

    public bool Verifie(IEnumerable<Touche> groupe, Motifs motifs, Action<string> dire)
    {
        var (lieu, rang, _, _) = groupe.First();
        if (lieu.Objet == null || groupe.Any(t => t.Comment == "dans le nom")) return false;
        var genre = motifs.Genre(rang);
        bool sources = lieu.Chemin.EndsWith(".tar", StringComparison.OrdinalIgnoreCase);
        bool permis = genre switch
        {
            "pseudo" or "courriel" => true,
            "reseau" or "chemin" or "materiel" or "adresse" => sources,
            "telephone" => groupe.All(t => t.Comment?.Contains("en morceaux") == true),
            // Seulement après vérification du flux décomprimé. Une règle générale peut
            // reconnaître quelques octets du conteneur. Chaque entrée est encore contrôlée.
            "profil" or "projet" => motifs.EstRegle(rang)
                && conteneurs.TryGetValue(lieu.Objet, out var type)
                && type == (genre == "profil" ? Genre.Programme : Genre.Zip)
                && groupe.All(t => t.Lieu.Dedans.Length == 0 && t.Comment == null),
            _ => false
        };
        int nombre = groupe.Count();
        if (!permis || !controles.Contains($"{lieu.Objet} {rang} {nombre} {lieu.Chemin}")) return false;
        dire($"Expertise vérifiée : motif {rang}, {nombre} fois, empreinte {lieu.Objet[..12]}.");
        return true;
    }

    public bool Reference(Lieu lieu, string raison, Action<string> dire)
    {
        if (raison != Fouille.Situe || lieu.Objet == null || !lieu.Chemin.EndsWith(".tar")
            || !lieu.Dedans.Contains("/tests/ref/") || !controles.Contains($"{lieu.Objet} 0 1 {lieu.Entier}")) return false;
        dire($"Référence de test vérifiée dans les sources {lieu.Objet[..12]}.");
        return true;
    }
}
