param([string]$Python = 'python', [string]$LinuxUiBinary = '')
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Push-Location $root
try {
    & "$PSScriptRoot/components.ps1" linux
    & "$PSScriptRoot/build-desktop-ui.ps1" -Platform linux -LinuxUiBinary $LinuxUiBinary
    if ($IsWindows) {
        $tooling = Join-Path $root 'build/tooling'
        $zig = Join-Path $tooling 'zig-x86_64-windows-0.14.1/zig.exe'
        if (!(Test-Path $zig)) {
            $archive = Join-Path $root 'build/downloads/zig-x86_64-windows-0.14.1.zip'
            if (!(Test-Path $archive)) {
                Invoke-WebRequest 'https://ziglang.org/download/0.14.1/zig-x86_64-windows-0.14.1.zip' -OutFile $archive
            }
            if ((Get-FileHash $archive).Hash -ne '554f5378228923ffd558eac35e21af020c73789d87afeabf4bfd16f2e6feed2c') {
                throw 'Zig SHA-256 mismatch'
            }
            Expand-Archive -LiteralPath $archive -DestinationPath $tooling -Force
        }
        if (!(Test-Path "$tooling/bin/cargo-zigbuild.exe")) {
            cargo install cargo-zigbuild --version 0.25.0 --locked --root $tooling
            if ($LASTEXITCODE) { throw 'cargo-zigbuild installation failed' }
        }
        rustup target add x86_64-unknown-linux-gnu
        if ($LASTEXITCODE) { throw 'Linux Rust target installation failed' }
        $build = [Diagnostics.ProcessStartInfo]::new("$tooling/bin/cargo-zigbuild.exe")
        $build.UseShellExecute = $false
        $build.WorkingDirectory = $root
        $build.Environment['PATH'] = "$(Split-Path $zig);$env:PATH"
        $build.Environment['CARGO_TARGET_DIR'] = "$root/build/linux-target"
        foreach ($argument in 'zigbuild','--locked','--release','-p','relay-linux','--no-default-features','--features','linux','--target','x86_64-unknown-linux-gnu.2.35') {
            $build.ArgumentList.Add($argument)
        }
        $process = [Diagnostics.Process]::Start($build)
        $process.WaitForExit()
        if ($process.ExitCode) { throw 'Linux cross-compilation failed' }
        $binary = "$root/build/linux-target/x86_64-unknown-linux-gnu/release/relay-linux"
    }
    if (!$IsWindows) {
        cargo build --locked --release -p relay-linux --no-default-features --features linux --target x86_64-unknown-linux-gnu --target-dir build/linux-target
        if ($LASTEXITCODE) { throw 'Linux build failed' }
        $binary = "$root/build/linux-target/x86_64-unknown-linux-gnu/release/relay-linux"
    }
    & $Python "$PSScriptRoot/package-linux.py" --binary $binary
    if ($LASTEXITCODE) { throw 'deb packaging failed' }
} finally { Pop-Location }
