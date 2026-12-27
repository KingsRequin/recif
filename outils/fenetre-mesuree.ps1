# Fenêtres de l’application, pour les mesures du repos et les essais de mise à jour.
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class FenetreMesuree {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int G, H, D, B; }
    delegate bool Vue(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(Vue vue, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder nom, int n);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr contexte);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr dc, uint options);

    // Les fenêtres visibles de ce processus, sauf celle, transparente, où winit reçoit ses messages.
    public static IntPtr[] Visibles(uint pid) {
        var trouvees = new List<IntPtr>();
        EnumWindows((h, l) => {
            GetWindowThreadProcessId(h, out uint sien);
            if (sien != pid || !IsWindowVisible(h)) return true;
            var nom = new StringBuilder(64);
            GetClassName(h, nom, nom.Capacity);
            if (nom.ToString() != "Winit Thread Event Target") trouvees.Add(h);
            return true;
        }, IntPtr.Zero);
        return trouvees.ToArray();
    }
    public static bool AuPremierPlan(uint pid) {
        GetWindowThreadProcessId(GetForegroundWindow(), out uint sien);
        return sien == pid;
    }

    // Par écran, version 2 : PowerShell seul verrait des pixels virtuels.
    static T EnPixelsPhysiques<T>(Func<T> lire) {
        var avant = SetThreadDpiAwarenessContext(new IntPtr(-4));
        try { return lire(); } finally { SetThreadDpiAwarenessContext(avant); }
    }
    public static RECT Rectangle(IntPtr h) {
        return EnPixelsPhysiques(() => { GetWindowRect(h, out RECT r); return r; });
    }
    public static bool Dessiner(IntPtr h, IntPtr dc) {
        return EnPixelsPhysiques(() => PrintWindow(h, dc, 2));
    }
}
'@
