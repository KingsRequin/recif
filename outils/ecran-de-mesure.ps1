# La zone utile de l'écran où montrer une fenêtre d'essai, en pixels physiques : ce qu'attendent `--place` de cette
# fenêtre et les scripts de mesure. PowerShell seul la lirait en pixels virtuels, faux dès que les écrans n'ont pas la
# même échelle. N'ouvre rien.
#
#   .\outils\ecran-de-mesure.ps1                        le plus à gauche
#   .\outils\ecran-de-mesure.ps1 -Ecran '\\.\DISPLAY2'   celui de ce nom
#
# Rend le nom de l'écran, sa place (`x,y,largeur,hauteur`) et s'il est le principal.
param([string]$Ecran)

$ErrorActionPreference = 'Stop'
if (-not ('EcransPhysiques' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

public class EcranPhysique {
    public string Ecran;
    public string Place;
    public bool Principal;
    internal double Centre;
}

public static class EcransPhysiques {
    [StructLayout(LayoutKind.Sequential)] struct RECT { public int G, H, D, B; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct INFO {
        public int Taille; public RECT Entier; public RECT Utile; public uint Options;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Nom;
    }
    delegate bool Vue(IntPtr ecran, IntPtr dc, IntPtr r, IntPtr l);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr contexte);
    [DllImport("user32.dll")] static extern bool EnumDisplayMonitors(IntPtr dc, IntPtr r, Vue vue, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool GetMonitorInfo(IntPtr ecran, ref INFO info);

    // Le plus à gauche d'abord, par son centre : un écran plus large, au-dessus, peut commencer avant lui.
    public static List<EcranPhysique> Tous() {
        var ecrans = new List<EcranPhysique>();
        // Par écran, version 2 : sans lui, Windows rend des pixels virtuels.
        var avant = SetThreadDpiAwarenessContext(new IntPtr(-4));
        if (avant == IntPtr.Zero) throw new InvalidOperationException("Pixels physiques refusés par Windows");
        try {
            EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, (ecran, dc, r, l) => {
                var i = new INFO { Taille = Marshal.SizeOf<INFO>() };
                if (GetMonitorInfo(ecran, ref i)) ecrans.Add(new EcranPhysique {
                    Ecran = i.Nom,
                    Place = $"{i.Utile.G},{i.Utile.H},{i.Utile.D - i.Utile.G},{i.Utile.B - i.Utile.H}",
                    Principal = (i.Options & 1) != 0,
                    Centre = (i.Entier.G + (double)i.Entier.D) / 2,
                });
                return true;
            }, IntPtr.Zero);
        } finally { SetThreadDpiAwarenessContext(avant); }
        if (ecrans.Count == 0) throw new InvalidOperationException("Aucun écran");
        ecrans.Sort((a, b) => a.Centre.CompareTo(b.Centre));
        return ecrans;
    }
}
'@
}
$tous = [EcransPhysiques]::Tous()
if (-not $Ecran) { return $tous[0] }
$voulu = $tous.Where({ $_.Ecran -eq $Ecran }, 'First')
if (-not $voulu) { throw "$Ecran : pas d'écran de ce nom (il y a $($tous.Ecran -join ', '))" }
$voulu[0]
