# Packages one app's release build for Windows: a portable zip with the exe at the top (and
# FFmpeg's DLLs next to PPPSLLC Kubrick's). It is both the download and what PPPSLLC Toolbox
# installs. Named <app>-windows-<arch>.zip; the release has the version.
#
#   pwsh packaging/package-windows.ps1 APP ARCH FFMPEG_DIR
#
# Run from desktop/ after `cargo build --release -p APP`. FFMPEG_DIR is the shared FFmpeg build
# PPPSLLC Kubrick was linked against; its DLLs go next to the exe, where Windows looks first.
# Writes into dist/.
param(
    [Parameter(Mandatory)] [ValidateSet('pppsllc-mozart', 'pppsllc-kubrick')] [string] $App,
    [Parameter(Mandatory)] [string] $Arch,
    [Parameter(Mandatory)] [string] $FfmpegDir
)
$ErrorActionPreference = 'Stop'
$names = @{ 'pppsllc-mozart' = 'PPPSLLC Mozart'; 'pppsllc-kubrick' = 'PPPSLLC Kubrick' }

$stage = Join-Path dist $App
Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $stage | Out-Null

Copy-Item "target/release/$App.exe" $stage
if ($App -eq 'pppsllc-kubrick') {
    # Only the libraries: the ffmpeg, ffprobe and ffplay programs aren't needed.
    Get-ChildItem (Join-Path $FfmpegDir bin) -Filter *.dll | Copy-Item -Destination $stage
}
(Get-Content packaging/README-release.txt -Raw).Replace('@NAME@', $names[$App]).Replace('@APP@', $App) |
    Set-Content (Join-Path $stage README.txt) -NoNewline

# Hide the FFmpeg build from the smoke test, so only the DLLs in the package can satisfy it.
$ffmpegBin = (Resolve-Path (Join-Path $FfmpegDir bin)).Path
$env:PATH = (($env:PATH -split ';') | Where-Object { $_ -and $_.TrimEnd('\') -ne $ffmpegBin.TrimEnd('\') }) -join ';'

# The app must start from the package: a missing DLL fails with 0xC0000135 before main.
$p = Start-Process -FilePath (Join-Path $stage "$App.exe") -ArgumentList '--help' -NoNewWindow -Wait -PassThru
if ($p.ExitCode -ne 0) {
    throw "$App.exe --help exited with $('0x{0:X}' -f $p.ExitCode)"
}

# .NET writes forward slashes in the entry names, as zip expects (Compress-Archive may not).
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = Join-Path $PWD.Path "dist/$App-windows-$Arch.zip"
Remove-Item -Force $zip -ErrorAction SilentlyContinue
[System.IO.Compression.ZipFile]::CreateFromDirectory(
    (Join-Path $PWD.Path $stage), $zip, [System.IO.Compression.CompressionLevel]::Optimal, $false)
Remove-Item -Recurse -Force $stage
Get-ChildItem dist | Format-Table Name, Length
