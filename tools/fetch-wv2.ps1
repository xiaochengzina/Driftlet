# Fetch the Microsoft Edge WebView2 EverGreen bootstrapper used by the Inno
# installer's WebView2 gate (src-tauri\windows\installer.iss).
#
# Keep this file ASCII-only: Windows PowerShell 5.1 decodes a .ps1 without a
# BOM using the ANSI code page, which turns non-ASCII bytes into a ParserError
# while the exit code still reports success.
param([switch]$Force)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root 'src-tauri\target\wv2'
$file = Join-Path $dir 'MicrosoftEdgeWebview2Setup.exe'
$url = 'https://go.microsoft.com/fwlink/p/?LinkId=2124703'

New-Item -ItemType Directory -Force -Path $dir | Out-Null

if ((Test-Path $file) -and (-not $Force)) {
    Write-Output ("exists: {0}" -f $file)
} else {
    Write-Output ("downloading {0}" -f $url)
    Invoke-WebRequest -Uri $url -OutFile $file -UseBasicParsing
}

$bytes = [System.IO.File]::ReadAllBytes($file)
if (($bytes.Length -lt 2) -or ($bytes[0] -ne 0x4D) -or ($bytes[1] -ne 0x5A)) {
    throw ("downloaded file is not a PE image: {0}" -f $file)
}

$hash = (Get-FileHash -Algorithm SHA256 -Path $file).Hash
Write-Output ("ok: {0} bytes sha256={1}" -f $bytes.Length, $hash)
