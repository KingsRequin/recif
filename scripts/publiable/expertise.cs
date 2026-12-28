// Réservé aux dossiers de distribution. Une ligne privée par alerte expliquée après contrôle indépendant :
// SHA256 du fichier livré, rang du motif, nombre exact, chemin relatif  # justification
// Le rang zéro désigne une référence de test GPS dans une archive de sources, chemin intérieur compris.
using System;
using System.Buffers;
using System.Buffers.Binary;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

namespace Recif.Publiable;

sealed class ExpertiseDistribution
{
    readonly HashSet<string> controles = new(StringComparer.Ordinal);
    readonly ConcurrentDictionary<string, Genre> conteneurs = new();
    readonly ConcurrentDictionary<string, byte[]> installeurs = new();

    public Lieu Identifier(Lieu lieu, byte[] octets)
    {
        var empreinte = Convert.ToHexStringLower(System.Security.Cryptography.SHA256.HashData(octets));
        var type = Genres.De(octets);
        if (type == Genre.Zip || (type == Genre.Programme && Genres.Installeur(octets)))
            conteneurs.TryAdd(empreinte, type);
        if (type == Genre.Programme && Genres.Installeur(octets))
            installeurs.TryAdd(empreinte, octets);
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
                && (genre == "profil" ? type == Genre.Programme : type == Genre.Zip
                    || (installeurs.TryGetValue(lieu.Objet, out var exe)
                        && DansFluxInno(exe, motifs.Regle(rang), groupe.Count())))
                && groupe.All(t => t.Lieu.Dedans.Length == 0 && t.Comment == null),
            _ => false
        };
        int nombre = groupe.Count();
        if (!permis || !controles.Contains($"{lieu.Objet} {rang} {nombre} {lieu.Chemin}")) return false;
        dire($"Expertise vérifiée : motif {rang}, {nombre} fois, empreinte {lieu.Objet[..12]}.");
        return true;
    }

    // L'expertise privée, liée à l'empreinte, atteste la comparaison des fichiers
    // décomprimés. En plus, vérifier la position de chaque occurrence dans le flux
    // solide LZMA2. Ni l'en-tête, ni un bloc non comprimé, ni les métadonnées.
    static bool DansFluxInno(byte[] exe, Regex regle, int attendu)
    {
        int marque = exe.AsSpan().IndexOf("zlb\x1a"u8);
        if (marque < 0 || marque > exe.Length - 6 || exe[marque + 4] > 40) return false;
        int i = marque + 5;
        if (exe[i] < 0xe0) return false;
        // Même lecture que Fouille.Textes. Revenir aux bornes en octets, sans
        // conserver une table de positions aussi longue que l'installeur.
        int octet = 0, unite = 0;
        int Position(int index)
        {
            while (unite < index && octet < exe.Length)
            {
                if (Rune.DecodeFromUtf8(exe.AsSpan(octet), out var rune, out int lus) == OperationStatus.Done)
                {
                    octet += lus;
                    unite += rune.Utf16SequenceLength;
                }
                else { octet++; unite++; }
            }
            return unite == index ? octet : -1;
        }
        var trouve = regle.Match(Codages.Utf8Ou1252(exe));
        int nombre = 0;
        while (i < exe.Length)
        {
            byte controle = exe[i++];
            if (controle == 0)
                return exe.AsSpan(i).StartsWith("Inno Setup Setup Data"u8)
                    && !trouve.Success && nombre == attendu;
            bool comprime = controle >= 0x80;
            if (!comprime && controle > 2) return false;
            int entete = comprime ? (controle >= 0xc0 ? 5 : 4) : 2;
            if (i > exe.Length - entete) return false;
            int taille = 1 + BinaryPrimitives.ReadUInt16BigEndian(exe.AsSpan(i + (comprime ? 2 : 0)));
            i += entete;
            if (taille > exe.Length - i) return false;
            while (trouve.Success && Position(trouve.Index) < i + taille)
            {
                if (!comprime || Position(trouve.Index) < i || trouve.Length == 0) return false;
                int fin = Position(trouve.Index + trouve.Length);
                if (fin < 0 || fin > i + taille) return false;
                nombre++;
                trouve = trouve.NextMatch();
            }
            i += taille;
        }
        return false;
    }

    public bool Reference(Lieu lieu, string raison, Action<string> dire)
    {
        if (raison != Fouille.Situe || lieu.Objet == null || !lieu.Chemin.EndsWith(".tar")
            || !lieu.Dedans.Contains("/tests/ref/") || !controles.Contains($"{lieu.Objet} 0 1 {lieu.Entier}")) return false;
        dire($"Référence de test vérifiée dans les sources {lieu.Objet[..12]}.");
        return true;
    }
}
