param(
    [Parameter(Mandatory=$true)][string]$Setup,
    [Parameter(Mandatory=$true)][switch]$Disposable,
    [string]$Screenshot = 'build/windows-smoke.png'
)
$ErrorActionPreference = 'Stop'
if (!$Disposable) { throw 'Run this regression only on a disposable Windows desktop' }
$data = Join-Path $env:LOCALAPPDATA 'RelayClient'
if ((Test-Path $data) -or (Get-Process Relay,Relay-ui,mihomo -ErrorAction SilentlyContinue)) {
    throw 'A fresh Windows user/session is required for the regression'
}
$install = Join-Path $env:LOCALAPPDATA 'Programs\Relay 测试'
if (Test-Path $install) { throw 'The disposable installation path must be absent' }
$setup = (Resolve-Path -LiteralPath $Setup).Path

Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;

public static class RelayWindowSmoke {
    public delegate bool EnumProc(IntPtr hwnd, IntPtr param);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc proc, IntPtr p);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int command);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h,StringBuilder text,int count);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h,StringBuilder text,int count);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);

    public static IntPtr Find(string cls,string title,uint pid,bool visible) {
        IntPtr result=IntPtr.Zero;
        EnumWindows((h,p) => {
            uint owner; GetWindowThreadProcessId(h,out owner);
            if ((pid!=0 && owner!=pid) || (visible && !IsWindowVisible(h))) return true;
            var name=new StringBuilder(256);var text=new StringBuilder(256);
            GetClassName(h,name,name.Capacity); GetWindowText(h,text,text.Capacity);
            if (name.ToString()!=cls || text.ToString()!=title) return true;
            result=h;return false;
        },IntPtr.Zero);
        return result;
    }
}
'@

function Wait-Until([string]$Description,[scriptblock]$Probe,[int]$Seconds = 30) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    do {
        $result = & $Probe
        if ($result) { return $result }
        Start-Sleep -Milliseconds 250
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Timed out: $Description"
}

function Find-RelayMain {
    foreach ($process in Get-Process Relay-ui -ErrorAction SilentlyContinue) {
        $window = [RelayWindowSmoke]::Find('NshWindow','Relay',[uint32]$process.Id,$true)
        if ($window -ne [IntPtr]::Zero) { return $window }
    }
}

function SnapshotCount {
    if (!(Test-Path $log)) { return 0 }
    return @(Select-String -LiteralPath $log -SimpleMatch 'Relay UI host snapshot ready').Count
}

function Open-FromTray {
    if (![RelayWindowSmoke]::PostMessage($tray,0x8001,[IntPtr]::Zero,[IntPtr]0x0202)) {
        throw 'Could not activate the real Relay tray callback'
    }
}

function Test-MinimizeAndRestore([IntPtr]$Window,[string]$Source,[scriptblock]$Activate) {
    [void][RelayWindowSmoke]::ShowWindowAsync($Window,6)
    Wait-Until "minimized $Source" { [RelayWindowSmoke]::IsIconic($Window) } | Out-Null
    & $Activate
    Wait-Until "restored from $Source" {
        [RelayWindowSmoke]::IsWindowVisible($Window) -and ![RelayWindowSmoke]::IsIconic($Window)
    } | Out-Null
    Write-Host "Native dashboard restored from $Source"
}

$installer = Start-Process $setup -ArgumentList ('/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR="'+$install+'"') -Wait -PassThru
if ($installer.ExitCode -ne 0) { throw "Installer failed: $($installer.ExitCode)" }
$shortcut = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Relay.lnk'
$log = Join-Path $data 'ui-startup.log'
$tray = [IntPtr]::Zero
$bundle = Join-Path $install 'nsh\bundle.nshc'
$missing = "$bundle.smoke-hidden"
try {
    Start-Process $shortcut
    $tray = Wait-Until 'real tray host' {
        $h = [RelayWindowSmoke]::Find('RelayClientTray','RelayClientTray',0,$false)
        if ($h -ne [IntPtr]::Zero) { $h }
    }
    $window = Wait-Until 'visible installed NSH main window' { Find-RelayMain }
    Wait-Until 'real host snapshot from installed UI' { (SnapshotCount) -ge 1 } | Out-Null
    Write-Host "Visible native UI and real host snapshot verified (HWND $window)"

    Test-MinimizeAndRestore $window 'tray activation' { Open-FromTray }
    Test-MinimizeAndRestore $window 'Start Menu shortcut' { Start-Process $shortcut }
    Wait-Until 'one launcher after shortcut relaunch' {
        @(Get-Process Relay -ErrorAction SilentlyContinue).Count -eq 1
    } | Out-Null

    [void][RelayWindowSmoke]::PostMessage($window,0x10,[IntPtr]::Zero,[IntPtr]::Zero)
    Wait-Until 'visible main window disappears after closing it' {
        ![RelayWindowSmoke]::IsWindowVisible($window)
    } | Out-Null
    $before = SnapshotCount
    $retained = @(Get-Process Relay-ui -ErrorAction SilentlyContinue).Id
    Open-FromTray
    $window = Wait-Until 'native window reopens after close' { Find-RelayMain }
    [uint32]$owner = 0
    [void][RelayWindowSmoke]::GetWindowThreadProcessId($window,[ref]$owner)
    if ($retained -notcontains $owner) {
        Wait-Until 'new UI receives its own real host snapshot' { (SnapshotCount) -gt $before } | Out-Null
        Write-Host 'Close/reopen and fresh host IPC verified'
    } else {
        Write-Host 'Close/reopen of the previously connected native UI process verified'
    }

    # Stop the actual host before disrupting installed bytecode so an existing
    # NSH instance cannot make this startup-failure regression a false pass.
    [void][RelayWindowSmoke]::PostMessage($tray,0x10,[IntPtr]::Zero,[IntPtr]::Zero)
    Wait-Until 'normal shutdown before failure injection' { !(Get-Process Relay,Relay-ui,mihomo -ErrorAction SilentlyContinue) } | Out-Null
    Move-Item -LiteralPath $bundle -Destination $missing
    Start-Process $shortcut
    $tray = Wait-Until 'real tray host with missing bundle' {
        $h = [RelayWindowSmoke]::Find('RelayClientTray','RelayClientTray',0,$false)
        if ($h -ne [IntPtr]::Zero) { $h }
    }
    $launcherPid = [uint32](Get-Process Relay).Id
    $dialog = Wait-Until 'actual launcher error dialog' {
        $h = [RelayWindowSmoke]::Find('#32770','Relay',$launcherPid,$true)
        if ($h -ne [IntPtr]::Zero) { $h }
    }
    if (!(Select-String -LiteralPath $log -SimpleMatch 'NSH 界面加载失败')) { throw 'Runner error was not recorded in startup log' }
    [void][RelayWindowSmoke]::PostMessage($dialog,0x10,[IntPtr]::Zero,[IntPtr]::Zero)
    Wait-Until 'error dialog dismissed' { ![RelayWindowSmoke]::IsWindowVisible($dialog) } | Out-Null
    Move-Item -LiteralPath $missing -Destination $bundle
    $before = SnapshotCount
    Open-FromTray
    $window = Wait-Until 'window recovered after restoring bytecode' { Find-RelayMain }
    Wait-Until 'recovered UI receives real host snapshot' { (SnapshotCount) -gt $before } | Out-Null
    Write-Host 'Missing-bundle error and retry recovery verified'

    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -AssemblyName System.Drawing
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bitmap = [System.Drawing.Bitmap]::new($screen.Width,$screen.Height)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CopyFromScreen($screen.Location,[System.Drawing.Point]::Empty,$screen.Size)
        $destination = [IO.Path]::GetFullPath($Screenshot)
        New-Item -ItemType Directory -Force (Split-Path $destination) | Out-Null
        $bitmap.Save($destination)
    } finally { $graphics.Dispose(); $bitmap.Dispose() }
    Write-Host "Native dashboard screenshot: $destination"
    [void][RelayWindowSmoke]::PostMessage($tray,0x10,[IntPtr]::Zero,[IntPtr]::Zero)
    Wait-Until 'normal tray, UI and core shutdown' { !(Get-Process Relay,Relay-ui,mihomo -ErrorAction SilentlyContinue) } | Out-Null
} finally {
    if (Test-Path $missing) { Move-Item -LiteralPath $missing -Destination $bundle }
    if ($tray -ne [IntPtr]::Zero) { [void][RelayWindowSmoke]::PostMessage($tray,0x10,[IntPtr]::Zero,[IntPtr]::Zero) }
    if (Test-Path $log) { Copy-Item -LiteralPath $log -Destination (Join-Path (Split-Path ([IO.Path]::GetFullPath($Screenshot))) 'windows-ui-startup.log') -Force }
}
