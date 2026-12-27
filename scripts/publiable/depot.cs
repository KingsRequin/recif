// Un dépôt git, lu par publiable.ps1 sans rien y écrire.
using System;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Threading.Tasks;

namespace Recif.Publiable;

sealed class Depot(string racine, bool crochet) : IDisposable
{
    Process lecteur;

    ProcessStartInfo Depart(string[] arguments)
    {
        var depart = new ProcessStartInfo("git")
        {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true,
        };
        foreach (var a in (string[])["-C", racine, .. arguments]) depart.ArgumentList.Add(a);
        // Un crochet reçoit de git son dépôt ; ailleurs, ces variables en viseraient un autre.
        if (!crochet) foreach (var v in (string[])["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"]) depart.Environment.Remove(v);
        depart.Environment["GIT_NO_REPLACE_OBJECTS"] = "1";
        depart.Environment["GIT_TERMINAL_PROMPT"] = "0";
        return depart;
    }

    static Process Lancer(ProcessStartInfo depart)
    {
        var git = Process.Start(depart);
        git.ErrorDataReceived += (_, _) => { };
        git.BeginErrorReadLine();
        return git;
    }

    /// Ce que dit cette commande, ou rien si elle échoue.
    public byte[] Essayer(string entree, params string[] arguments)
    {
        using var git = Lancer(Depart(arguments));
        var ecrire = Task.Run(() => { git.StandardInput.Write(entree); git.StandardInput.Close(); });
        var sortie = new MemoryStream();
        var lire = git.StandardOutput.BaseStream.CopyToAsync(sortie);
        // Tout est local, sauf `ls-remote`, qu'un réseau muet retiendrait.
        if (!lire.Wait(TimeSpan.FromMinutes(1))) { git.Kill(true); return null; }
        git.WaitForExit();
        try { ecrire.Wait(); } catch (AggregateException) { return null; }
        return git.ExitCode == 0 ? sortie.ToArray() : null;
    }

    string[] Decouper(char fin, string entree, string[] arguments)
    {
        var dit = Essayer(entree, arguments) ?? throw new Refus($"git {arguments[0]} a échoué : est-ce un dépôt git, avec un commit ?");
        return Encoding.UTF8.GetString(dit).Split(fin, StringSplitOptions.RemoveEmptyEntries);
    }

    public string[] Lignes(string entree, params string[] arguments) => Decouper('\n', entree, arguments);

    /// De même, pour une commande qui prend `-z`.
    public string[] Morceaux(string entree, params string[] arguments) => Decouper('\0', entree, arguments);

    /// Le genre et le contenu d'un objet ; rien s'il n'est pas ici.
    public (string Genre, byte[] Octets)? Objet(string sha)
    {
        lecteur ??= Lancer(Depart(["cat-file", "--batch"]));
        lecteur.StandardInput.Write(sha + "\n");
        lecteur.StandardInput.Flush();
        var flux = lecteur.StandardOutput.BaseStream;
        var entete = new StringBuilder();
        for (int o; (o = flux.ReadByte()) != '\n';) entete.Append(o < 0 ? throw new Refus("git cat-file s'est arrêté") : (char)o);
        var mots = entete.ToString().Split(' ');
        if (mots.Length != 3) return mots[^1] == "missing" ? null : throw new Refus("git cat-file : réponse inconnue");
        var octets = new byte[long.Parse(mots[2])];
        flux.ReadExactly(octets);
        flux.ReadByte();
        return (mots[1], octets);
    }

    public void Dispose()
    {
        if (lecteur == null) return;
        lecteur.StandardInput.Close();
        lecteur.WaitForExit();
        lecteur.Dispose();
    }
}
