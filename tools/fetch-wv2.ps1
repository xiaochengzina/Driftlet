# Fetch the Microsoft Edge WebView2 payload embedded by the Inno installer
# (src-tauri\windows\installer.iss).
#
#   .\tools\fetch-wv2.ps1            EverGreen bootstrapper (~2 MB, standard pkg)
#   .\tools\fetch-wv2.ps1 -Offline   EverGreen full runtime   (~205 MB, offline pkg)
#   add -Force to re-download over an existing file
#
# Keep this file ASCII-only: Windows PowerShell 5.1 decodes a .ps1 without a
# BOM using the ANSI code page, which turns non-ASCII bytes into a ParserError
# while the exit code still reports success.
param([switch]$Offline, [switch]$Force)

$ErrorActionPreference = 'Stop'

# The two fwlink ids are the ones tauri's own bundler carries (confirmed by a
# string search in node_modules\@tauri-apps\cli-win32-x64-msvc\
# cli.win32-x64-msvc.node). Microsoft can repoint a linkid, so the resolved
# URL and the file size are asserted below instead of trusted.
if ($Offline) {
    $url = 'https://go.microsoft.com/fwlink/?linkid=2124701'
    $name = 'MicrosoftEdgeWebView2RuntimeInstallerX64.exe'
    $expect = 'RuntimeInstaller'
    $minBytes = 100000000
} else {
    $url = 'https://go.microsoft.com/fwlink/p/?LinkId=2124703'
    $name = 'MicrosoftEdgeWebview2Setup.exe'
    $expect = 'MicrosoftEdgeWebview2Setup'
    $minBytes = 1000000
}

$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root 'src-tauri\target\wv2'
$file = Join-Path $dir $name

New-Item -ItemType Directory -Force -Path $dir | Out-Null

if ((Test-Path $file) -and (-not $Force)) {
    Write-Output ("exists: {0}" -f $file)
} else {
    Write-Output ("downloading {0}" -f $url)
    # curl.exe ships with Windows 10+; Invoke-WebRequest buffers whole bodies
    # and crawls on the ~205 MB offline runtime.
    $resolved = & curl.exe -sSL --fail --max-time 1800 -o $file -w "%{url_effective}" $url
    if ($LASTEXITCODE -ne 0) {
        throw ("download failed, curl exit code {0}" -f $LASTEXITCODE)
    }
    Write-Output ("resolved: {0}" -f $resolved)
    if ($resolved -notmatch [regex]::Escape($expect)) {
        throw ("fwlink no longer resolves to a {0} payload; re-check the ids in this script" -f $expect)
    }
}

$bytes = [System.IO.File]::ReadAllBytes($file)
if (($bytes.Length -lt 2) -or ($bytes[0] -ne 0x4D) -or ($bytes[1] -ne 0x5A)) {
    throw ("downloaded file is not a PE image: {0}" -f $file)
}
if ($bytes.Length -lt $minBytes) {
    throw ("downloaded file is only {0} bytes, expected at least {1}" -f $bytes.Length, $minBytes)
}

$hash = (Get-FileHash -Algorithm SHA256 -Path $file).Hash
Write-Output ("ok: {0} bytes sha256={1}" -f $bytes.Length, $hash)
