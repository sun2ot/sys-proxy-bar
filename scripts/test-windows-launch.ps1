param(
    [Parameter(Mandatory=$true)][string]$Setup,
    [Parameter(Mandatory=$true)][switch]$Disposable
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

$installer = Run-Installer
if ($installer.ExitCode -ne 0) { throw "Installer failed: $($installer.ExitCode)" }
$shortcut = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Relay.lnk'
$log = Join-Path $data 'ui-startup.log'
$tray = [IntPtr]::Zero
$bundle = Join-Path $install 'nsh\bundle.nshc'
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
    Wait-Until 'real host snapshot from installed UI' {
        (Test-Path -LiteralPath $log) -and (Select-String -LiteralPath $log -SimpleMatch 'Relay UI host snapshot ready')
    } | Out-Null
    Write-Host "Visible native UI and real host snapshot verified (HWND $window)"
    Wait-Until 'running real Mihomo' { Get-Process mihomo -ErrorAction SilentlyContinue } | Out-Null
    if (!(RelayLifetimeExists)) { throw 'Installer lifecycle marker missing while Relay is running' }

    # Retain the actual system-proxy/Exit path, without scripting every tray interaction.
    $proxySnapshot = Join-Path $data 'system-proxy.json'
    Invoke-TrayMenuCommand 3
    Wait-Until 'owned WinINet proxy snapshot' { Test-Path $proxySnapshot } | Out-Null
    Invoke-TrayMenuCommand 5
    Wait-RelayExited 'Exit reaps launcher, renderer, Mihomo and releases installer guard'
    if (Test-Path $proxySnapshot) { throw 'Exit failed to restore owned system proxy' }
    Write-Host 'Installed native UI, real IPC, core and normal proxy restoration verified'
} finally {
    if ($tray -ne [IntPtr]::Zero -and (Get-Process Relay -ErrorAction SilentlyContinue)) {
        [void][RelayWindowSmoke]::PostMessage($tray,0x111,[IntPtr]5,[IntPtr]::Zero)
    }
    if (Test-Path -LiteralPath $log) { Copy-Item -LiteralPath $log -Destination 'build/windows-ui-startup.log' -Force }
}
