# L'app de bureau de bout en bout, sur un vrai Windows (la CI : windows-2025,
# un bureau réel, sans micro). Le vrai dysflow-app.exe, construit avec la
# feature essai-micro : son micro lit un WAV (DYSFLOW_ESSAI_MICRO), tout le
# reste est le vrai (fenêtres, raccourci global, téléchargement du modèle,
# Parakeet, pilule, presse-papiers, Ctrl+V vers le Bloc-notes).
#
#   powershell -File scripts/bout-en-bout-windows.ps1 -App DOSSIER -Wav fr.wav -Out SORTIE
#
# Ce qui est vérifié, dans l'ordre :
#   0. (dans chaque dictée) la pilule sans le cadre de Windows 11 ;
#   1. le lancement : la fenêtre du lecteur s'ouvre, porte l'icône de Dysflow,
#      et aucune autre fenêtre (pas de pilule) ne s'ouvre avec elle ;
#   2. la roue : un vrai clic de souris sur le bouton « Réglages » (trouvé par
#      l'accessibilité de Windows) ouvre la fenêtre des réglages ;
#   3. la dictée sans modèle, lecteur ouvert derrière le Bloc-notes : Ctrl+Alt+D
#      ouvre la pilule, le modèle se télécharge, l'échantillon est dicté, le
#      second Ctrl+Alt+D colle le texte dans le Bloc-notes (WER borné), et le
#      presse-papiers d'avant revient ;
#   4. la même dictée, modèle chargé, lecteur fermé (l'app reste dans la zone
#      de notification) ;
#   5. Ctrl+Alt+S : le lecteur fermé revient, devant il se réduit, réduit il
#      revient ;
#   6. lire la sélection : une phrase sélectionnée dans le Bloc-notes,
#      Ctrl+Alt+Espace, le journal dit la source (UIA ou Ctrl+C), le lecteur
#      ouvre la phrase et le presse-papiers n'a pas bougé ;
#   7. sans sélection : Ctrl+Alt+Espace lit le presse-papiers.
# Chaque étape laisse une capture d'écran dans SORTIE ; le journal de l'app
# (%LOCALAPPDATA%\dysflow\dysflow-app.log) y est copié à la fin, réussie ou
# non. Un échec n'arrête pas les étapes suivantes : tous sont dits à la fin.
#
# Il envoie de vraies touches et de vrais clics, et écrit dans le profil :
# il ne tourne qu'en CI (CI=true).
param(
    [Parameter(Mandatory = $true)] [string] $App,
    [Parameter(Mandatory = $true)] [string] $Wav,
    [Parameter(Mandatory = $true)] [string] $Out,
    [double] $MaxWer = 0.2,
    [int] $DownloadMinutes = 20
)

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
if ($env:CI -ne 'true') {
    throw "Ce script envoie de vraies touches et écrit dans le profil : il ne tourne qu'en CI (CI=true)."
}

$Reference = 'Ne vous demandez pas ce que votre pays peut faire pour vous. Demandez-vous plutôt ce que vous pouvez faire pour lui.'
$Sentinel = 'presse-papiers-avant-la-dictee-' + [guid]::NewGuid().ToString('N')
$Exe = Join-Path $App 'dysflow-app.exe'
$Done = Join-Path $Out 'micro-fin.txt'
$Journal = Join-Path $env:LOCALAPPDATA 'dysflow\dysflow-app.log'
New-Item -ItemType Directory -Force -Path $Out | Out-Null

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class Native {
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr p);
    delegate bool EnumProc(IntPtr h, IntPtr p);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool attach);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, int dx, int dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll", EntryPoint = "GetClassLongPtrW")] public static extern IntPtr GetClassLongPtr(IntPtr h, int index);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, StringBuilder l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, string l);
    [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr h, uint msg, out int w, out int l);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);

    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int attribute, out int value, int size);

    // Le cadre de Windows 11 (bordure, coins, ombre) est-il dessiné ?
    // DWMWA_NCRENDERING_ENABLED (1).
    public static bool FrameDrawn(IntPtr h) {
        int on;
        return DwmGetWindowAttribute(h, 1, out on, 4) == 0 && on != 0;
    }

    // Le texte du Bloc-notes classique : son champ « Edit », par WM_GETTEXT.
    // null : pas de champ « Edit » (un autre Bloc-notes).
    public static string EditText(IntPtr window) {
        IntPtr edit = FindWindowEx(window, IntPtr.Zero, "Edit", null);
        if (edit == IntPtr.Zero) return null;
        int length = (int) SendMessage(edit, 0x000E, IntPtr.Zero, IntPtr.Zero);   // WM_GETTEXTLENGTH
        var text = new StringBuilder(length + 1);
        SendMessage(edit, 0x000D, (IntPtr) (length + 1), text);                    // WM_GETTEXT
        return text.ToString();
    }

    // Le champ « Edit » du Bloc-notes classique (IntPtr.Zero : aucun).
    public static IntPtr EditWindow(IntPtr window) {
        return FindWindowEx(window, IntPtr.Zero, "Edit", null);
    }

    // Remplace le texte du Bloc-notes classique, par WM_SETTEXT.
    public static bool SetEditText(IntPtr window, string text) {
        IntPtr edit = EditWindow(window);
        if (edit == IntPtr.Zero) return false;
        SendMessage(edit, 0x000C, IntPtr.Zero, text);                              // WM_SETTEXT
        return true;
    }

    // La sélection du Bloc-notes classique, début et fin, par EM_GETSEL.
    // { -1, -1 } : pas de champ « Edit ».
    public static int[] EditSelection(IntPtr window) {
        IntPtr edit = EditWindow(window);
        if (edit == IntPtr.Zero) return new int[] { -1, -1 };
        int start, end;
        SendMessage(edit, 0x00B0, out start, out end);                             // EM_GETSEL
        return new int[] { start, end };
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }

    public static IntPtr[] Windows(uint pid) {
        var found = new List<IntPtr>();
        EnumWindows((h, p) => {
            uint owner;
            GetWindowThreadProcessId(h, out owner);
            if (owner == pid) found.Add(h);
            return true;
        }, IntPtr.Zero);
        return found.ToArray();
    }

    public static string Title(IntPtr h) {
        var s = new StringBuilder(512);
        GetWindowText(h, s, s.Capacity);
        return s.ToString();
    }

    // Le premier plan malgré le verrou de Windows : un Alt simulé, puis la
    // file d'entrée du premier plan actuel partagée le temps de l'appel.
    public static bool Focus(IntPtr h) {
        ShowWindow(h, 9);
        keybd_event(0x12, 0, 0, UIntPtr.Zero);
        keybd_event(0x12, 0, 2, UIntPtr.Zero);
        uint dummy;
        uint fg = GetWindowThreadProcessId(GetForegroundWindow(), out dummy);
        uint me = GetCurrentThreadId();
        AttachThreadInput(me, fg, true);
        BringWindowToTop(h);
        bool ok = SetForegroundWindow(h);
        AttachThreadInput(me, fg, false);
        return ok;
    }

    public static void Keys(byte[] vks) {
        foreach (var vk in vks) { keybd_event(vk, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(30); }
        Array.Reverse(vks);
        foreach (var vk in vks) { keybd_event(vk, 0, 2, UIntPtr.Zero); System.Threading.Thread.Sleep(30); }
    }

    public static void Click(int x, int y) {
        SetCursorPos(x, y);
        System.Threading.Thread.Sleep(150);
        mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(60);
        mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);
    }
}
'@
# Les coordonnées de l'accessibilité et celles de la souris en pixels réels.
[Native]::SetProcessDPIAware() | Out-Null

$script:Failures = New-Object System.Collections.Generic.List[string]
$script:Shot = 0

function Say([string] $text) {
    Write-Host ("[{0:HH:mm:ss}] {1}" -f (Get-Date), $text)
}

function Check([string] $name, [bool] $ok, [string] $detail = '') {
    if ($ok) {
        Say "OK     $name $detail"
    } else {
        Say "ÉCHEC  $name $detail"
        $script:Failures.Add("$name $detail")
    }
}

function Shoot([string] $name) {
    $script:Shot++
    $bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bitmap = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bitmap.Size)
        $file = Join-Path $Out ('{0:D2}-{1}.png' -f $script:Shot, $name)
        $bitmap.Save($file, [System.Drawing.Imaging.ImageFormat]::Png)
    } catch {
        Say "capture $name impossible : $_"
    } finally {
        $graphics.Dispose()
        $bitmap.Dispose()
    }
}

function Wait-Until([scriptblock] $condition, [int] $seconds, [string] $what) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $deadline) {
        $value = & $condition
        if ($value) { return $value }
        Start-Sleep -Milliseconds 200
    }
    Say "attente dépassée ($seconds s) : $what"
    return $null
}

# Les fenêtres visibles et non vides d'un processus.
function Shown-Windows([int] $processId) {
    [Native]::Windows([uint32] $processId) | Where-Object {
        $r = New-Object Native+RECT
        [Native]::IsWindowVisible($_) -and [Native]::GetWindowRect($_, [ref] $r) -and
            ($r.Right - $r.Left) -gt 0 -and ($r.Bottom - $r.Top) -gt 0
    }
}

function Describe-Windows([int] $processId) {
    $lines = foreach ($h in (Shown-Windows $processId)) {
        $r = New-Object Native+RECT
        [Native]::GetWindowRect($h, [ref] $r) | Out-Null
        '« {0} » {1}x{2} à ({3},{4})' -f [Native]::Title($h), ($r.Right - $r.Left), ($r.Bottom - $r.Top), $r.Left, $r.Top
    }
    ($lines -join ' ; ')
}

function Press-Dictation {
    # Ctrl+Alt+D : le raccourci par défaut de la dictée.
    [Native]::Keys([byte[]] (0x11, 0x12, 0x44))
}

function Press-Read {
    # Ctrl+Alt+Espace : le raccourci par défaut de « Lire la sélection ».
    [Native]::Keys([byte[]] (0x11, 0x12, 0x20))
}

function Press-Reader {
    # Ctrl+Alt+S : le raccourci par défaut de « Afficher ou masquer le lecteur ».
    [Native]::Keys([byte[]] (0x11, 0x12, 0x53))
}

# Les lignes non vides du journal de l'app, lues sans gêner l'app qui y écrit.
function Journal-Lines {
    if (-not (Test-Path $Journal)) { return }
    $stream = [System.IO.File]::Open($Journal, 'Open', 'Read', 'ReadWrite, Delete')
    try {
        $content = (New-Object System.IO.StreamReader($stream, [System.Text.Encoding]::UTF8)).ReadToEnd()
    } finally {
        $stream.Dispose()
    }
    $content.Split([string[]] @("`r`n", "`n"), [System.StringSplitOptions]::RemoveEmptyEntries)
}

# Les lignes du journal écrites après les `$seen` premières, filtrées.
function Journal-Since([int] $seen, [string] $pattern) {
    @(Journal-Lines) | Select-Object -Skip $seen | Where-Object { $_ -match $pattern }
}

# Une fenêtre de l'app montre-t-elle `$needle` : son titre (le document
# ouvert), ou un élément de son accessibilité ? Dit où, ou $null.
function Reader-Shows([int] $processId, [string] $needle) {
    foreach ($h in @(Shown-Windows $processId)) {
        $title = [Native]::Title($h)
        if ($title.Contains($needle)) { return "titre « $title »" }
        try {
            $top = [System.Windows.Automation.AutomationElement]::FromHandle($h)
            $all = $top.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
            foreach ($element in $all) {
                $named = $element.Current.Name
                if ($named -and $named.Contains($needle)) { return "accessibilité « $named »" }
            }
        } catch {
            # Une fenêtre qui change pendant la lecture de l'arbre : au tour suivant.
        }
    }
    return $null
}

function Notepad-Element([IntPtr] $hwnd) {
    $root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
    foreach ($type in @([System.Windows.Automation.ControlType]::Document, [System.Windows.Automation.ControlType]::Edit)) {
        $cond = New-Object System.Windows.Automation.PropertyCondition ([System.Windows.Automation.AutomationElement]::ControlTypeProperty), $type
        $found = $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $cond)
        if ($found) { return $found }
    }
    return $null
}

function Notepad-Text([IntPtr] $hwnd) {
    $direct = [Native]::EditText($hwnd)
    if ($null -ne $direct) { return $direct }
    $element = Notepad-Element $hwnd
    if (-not $element) { return '' }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.TextPattern]::Pattern, [ref] $pattern)) {
        return $pattern.DocumentRange.GetText(-1)
    }
    if ($element.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref] $pattern)) {
        return $pattern.Current.Value
    }
    return ''
}

# Le taux d'erreur de mots, normalisé comme stt::wer et
# scripts/paquet-bout-en-bout.sh (casse, ponctuation, apostrophes).
function Words([string] $text) {
    $out = New-Object System.Collections.Generic.List[string]
    $word = ''
    foreach ($c in $text.ToLowerInvariant().ToCharArray()) {
        if ([char]::IsLetterOrDigit($c)) {
            $word += $c
        } elseif (($c -eq "'" -or $c -eq [char] 0x2019) -and $word) {
            $out.Add($word + "'"); $word = ''
        } elseif ($word) {
            $out.Add($word); $word = ''
        }
    }
    if ($word) { $out.Add($word) }
    , $out.ToArray()
}

function Wer([string] $reference, [string] $hypothesis) {
    $r = Words $reference
    $h = Words $hypothesis
    $row = @(0..$h.Count)
    for ($i = 0; $i -lt $r.Count; $i++) {
        $diagonal = $row[0]
        $row[0] = $i + 1
        for ($j = 0; $j -lt $h.Count; $j++) {
            $cost = if ($r[$i] -ceq $h[$j]) { 0 } else { 1 }
            $next = [Math]::Min([Math]::Min($row[$j + 1] + 1, $row[$j] + 1), $diagonal + $cost)
            $diagonal = $row[$j + 1]
            $row[$j + 1] = $next
        }
    }
    $row[$h.Count] / [Math]::Max($r.Count, 1)
}

# Une dictée dans le Bloc-notes : Ctrl+Alt+D, l'échantillon dit, Ctrl+Alt+D,
# puis le texte collé et le presse-papiers rendu.
function Dictate([string] $label, [int] $speakSeconds) {
    Remove-Item -Force -ErrorAction SilentlyContinue $Done
    Set-Clipboard -Value $Sentinel
    [Native]::Focus($notepadWindow) | Out-Null
    [Native]::Keys([byte[]] (0x11, 0x41))   # Ctrl+A
    [Native]::Keys([byte[]] (0x2E))         # Suppr
    Start-Sleep -Milliseconds 300
    Check "$label : le Bloc-notes a le clavier" ([Native]::GetForegroundWindow() -eq $notepadWindow)
    $before = @(Shown-Windows $dysflow.Id)
    Press-Dictation
    $pill = Wait-Until { @(Shown-Windows $dysflow.Id | Where-Object { $before -notcontains $_ }) | Select-Object -First 1 } 15 'la pilule'
    Shoot "$label-pilule"
    Check "$label : Ctrl+Alt+D ouvre la pilule" ($null -ne $pill) (Describe-Windows $dysflow.Id)
    Check "$label : la pilule ne prend pas le clavier" ([Native]::GetForegroundWindow() -eq $notepadWindow)
    if ($pill) {
        Check "$label : la pilule n'a pas le cadre de Windows" (-not [Native]::FrameDrawn($pill))
    }

    $started = Get-Date
    $nextShot = $started.AddSeconds(30)
    while (-not (Test-Path $Done)) {
        if ($dysflow.HasExited) { break }
        # La pilule partie avant la fin : la dictée a échoué, inutile d'attendre.
        if ($pill -and -not ((Shown-Windows $dysflow.Id) | Where-Object { $_ -eq $pill })) {
            Say "$label : la pilule est partie avant la fin de l'échantillon"
            break
        }
        if (((Get-Date) - $started).TotalSeconds -gt $speakSeconds) { break }
        if ((Get-Date) -gt $nextShot) {
            Shoot "$label-attente"
            $nextShot = (Get-Date).AddSeconds(60)
        }
        Start-Sleep -Milliseconds 250
    }
    $heard = Test-Path $Done
    Check "$label : le micro d'essai a tout dit" $heard ('en {0:N0} s' -f ((Get-Date) - $started).TotalSeconds)
    if (-not $heard) {
        Shoot "$label-jamais-dit"
        return
    }
    Start-Sleep -Milliseconds 1500
    Shoot "$label-ecoute"
    Check "$label : le Bloc-notes a encore le clavier" ([Native]::GetForegroundWindow() -eq $notepadWindow)
    Press-Dictation
    $text = Wait-Until { $t = Notepad-Text $notepadWindow; if ($t.Trim()) { $t } } 30 'le texte collé'
    Shoot "$label-colle"
    Check "$label : le texte arrive dans le Bloc-notes" ([bool] $text)
    if ($text) {
        $wer = Wer $Reference $text
        Say "$label : texte collé : $text"
        Check "$label : le texte est juste" ($wer -le $MaxWer) ('(WER {0:N3}, au plus {1})' -f $wer, $MaxWer)
    }
    Start-Sleep -Milliseconds 1500
    $clipboard = (Get-Clipboard -Raw)
    Check "$label : le presse-papiers d'avant revient" ($clipboard -eq $Sentinel) "(il contient : « $clipboard »)"
    $gone = Wait-Until { -not ((Shown-Windows $dysflow.Id) | Where-Object { $_ -eq $pill }) } 10 'la pilule qui part'
    Check "$label : la pilule part" ([bool] $gone)
}

$dysflow = $null
$notepad = $null
try {
    Say "Paquet : $Exe"
    Say "Modèle de dictée déjà là : $(Test-Path (Join-Path $env:LOCALAPPDATA 'dysflow\models\parakeet_tdt_v3\encoder.int8.onnx'))"
    $env:DYSFLOW_ESSAI_MICRO = (Resolve-Path $Wav).Path
    $env:DYSFLOW_ESSAI_MICRO_FIN = $Done
    $env:RUST_BACKTRACE = '1'

    $notepad = Start-Process notepad.exe -PassThru
    $notepadWindow = Wait-Until { $notepad.Refresh(); if ($notepad.MainWindowHandle -ne 0) { $notepad.MainWindowHandle } } 30 'le Bloc-notes'
    if (-not $notepadWindow) { throw 'Le Bloc-notes ne s''ouvre pas.' }

    # 1. Le lancement, comme un double clic : ni argument ni sortie d'erreur.
    $dysflow = Start-Process -FilePath $Exe -WorkingDirectory $App -PassThru
    $reader = Wait-Until { Shown-Windows $dysflow.Id | Select-Object -First 1 } 60 'la fenêtre du lecteur'
    Start-Sleep -Seconds 5
    Shoot 'lancement'
    Check 'lancement : la fenêtre du lecteur s''ouvre' ($null -ne $reader) (Describe-Windows $dysflow.Id)
    if (-not $reader) { throw 'Sans lecteur, la suite n''a pas de sens.' }
    $shown = @(Shown-Windows $dysflow.Id)
    Check 'lancement : une seule fenêtre, pas de pilule' ($shown.Count -eq 1) (Describe-Windows $dysflow.Id)
    $icon = [Native]::GetClassLongPtr($reader, -14)   # GCLP_HICON
    Check 'lancement : la fenêtre porte une icône' ($icon -ne [IntPtr]::Zero)

    # 2. La roue : un vrai clic au centre du bouton « Réglages ».
    [Native]::Focus($reader) | Out-Null
    Start-Sleep -Milliseconds 500
    $root = [System.Windows.Automation.AutomationElement]::FromHandle($reader)
    $gear = $null
    foreach ($name in @('Settings', 'Réglages')) {
        $cond = New-Object System.Windows.Automation.PropertyCondition ([System.Windows.Automation.AutomationElement]::NameProperty), $name
        $gear = $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $cond)
        if ($gear) { break }
    }
    Check 'réglages : l''accessibilité trouve la roue' ($null -ne $gear)
    if ($gear) {
        $rect = $gear.Current.BoundingRectangle
        Say ('roue à {0}' -f $rect)
        $before = @(Shown-Windows $dysflow.Id)
        [Native]::Click([int] ($rect.X + $rect.Width / 2), [int] ($rect.Y + $rect.Height / 2))
        $settings = Wait-Until { @(Shown-Windows $dysflow.Id | Where-Object { $before -notcontains $_ }) | Select-Object -First 1 } 10 'la fenêtre des réglages'
        Start-Sleep -Seconds 1
        Shoot 'reglages'
        Check 'réglages : le clic sur la roue ouvre les réglages' ($null -ne $settings) (Describe-Windows $dysflow.Id)
        if ($settings) {
            [Native]::PostMessage($settings, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null   # WM_CLOSE
            $closed = Wait-Until { -not ((Shown-Windows $dysflow.Id) | Where-Object { $_ -eq $settings }) } 10 'la fermeture des réglages'
            Check 'réglages : la fenêtre se ferme' ([bool] $closed)
        }
    }

    # 3. La dictée sans modèle, lecteur ouvert derrière le Bloc-notes.
    Dictate 'dictee-1' ($DownloadMinutes * 60)

    # 4. La même, modèle chargé, lecteur fermé.
    [Native]::PostMessage($reader, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
    Start-Sleep -Seconds 3
    Check 'lecteur fermé : l''app reste ouverte' (-not $dysflow.HasExited) (Describe-Windows $dysflow.Id)
    if (-not $dysflow.HasExited) {
        Dictate 'dictee-2' 120
    }

    # 5. Ctrl+Alt+S : le lecteur fermé revient ; devant, il se réduit ;
    # réduit, il revient.
    if (-not $dysflow.HasExited) {
        $before = @(Shown-Windows $dysflow.Id)
        Press-Reader
        $reader = Wait-Until { @(Shown-Windows $dysflow.Id | Where-Object { $before -notcontains $_ }) | Select-Object -First 1 } 15 'le lecteur rouvert'
        Start-Sleep -Seconds 1
        Shoot 'lecteur-affiche'
        Check 'Ctrl+Alt+S : le lecteur fermé revient' ($null -ne $reader) (Describe-Windows $dysflow.Id)
        if ($reader) {
            $front = Wait-Until { [Native]::GetForegroundWindow() -eq $reader } 5 'le lecteur devant'
            Check 'Ctrl+Alt+S : le lecteur revient devant' ([bool] $front)
            if (-not $front) {
                # La suite veut le lecteur devant : il y est mis à la main.
                [Native]::Focus($reader) | Out-Null
                Start-Sleep -Milliseconds 500
            }
            Press-Reader
            $iconic = Wait-Until { [Native]::IsIconic($reader) } 5 'le lecteur réduit'
            Start-Sleep -Milliseconds 500
            Shoot 'lecteur-reduit'
            Check 'Ctrl+Alt+S : devant, le lecteur se réduit' ([bool] $iconic)
            Press-Reader
            $back = Wait-Until { [Native]::IsWindowVisible($reader) -and -not [Native]::IsIconic($reader) } 5 'le lecteur rendu'
            Start-Sleep -Milliseconds 500
            Shoot 'lecteur-rendu'
            Check 'Ctrl+Alt+S : réduit, le lecteur revient' ([bool] $back) (Describe-Windows $dysflow.Id)
        }
    }

    # 6. Lire la sélection : une phrase sélectionnée dans le Bloc-notes, le
    # presse-papiers d'avant qui ne bouge pas.
    $phrase = 'Bonjour, ceci est un essai de lecture.'
    if (-not $dysflow.HasExited) {
        Check 'lire la sélection : le Bloc-notes reçoit la phrase' ([Native]::SetEditText($notepadWindow, $phrase))
        Set-Clipboard -Value $Sentinel
        [Native]::Focus($notepadWindow) | Out-Null
        [Native]::Keys([byte[]] (0x11, 0x41))   # Ctrl+A
        Start-Sleep -Milliseconds 300
        Check 'lire la sélection : le Bloc-notes a le clavier' ([Native]::GetForegroundWindow() -eq $notepadWindow)
        $selection = [Native]::EditSelection($notepadWindow)
        Check 'lire la sélection : toute la phrase est sélectionnée' ($selection[0] -eq 0 -and $selection[1] -eq $phrase.Length) ('(sélection {0}-{1})' -f $selection[0], $selection[1])
        $seen = @(Journal-Lines).Count
        Press-Read
        $line = Wait-Until { Journal-Since $seen 'lire : (UIA|Ctrl\+C) : texte' | Select-Object -First 1 } 10 'la sélection lue, au journal'
        foreach ($logged in @(Journal-Since $seen 'lire :')) { Say "journal : $logged" }
        Check 'lire la sélection : le journal dit la sélection lue' ([bool] $line) "($line)"
        if ($line) {
            Check 'lire la sélection : toute la phrase est lue' ($line -match "texte, $($phrase.Length) caract")
        }
        $where = Wait-Until { Reader-Shows $dysflow.Id 'Bonjour' } 10 'la phrase dans le lecteur'
        Shoot 'lire-selection'
        Check 'lire la sélection : le lecteur ouvre la phrase' ([bool] $where) "($where)"
        Start-Sleep -Milliseconds 1500
        $clipboard = (Get-Clipboard -Raw)
        Check 'lire la sélection : le presse-papiers n''a pas bougé' ($clipboard -eq $Sentinel) "(il contient : « $clipboard »)"
    }

    # 7. Sans sélection : un clic à la fin du texte, puis Ctrl+Alt+Espace lit
    # le presse-papiers.
    if (-not $dysflow.HasExited) {
        $clipText = 'Texte du presse-papiers.'
        Set-Clipboard -Value $clipText
        [Native]::Focus($notepadWindow) | Out-Null
        Start-Sleep -Milliseconds 300
        $edit = [Native]::EditWindow($notepadWindow)
        $box = New-Object Native+RECT
        $placed = ($edit -ne [IntPtr]::Zero) -and [Native]::GetWindowRect($edit, [ref] $box)
        Check 'sans sélection : le Bloc-notes a un champ de texte' $placed
        if ($placed) {
            # Au milieu du champ, sous la seule ligne du texte (loin de la
            # barre de défilement) : le curseur va à sa fin.
            [Native]::Click([int] (($box.Left + $box.Right) / 2), [int] (($box.Top + $box.Bottom) / 2))
            Start-Sleep -Milliseconds 300
        }
        Check 'sans sélection : le Bloc-notes a le clavier' ([Native]::GetForegroundWindow() -eq $notepadWindow)
        $selection = [Native]::EditSelection($notepadWindow)
        Check 'sans sélection : le curseur est à la fin, rien de sélectionné' ($selection[0] -eq $phrase.Length -and $selection[1] -eq $phrase.Length) ('(sélection {0}-{1})' -f $selection[0], $selection[1])
        $seen = @(Journal-Lines).Count
        Press-Read
        $where = Wait-Until { Reader-Shows $dysflow.Id 'Texte du presse-papiers' } 10 'le presse-papiers dans le lecteur'
        foreach ($logged in @(Journal-Since $seen 'lire :')) { Say "journal : $logged" }
        Shoot 'lire-presse-papiers'
        Check 'sans sélection : le lecteur lit le presse-papiers' ([bool] $where) "($where)"
    }

    # Avant la mesure au repos, la lecture s'arrête : devant, Ctrl+Alt+S met
    # le lecteur en pause et le réduit.
    if ($reader -and -not $dysflow.HasExited) {
        if ([Native]::GetForegroundWindow() -eq $reader) {
            Press-Reader
            $iconic = Wait-Until { [Native]::IsIconic($reader) } 5 'le lecteur réduit'
            Check 'Ctrl+Alt+S : le lecteur qui lit se réduit' ([bool] $iconic)
        } else {
            Say 'le lecteur n''est pas devant : pas de Ctrl+Alt+S avant la mesure au repos'
        }
    }

    # Au repos : le processeur de l'app sur 10 s (une boucle se verrait ici).
    if (-not $dysflow.HasExited) {
        # Seconde par seconde, sur 30 s : un calcul qui finit décroît, une
        # boucle reste plate. La vérification porte sur les 10 premières.
        $seenIdle = @(Journal-Lines).Count
        $dysflow.Refresh()
        $cpu = $dysflow.TotalProcessorTime
        $threads = @{}
        foreach ($t in $dysflow.Threads) { $threads[$t.Id] = $t.TotalProcessorTime.TotalMilliseconds }
        $series = New-Object System.Collections.Generic.List[string]
        $last = $cpu
        $spent = $null
        for ($second = 1; $second -le 30; $second++) {
            Start-Sleep -Seconds 1
            $dysflow.Refresh()
            $now = $dysflow.TotalProcessorTime
            $series.Add(('{0:N0}' -f ($now - $last).TotalMilliseconds))
            $last = $now
            if ($second -eq 10) { $spent = ($now - $cpu).TotalMilliseconds }
        }
        Say ('au repos : ms de processeur par seconde : {0}' -f ($series -join ' '))
        $busy = foreach ($t in $dysflow.Threads) {
            $before = if ($threads.ContainsKey($t.Id)) { $threads[$t.Id] } else { 0 }
            [pscustomobject]@{ Id = $t.Id; Ms = $t.TotalProcessorTime.TotalMilliseconds - $before; State = $t.ThreadState; Start = ('0x{0:X}' -f [int64]$t.StartAddress) }
        }
        foreach ($t in ($busy | Sort-Object Ms -Descending | Select-Object -First 5)) {
            Say ('au repos : fil {0} : {1:N0} ms en 30 s ({2}, départ {3})' -f $t.Id, $t.Ms, $t.State, $t.Start)
        }
        foreach ($logged in @(Journal-Since $seenIdle '.')) { Say "journal au repos : $logged" }
        Check 'au repos : l''app ne travaille pas' ($spent -lt 1000) ('({0:N0} ms de processeur en 10 s)' -f $spent)
    }
} catch {
    Say "Arrêt : $_"
    $script:Failures.Add("arrêt du script : $_")
} finally {
    Shoot 'fin'
    if ($dysflow -and -not $dysflow.HasExited) {
        Stop-Process -Id $dysflow.Id -Force -ErrorAction SilentlyContinue
    } elseif ($dysflow) {
        Say "L'app est sortie, code $($dysflow.ExitCode)"
    }
    if ($notepad -and -not $notepad.HasExited) {
        Stop-Process -Id $notepad.Id -Force -ErrorAction SilentlyContinue
    }
    if (Test-Path $Journal) {
        Copy-Item $Journal (Join-Path $Out 'dysflow-app.log')
        Say '--- journal de l''app ---'
        Get-Content -Encoding UTF8 $Journal | ForEach-Object { Write-Host $_ }
    } else {
        Say "Aucun journal à $Journal"
        $script:Failures.Add('journal : absent')
    }
}

if ($script:Failures.Count -gt 0) {
    Say "$($script:Failures.Count) échec(s) :"
    $script:Failures | ForEach-Object { Say "  - $_" }
    exit 1
}
Say 'Bout en bout Windows : tout passe.'
