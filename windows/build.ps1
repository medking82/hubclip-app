# Builds the Windows app into windows\build. Needs Rust and the C# compiler of
# Visual Studio or its Build Tools; the app itself needs nothing Windows lacks.
# With -Release the copy updates itself, and Setup also goes to dist for
# packaging/release.sh.
param([switch]$Release)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$out = Join-Path $PSScriptRoot 'build'

$target = Join-Path $root 'target'
if ($Release) {
    $env:HUBCLIP_RELEASE = '1'
    # Keeps this computer's folders, and so the account's name, out of the
    # programs. C code records where it was compiled, so that is a neutral place.
    $neutral = Join-Path $env:PUBLIC 'HubClipBuild'
    $env:CARGO_HOME = Join-Path $neutral 'cargo'
    $env:CARGO_TARGET_DIR = $target = Join-Path $neutral 'target'
    $env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$(rustc --print sysroot)=/rust", "--remap-path-prefix=$root=/hubclip") -join [char]0x1f
} else { Remove-Item Env:HUBCLIP_RELEASE -ErrorAction SilentlyContinue }
# Two calls, so that the program and the DLL do not share features.
cargo build --release --locked -p hubclip --manifest-path (Join-Path $root 'Cargo.toml')
if ($LASTEXITCODE) { throw 'The command line did not build.' }
cargo build --release --locked -p hubclip-windows --manifest-path (Join-Path $root 'Cargo.toml')
if ($LASTEXITCODE) { throw 'The core did not build.' }

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$csc = & $vswhere -latest -products * -find 'MSBuild\Current\Bin\Roslyn\csc.exe' | Select-Object -First 1
if (-not $csc) { throw 'Install the Visual Studio Build Tools first.' }

New-Item -ItemType Directory -Force $out | Out-Null
$version = [regex]::Match((Get-Content (Join-Path $root 'Cargo.toml') -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
Set-Content "$out\Version.cs" "[assembly: System.Reflection.AssemblyVersion(`"$version.0`")]"
$net = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$parts = 'mscorlib', 'System', 'System.Core', 'System.Drawing', 'System.Windows.Forms', 'System.Web.Extensions', 'System.Xaml'
$references = @($parts | ForEach-Object { "/r:$net\$_.dll" })
$references += 'WindowsBase', 'PresentationCore', 'PresentationFramework', 'UIAutomationTypes', 'UIAutomationProvider' |
    ForEach-Object { "/r:$net\WPF\$_.dll" }
& $csc /nologo /noconfig /nostdlib /target:winexe /platform:x64 /optimize /warnaserror /nowarn:8524 /langversion:latest /utf8output `
    "/out:$out\HubClip.exe" "/win32icon:$root\icons\windows.ico" "/win32manifest:$PSScriptRoot\app.manifest" `
    $references (Get-ChildItem "$PSScriptRoot\src\*.cs").FullName "$out\Version.cs"
if ($LASTEXITCODE) { throw 'The app did not build.' }
Copy-Item (Join-Path $target 'release\hubclip_core_windows.dll') $out
# Windows would take hubclip.exe for the app itself.
Copy-Item (Join-Path $target 'release\hubclip.exe') "$out\hubclip-command.exe"
# Its bytes change only with its code, so that updates can leave it alone.
New-Item -ItemType Directory -Force "$out\short" | Out-Null
& $csc /nologo /noconfig /nostdlib /target:exe /platform:x64 /optimize /deterministic /warnaserror /langversion:latest /utf8output `
    "/out:$out\short\hubclip.exe" "/pathmap:$PSScriptRoot=." "/r:$net\mscorlib.dll" "/r:$net\System.dll" "$PSScriptRoot\setup\Launcher.cs"
if ($LASTEXITCODE) { throw 'The short command did not build.' }
& $csc /nologo /noconfig /nostdlib /target:winexe /platform:x64 /optimize /warnaserror /langversion:latest /utf8output `
    "/out:$out\HubClipSetup.exe" "/win32icon:$root\icons\windows.ico" "/win32manifest:$PSScriptRoot\app.manifest" `
    $references "/r:$net\Microsoft.CSharp.dll" "/resource:$out\HubClip.exe,HubClip.exe" `
    "/resource:$out\hubclip_core_windows.dll,hubclip_core_windows.dll" `
    "/resource:$out\hubclip-command.exe,hubclip-command.exe" `
    "/resource:$out\short\hubclip.exe,short-command" `
    "/resource:$root\LICENSE,LICENSE.txt" "/resource:$root\THIRD-PARTY.txt,THIRD-PARTY.txt" `
    "$PSScriptRoot\setup\Setup.cs" "$PSScriptRoot\src\WindowsInstall.cs" "$PSScriptRoot\src\Words.cs" "$out\Version.cs"
if ($LASTEXITCODE) { throw 'Setup did not build.' }
if ($Release) {
    # Setup holds the other two uncompressed.
    $bytes = [IO.File]::ReadAllBytes("$out\HubClipSetup.exe")
    foreach ($encoding in [Text.Encoding]::ASCII, [Text.Encoding]::Unicode) {
        if ($encoding.GetString($bytes) -match "\\Users\\(?!Public\\)|$([regex]::Escape($env:USERNAME))") { throw "Setup contains a folder of this computer: $($Matches[0])" }
    }
    New-Item -ItemType Directory -Force "$root\dist" | Out-Null
    Copy-Item "$out\HubClipSetup.exe" "$root\dist\HubClip-x64-Setup.exe"
}
Get-ChildItem $out -File | Select-Object Name, Length
