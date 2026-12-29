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

function RelayLifetimeExists {
    try {
        $mutex = [Threading.Mutex]::OpenExisting('Local\RelayClientLifecycle')
        $mutex.Dispose()
        return $true
    } catch [Threading.WaitHandleCannotBeOpenedException] {
        return $false
    }
}

function Invoke-TrayMenuCommand([int]$Command) {
    # The native popup menu uses WM_COMMAND (3 = system proxy, 5 = Exit).
    if (![RelayWindowSmoke]::PostMessage($tray,0x111,[IntPtr]$Command,[IntPtr]::Zero)) {
        throw "Could not invoke real Relay tray menu command $Command"
    }
}

function Wait-RelayExited([string]$Description) {
    Wait-Until $Description {
        !(Get-Process Relay,Relay-ui,mihomo -ErrorAction SilentlyContinue) -and !(RelayLifetimeExists)
    } | Out-Null
}

function Run-Installer {
    return Start-Process $setup -ArgumentList ('/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR="'+$install+'"') -Wait -PassThru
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

$installer = Run-Installer
if ($installer.ExitCode -ne 0) { throw "Installer failed: $($installer.ExitCode)" }
$shortcut = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Relay.lnk'
$log = Join-Path $data 'ui-startup.log'
$tray = [IntPtr]::Zero
$bundle = Join-Path $install 'nsh\bundle.nshc'
$missing = "$bundle.smoke-hidden"
try {
    if ($env:RELAY_BUNDLE_SHA -and (Get-FileHash -LiteralPath $bundle -Algorithm SHA256).Hash.ToLowerInvariant() -ne $env:RELAY_BUNDLE_SHA) {
        throw 'Installed NSH bytecode differs from tested release bundle'
    }
    foreach ($file in 'GeoIP.dat','GeoSite.dat','Country.mmdb','GeoLite2-ASN.mmdb') {
        $geo = Join-Path $install "geo/$file"
        if (!(Test-Path -LiteralPath $geo -PathType Leaf) -or (Get-Item $geo).Length -le 0) {
            throw "Installed Geo resource missing: $file"
        }
    }
    Start-Process $shortcut
    $tray = Wait-Until 'real tray host' {
        $h = [RelayWindowSmoke]::Find('RelayClientTray','RelayClientTray',0,$false)
        if ($h -ne [IntPtr]::Zero) { $h }
    }
    $window = Wait-Until 'visible installed NSH main window' { Find-RelayMain }
    Wait-Until 'real host snapshot from installed UI' { (SnapshotCount) -ge 1 } | Out-Null
    Write-Host "Visible native UI and real host snapshot verified (HWND $window)"
    Wait-Until 'real Mihomo process for startup memory sample' { Get-Process mihomo -ErrorAction SilentlyContinue } | Out-Null
    $processMemory = @(Get-Process Relay,Relay-ui,mihomo | Select-Object ProcessName,Id,WorkingSet64,PrivateMemorySize64)
    $processMemory | ConvertTo-Json | Set-Content -LiteralPath 'build/windows-process-memory.json' -Encoding utf8
    if (!(RelayLifetimeExists)) { throw 'Installer lifecycle marker missing while Relay is running' }
    $blocked = Run-Installer
    if ($blocked.ExitCode -eq 0) { throw 'Installer replaced an active application' }
    if (![RelayWindowSmoke]::IsWindowVisible($window)) { throw 'Refused upgrade closed the active UI' }
    Write-Host 'Running application prevented in-place upgrade without force-closing it'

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

    # Exercise the actual tray Exit command with the system proxy enabled.
    # This is a disposable user, not a daily-use Windows session.
    $proxySnapshot = Join-Path $data 'system-proxy.json'
    Invoke-TrayMenuCommand 3
    Wait-Until 'owned WinINet proxy snapshot' { Test-Path $proxySnapshot } | Out-Null
    Invoke-TrayMenuCommand 5
    Wait-RelayExited 'Exit reaps launcher, renderer, Mihomo and releases installer guard'
    if (Test-Path $proxySnapshot) { throw 'Exit failed to restore owned system proxy' }
    $marker = Join-Path $data 'installer-smoke-preserve-user-data.txt'
    Set-Content -LiteralPath $marker -Value 'preserved'
    # Simulate only the retired program-directory dashboard from a prior install.
    $legacyUi = Join-Path $install 'ui'
    $legacyNotice = Join-Path $install 'zashboard-LICENSE.txt'
    New-Item -ItemType Directory -Path $legacyUi | Out-Null
    Set-Content -LiteralPath (Join-Path $legacyUi 'index.html') -Value 'old dashboard'
    Set-Content -LiteralPath $legacyNotice -Value 'old notice'
    $installer = Run-Installer
    if ($installer.ExitCode -ne 0) { throw "Upgrade after clean exit failed: $($installer.ExitCode)" }
    if ((Get-Content -LiteralPath $marker) -ne 'preserved') { throw 'Upgrade lost user data' }
    if ((Test-Path $legacyUi) -or (Test-Path $legacyNotice)) { throw 'Upgrade retained obsolete packaged dashboard' }
    $before = SnapshotCount
    Start-Process $shortcut
    $tray = Wait-Until 'tray after in-place upgrade' {
        $h = [RelayWindowSmoke]::Find('RelayClientTray','RelayClientTray',0,$false)
        if ($h -ne [IntPtr]::Zero) { $h }
    }
    $window = Wait-Until 'fresh renderer after in-place upgrade' { Find-RelayMain }
    Wait-Until 'fresh real host IPC after in-place upgrade' { (SnapshotCount) -gt $before } | Out-Null
    Write-Host 'Normal Exit and in-place upgrade preserve data and launch freshly connected UI'

    # Also exercise abnormal host termination. Its owned Job Objects should
    # terminate the UI and core; this simulates a host crash in the disposable test only.
    $launcherPid = (Get-Process Relay).Id
    Wait-Until 'core present before simulated host crash' { Get-Process mihomo -ErrorAction SilentlyContinue } | Out-Null
    Stop-Process -Id $launcherPid -Force
    Wait-RelayExited 'host crash leaves no orphan renderer or core'
    $tray = [IntPtr]::Zero
    Write-Host 'Host crash also released all supervised processes'

    # No older UI may absorb single-instance activation while testing startup errors.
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
    Invoke-TrayMenuCommand 5
    Wait-RelayExited 'normal tray, UI and core shutdown'
} finally {
    if (Test-Path $missing) { Move-Item -LiteralPath $missing -Destination $bundle }
    if ($tray -ne [IntPtr]::Zero) { [void][RelayWindowSmoke]::PostMessage($tray,0x10,[IntPtr]::Zero,[IntPtr]::Zero) }
    if (Test-Path $log) { Copy-Item -LiteralPath $log -Destination (Join-Path (Split-Path ([IO.Path]::GetFullPath($Screenshot))) 'windows-ui-startup.log') -Force }
}
