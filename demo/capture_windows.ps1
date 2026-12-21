# Drives the real Nolux.exe on Windows 11 and captures cropped PNG frames + manifest.json
# for each demo scene. Run inside interactive Session 1.
param(
    [string]$OutRoot = "C:\NoluxDemo\raw",
    [string]$NoluxExe = "C:\NoluxDemo\Nolux.exe",
    [string]$Scene = "all"
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms

if (-not ("DemoDriver" -as [type])) {
    Add-Type -ReferencedAssemblies System.Drawing @"
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;

public class DemoDriver {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }
    public delegate bool EnumProc(IntPtr hWnd, IntPtr lp);
    [DllImport("kernel32.dll")] public static extern IntPtr GetConsoleWindow();
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lp);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder sb, int max);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr hWnd, StringBuilder sb, int max);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT r);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, UIntPtr e);
    [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);

    public static void HideBackgroundNoise() {
        var con = GetConsoleWindow();
        if (con != IntPtr.Zero) ShowWindow(con, 0);
        EnumWindows((h, lp) => {
            if (!IsWindowVisible(h)) return true;
            var cls = new StringBuilder(128);
            GetClassName(h, cls, 128);
            var c = cls.ToString();
            if (c == "ConsoleWindowClass" || c == "CASCADIA_HOSTING_WINDOW_CLASS" || c == "PseudoConsoleWindow") {
                ShowWindow(h, 0);
            }
            return true;
        }, IntPtr.Zero);
    }

    public static void SetTaskbarVisible(bool visible) {
        var tray = FindWindow("Shell_TrayWnd", null);
        if (tray != IntPtr.Zero) ShowWindow(tray, visible ? 5 : 0);
    }

    public static void WakeMouseMove() {
        mouse_event(0x0001, 24, 12, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(140);
        mouse_event(0x0001, 24, 12, 0, UIntPtr.Zero);
    }

    public static IntPtr FindDashboard(uint[] pids, out RECT rect) {
        IntPtr found = IntPtr.Zero;
        RECT r = new RECT();
        EnumWindows((h, lp) => {
            uint pid; GetWindowThreadProcessId(h, out pid);
            if (Array.IndexOf(pids, pid) >= 0 && IsWindowVisible(h)) {
                var sb = new StringBuilder(256); GetWindowText(h, sb, 256);
                var t = sb.ToString();
                if (t.Length > 0 && !t.Contains("Blackout")) {
                    GetWindowRect(h, out r);
                    if (r.Right - r.Left > 400) { found = h; return false; }
                }
            }
            return true;
        }, IntPtr.Zero);
        rect = r;
        return found;
    }

    public static bool IsBlackoutVisible(uint[] pids) {
        bool vis = false;
        EnumWindows((h, lp) => {
            uint pid; GetWindowThreadProcessId(h, out pid);
            if (Array.IndexOf(pids, pid) >= 0 && IsWindowVisible(h)) {
                var sb = new StringBuilder(128); GetClassName(h, sb, 128);
                if (sb.ToString() == "Nolux.Blackout.Surface") { vis = true; return false; }
            }
            return true;
        }, IntPtr.Zero);
        return vis;
    }

    public static void CaptureCrop(int x, int y, int w, int h, string path, bool forceBlack) {
        using (var bmp = new Bitmap(w, h, PixelFormat.Format24bppRgb)) {
            using (var g = Graphics.FromImage(bmp)) {
                if (forceBlack) {
                    g.Clear(Color.Black);
                } else {
                    g.CopyFromScreen(x, y, 0, 0, new Size(w, h), CopyPixelOperation.SourceCopy);
                }
            }
            bmp.Save(path, ImageFormat.Png);
        }
    }

    public static void ClickLeft() {
        mouse_event(2, 0, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(55);
        mouse_event(4, 0, 0, 0, UIntPtr.Zero);
    }

    public static void SendCtrlA() {
        keybd_event(0x11, 0, 0, UIntPtr.Zero);
        keybd_event(0x41, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(30);
        keybd_event(0x41, 0, 2, UIntPtr.Zero);
        keybd_event(0x11, 0, 2, UIntPtr.Zero);
    }

    public static void SendVk(byte vk) {
        keybd_event(vk, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(30);
        keybd_event(vk, 0, 2, UIntPtr.Zero);
    }
}
"@
}

if ($Scene -eq "none") {
    Write-Output "SYNTAX_OK"
    exit 0
}

function Get-NoluxPids {
    @(Get-Process Nolux -ErrorAction SilentlyContinue | ForEach-Object { [uint32]$_.Id })
}

function Wait-Dashboard([int]$TimeoutSec = 18) {
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    while ((Get-Date) -lt $deadline) {
        $pids = Get-NoluxPids
        if ($pids.Count -gt 0) {
            $r = New-Object DemoDriver+RECT
            $h = [DemoDriver]::FindDashboard($pids, [ref]$r)
            if ($h -ne [IntPtr]::Zero) {
                [DemoDriver]::SetForegroundWindow($h) | Out-Null
                Start-Sleep -Milliseconds 350
                [DemoDriver]::FindDashboard($pids, [ref]$r) | Out-Null
                return @{ Hwnd = $h; Rect = $r }
            }
        }
        Start-Sleep -Milliseconds 200
    }
    throw "Nolux dashboard window did not appear"
}

function New-Recorder([string]$name, $winRect, [int]$cropX, [int]$cropY, [int]$cropW, [int]$cropH) {
    $dir = Join-Path $OutRoot $name
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
    New-Item -ItemType Directory -Force $dir | Out-Null
    [DemoDriver]::SetCursorPos(1265, 12) | Out-Null
    Start-Sleep -Milliseconds 650
    return @{
        Name       = $name
        Dir        = $dir
        CropX      = $cropX
        CropY      = $cropY
        CropW      = $cropW
        CropH      = $cropH
        WinX       = $winRect.Left
        WinY       = $winRect.Top
        CurX       = [double]($winRect.Left + 410)
        CurY       = [double]($winRect.Top + 310)
        ShowCursor = $false
        Caption    = ""
        Frames     = (New-Object System.Collections.ArrayList)
    }
}

function Capture-Frame($rec, [int]$ms, [bool]$forceBlack) {
    $idx = $rec.Frames.Count
    $fname = ("{0:D4}.png" -f $idx)
    $fpath = Join-Path $rec.Dir $fname
    [DemoDriver]::CaptureCrop($rec.CropX, $rec.CropY, $rec.CropW, $rec.CropH, $fpath, $forceBlack)
    $null = $rec.Frames.Add(@{
        file    = $fname
        ms      = $ms
        x       = [math]::Round($rec.CurX - $rec.CropX, 1)
        y       = [math]::Round($rec.CurY - $rec.CropY, 1)
        cursor  = $rec.ShowCursor
        caption = $rec.Caption
    })
}

function Capture-Live($rec, [int]$ms) {
    $pids = Get-NoluxPids
    $isBlack = [DemoDriver]::IsBlackoutVisible($pids)
    Capture-Frame $rec $ms $isBlack
}

function Hold-Frames($rec, [int]$totalMs, [int]$stepMs) {
    $steps = [math]::Max(1, [int][math]::Round($totalMs / $stepMs))
    for ($i = 0; $i -lt $steps; $i++) {
        Capture-Live $rec $stepMs
        Start-Sleep -Milliseconds $stepMs
    }
}

function Move-Pointer($rec, [double]$rx, [double]$ry, [int]$durationMs) {
    $rec.ShowCursor = $true
    $sx = $rec.CurX
    $sy = $rec.CurY
    $tx = $rec.WinX + $rx
    $ty = $rec.WinY + $ry
    $stepMs = 50
    $steps = [math]::Max(1, [int][math]::Round($durationMs / $stepMs))
    for ($i = 1; $i -le $steps; $i++) {
        $u = $i / [double]$steps
        $t = 0.5 - [math]::Cos([math]::PI * $u) / 2.0
        $rec.CurX = $sx + ($tx - $sx) * $t
        $rec.CurY = $sy + ($ty - $sy) * $t
        [DemoDriver]::SetCursorPos([int]$rec.CurX, [int]$rec.CurY) | Out-Null
        Start-Sleep -Milliseconds 30
        Capture-Live $rec $stepMs
    }
}

function Click-At($rec, [double]$rx, [double]$ry, [int]$moveMs, [int]$afterMs) {
    Move-Pointer $rec $rx $ry $moveMs
    [DemoDriver]::ClickLeft()
    Start-Sleep -Milliseconds 80
    Hold-Frames $rec $afterMs 60
}

function Save-Manifest($rec) {
    $meta = @{
        name   = $rec.Name
        width  = $rec.CropW
        height = $rec.CropH
        frames = $rec.Frames
    }
    $json = $meta | ConvertTo-Json -Depth 4
    Set-Content -Path (Join-Path $rec.Dir "manifest.json") -Value $json -Encoding UTF8
}

$iniPath = Join-Path (Split-Path $NoluxExe) "nolux.ini"

function Cleanup-LockService {
    try {
        $svc = Get-Service -Name "NoluxService" -ErrorAction SilentlyContinue
        if ($svc) {
            if ($svc.Status -ne "Stopped") {
                Stop-Service -Name "NoluxService" -Force -ErrorAction SilentlyContinue
                Start-Sleep -Milliseconds 400
            }
            & sc.exe delete NoluxService 2>&1 | Out-Null
        }
    } catch {}
}

function Start-FreshNolux([string]$iniContent) {
    Get-Process Nolux -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 600
    [DemoDriver]::SetCursorPos(1265, 12) | Out-Null
    [DemoDriver]::HideBackgroundNoise()
    try { (New-Object -ComObject Shell.Application).MinimizeAll() } catch {}
    Start-Sleep -Milliseconds 250
    [DemoDriver]::SetTaskbarVisible($true)
    Set-Content -Path $iniPath -Value $iniContent -Encoding ASCII
    Start-Process -FilePath $NoluxExe
    $info = Wait-Dashboard 18
    [DemoDriver]::HideBackgroundNoise()
    [DemoDriver]::SetTaskbarVisible($false)
    Start-Sleep -Milliseconds 1200
    return $info
}

# Clean 968x792 crop on 1280x800 (taskbar hidden during capture -> 840x688 GIFs with
# generous wallpaper margins around both Standard and taller Admin windows)
$CROP_X = 156; $CROP_Y = 4; $CROP_W = 968; $CROP_H = 792

try {
    [DemoDriver]::HideBackgroundNoise()
    Cleanup-LockService

    if ($Scene -eq "all" -or $Scene -eq "std" -or $Scene -eq "eclipse-dial") {
        $info = Start-FreshNolux "timeout_seconds=180`r`npaused=0`r`nadmin_mode=0`r`nkeep_display_on_lock=1`r`nlanguage=en"
        $rec = New-Recorder "eclipse-dial" $info.Rect $CROP_X $CROP_Y $CROP_W $CROP_H

        $rec.Caption = "Live countdown with the Eclipse Dial"
        Hold-Frames $rec 1100 80

        $rec.Caption = "Hover Black out now to preview totality"
        Move-Pointer $rec 661 112 450
        Hold-Frames $rec 1100 65

        $rec.Caption = "Move away — the dial glides back"
        Move-Pointer $rec 420 112 400
        Hold-Frames $rec 750 65

        $rec.Caption = "Click Black out now for instant 0-nit HDR black"
        Move-Pointer $rec 661 112 350
        [DemoDriver]::ClickLeft()
        Start-Sleep -Milliseconds 220
        $rec.ShowCursor = $false
        $rec.Caption = "0-nit blackout active — any input wakes after 0.5 s"
        Hold-Frames $rec 1500 100

        # Wake with real synthetic mouse input after the 0.5 s wake grace period
        $woke = $false
        for ($attempt = 0; $attempt -lt 15; $attempt++) {
            [DemoDriver]::WakeMouseMove()
            if ($attempt -ge 3) { [DemoDriver]::SendVk(0x10) } # Shift fallback
            Start-Sleep -Milliseconds 160
            $pids = Get-NoluxPids
            if (-not [DemoDriver]::IsBlackoutVisible($pids)) {
                $woke = $true
                break
            }
        }
        if (-not $woke) { throw "Blackout did not wake on synthetic mouse/key input" }

        [DemoDriver]::SetCursorPos($info.Rect.Left + 440, $info.Rect.Top + 190) | Out-Null
        Start-Sleep -Milliseconds 220
        $rec.CurX = $info.Rect.Left + 440
        $rec.CurY = $info.Rect.Top + 190
        $rec.ShowCursor = $true
        $rec.Caption = "Instant wake — countdown resets automatically"
        Hold-Frames $rec 1250 85

        Save-Manifest $rec
    }

    if ($Scene -eq "all" -or $Scene -eq "std" -or $Scene -eq "timeout-controls") {
        $info = Start-FreshNolux "timeout_seconds=180`r`npaused=0`r`nadmin_mode=0`r`nkeep_display_on_lock=1`r`nlanguage=en"
        $rec = New-Recorder "timeout-controls" $info.Rect $CROP_X $CROP_Y $CROP_W $CROP_H

        $rec.Caption = "Switch idle thresholds with preset pills"
        Hold-Frames $rec 700 80
        Click-At $rec 472 421 400 550
        Click-At $rec 568 421 300 550

        $rec.Caption = "Or enter any custom threshold in seconds"
        Click-At $rec 700 420 350 220
        [DemoDriver]::SendCtrlA()
        Start-Sleep -Milliseconds 80
        Capture-Live $rec 120
        [DemoDriver]::SendVk(0x34) # '4'
        Start-Sleep -Milliseconds 110
        Capture-Live $rec 130
        [DemoDriver]::SendVk(0x35) # '5'
        Start-Sleep -Milliseconds 120
        Hold-Frames $rec 650 75

        $rec.Caption = "Press Enter or click Apply to activate"
        [DemoDriver]::SendVk(0x0D) # Enter
        Start-Sleep -Milliseconds 120
        Hold-Frames $rec 950 80

        $rec.Caption = "Pause or resume automatic blackout anytime"
        Click-At $rec 755 479 350 900
        Click-At $rec 755 479 180 900

        Save-Manifest $rec
    }

    if ($Scene -eq "all" -or $Scene -eq "std" -or $Scene -eq "languages") {
        $info = Start-FreshNolux "timeout_seconds=180`r`npaused=0`r`nadmin_mode=0`r`nkeep_display_on_lock=1`r`nlanguage=en"
        $rec = New-Recorder "languages" $info.Rect $CROP_X $CROP_Y $CROP_W $CROP_H

        $rec.Caption = "Switch languages live from the title bar"
        Hold-Frames $rec 850 85

        # Open dropdown (EN) -> select Chinese
        Click-At $rec 473 20 420 520
        $rec.Caption = "English, Chinese, and Japanese with native regional fonts"
        Click-At $rec 483 130 300 1150

        # Open dropdown (ZH) -> select Japanese
        Click-At $rec 538 20 340 520
        Click-At $rec 550 165 300 1150

        # Open dropdown (JA) -> back to English (x=505 stays clear of Black out now)
        Click-At $rec 526 20 340 480
        Click-At $rec 505 94 300 950

        Save-Manifest $rec
    }

    if ($Scene -eq "all" -or $Scene -eq "admin-mode") {
        $info = Start-FreshNolux "timeout_seconds=180`r`npaused=0`r`nadmin_mode=1`r`nkeep_display_on_lock=1`r`nlanguage=en"
        $rec = New-Recorder "admin-mode" $info.Rect $CROP_X $CROP_Y $CROP_W $CROP_H

        $rec.Caption = "Admin mode adds Win+L lock-screen 0-nit protection"
        Hold-Frames $rec 900 85

        $rec.Caption = "Enable the LocalSystem lock-screen service with one switch"
        Click-At $rec 755 543 420 1150

        $rec.Caption = "Keep display signal on lock replaces 60 s display-off with 0 nit"
        Click-At $rec 755 600 320 750
        Click-At $rec 755 600 180 800

        $rec.Caption = "Two-click confirmation guards switching back to Standard mode"
        Click-At $rec 709 263 420 1050

        Save-Manifest $rec
        Cleanup-LockService
    }

    Get-Process Nolux -ErrorAction SilentlyContinue | Stop-Process -Force
    [DemoDriver]::SetTaskbarVisible($true)
    Set-Content -Path (Join-Path $OutRoot "done.txt") -Value "OK" -Encoding ASCII
} catch {
    Get-Process Nolux -ErrorAction SilentlyContinue | Stop-Process -Force
    Cleanup-LockService
    [DemoDriver]::SetTaskbarVisible($true)
    ($_ | Out-String) | Out-File -FilePath (Join-Path (Split-Path $OutRoot) "err.log") -Encoding UTF8
    Set-Content -Path (Join-Path $OutRoot "done.txt") -Value "ERR" -Encoding ASCII
    exit 1
}
