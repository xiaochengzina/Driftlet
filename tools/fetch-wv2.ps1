# Fetch the Microsoft Edge WebView2 payload embedded by the Inno installer
# (src-tauri\windows\installer.iss).
#
#   .\tools\fetch-wv2.ps1            refresh the VENDORED bootstrapper
#                                    (src-tauri\windows\inno\...exe, committed)
#   .\tools\fetch-wv2.ps1 -Offline   fetch the full EverGreen runtime
#                                    (src-tauri\target\wv2\...exe, never committed)
#   add -Force to overwrite an existing file
#
# go.microsoft.com (the fwlink redirector) is not always reachable; on 2026-12-18
# it failed on both 443 and 80 while the CDN host msedge.sf.dl.delivery
# .mp.microsoft.com worked. When the download fails, the script falls back to the
# newest matching payload in tauri's own cache (%LOCALAPPDATA%\tauri\x64\**);
# every check below (PE header, size floor, Authenticode) still runs on it.
# curl does not read the Windows system proxy, so if you have a local proxy
# running, export HTTPS_PROXY first, e.g.
#   $env:HTTPS_PROXY = 'http://127.0.0.1:7890'
#
# Keep this file ASCII-only: Windows PowerShell 5.1 decodes a .ps1 without a
# BOM using the ANSI code page, which turns non-ASCII bytes into a ParserError
# while the exit code still reports success.
param([switch]$Offline, [switch]$Force)

$ErrorActionPreference = 'Stop'

# The two fwlink ids are the ones tauri's own bundler carries (confirmed by a
# string search in node_modules\@tauri-apps\cli-win32-x64-msvc\
# cli.win32-x64-msvc.node). Microsoft can repoint a linkid, so the resolved
# URL, the Authenticode signer and the file size are asserted below instead of
# trusted.
if ($Offline) {
    $url = 'https://go.microsoft.com/fwlink/?linkid=2124701'
    $name = 'MicrosoftEdgeWebView2RuntimeInstallerX64.exe'
    $dirRel = 'src-tauri\target\wv2'
    $expect = 'RuntimeInstaller'
    $minBytes = 100000000
} else {
    $url = 'https://go.microsoft.com/fwlink/p/?LinkId=2124703'
    $name = 'MicrosoftEdgeWebview2Setup.exe'
    $dirRel = 'src-tauri\windows\inno'
    $expect = 'MicrosoftEdgeWebview2Setup'
    $minBytes = 1000000
}

$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root $dirRel
$file = Join-Path $dir $name

New-Item -ItemType Directory -Force -Path $dir | Out-Null

if ((Test-Path $file) -and (-not $Force)) {
    Write-Output ("exists: {0} (use -Force to refresh)" -f $file)
} else {
    $ok = $false
    Write-Output ("downloading {0}" -f $url)
    # curl.exe ships with Windows 10+; Invoke-WebRequest buffers whole bodies
    # and crawls on the ~203 MB offline runtime.
    $resolved = & curl.exe -sSL --fail --max-time 1800 -o $file -w "%{url_effective}" $url
    if ($LASTEXITCODE -ne 0) {
        if (Test-Path $file) {
            Remove-Item $file -Force
        }
        Write-Output ("download failed (curl exit {0})" -f $LASTEXITCODE)
    } else {
        Write-Output ("resolved: {0}" -f $resolved)
        if ($resolved -notmatch [regex]::Escape($expect)) {
            Remove-Item $file -Force
            throw ("fwlink no longer resolves to a {0} payload; re-check the ids in this script" -f $expect)
        }
        $ok = $true
    }
    if (-not $ok) {
        # go.microsoft.com is the only thing standing between a repoint and this
        # download, and on 2026-12-18 it was unreachable on 443 and 80 while the
        # CDN host stayed alive. tauri keeps a copy of the same Microsoft-signed
        # payload under its own cache after any offline bundle build, so fall back
        # to the newest one that still passes every check below.
        $cacheRoot = Join-Path $env:LOCALAPPDATA 'tauri'
        if (Test-Path $cacheRoot) {
            $cand = Get-ChildItem -Path $cacheRoot -Filter $name -Recurse -ErrorAction SilentlyContinue |
                Sort-Object LastWriteTime -Descending | Select-Object -First 1
            if ($cand) {
                Write-Output ("reusing tauri cache copy: {0} ({1})" -f $cand.FullName, $cand.LastWriteTime)
                Copy-Item $cand.FullName $file -Force
            }
        }
        if (-not (Test-Path $file)) {
            throw ("cannot obtain the payload: fwlink unreachable and no cached copy under {0}" -f $cacheRoot)
        }
    }
}

$bytes = [System.IO.File]::ReadAllBytes($file)
if (($bytes.Length -lt 2) -or ($bytes[0] -ne 0x4D) -or ($bytes[1] -ne 0x5A)) {
    throw ("downloaded file is not a PE image: {0}" -f $file)
}
if ($bytes.Length -lt $minBytes) {
    throw ("downloaded file is only {0} bytes, expected at least {1}" -f $bytes.Length, $minBytes)
}

# Supply-chain gate: the binary must still be signed by Microsoft. This is
# stronger than pinning a hash, because Microsoft rotates these payloads.
$sig = Get-AuthenticodeSignature $file
if ($sig.Status -ne 'Valid') {
    throw ("Authenticode status is {0} ({1}), expected Valid" -f $sig.Status, $sig.StatusMessage)
}
if ($sig.SignerCertificate.Subject -notmatch 'Microsoft Corporation') {
    throw ("unexpected signer: {0}" -f $sig.SignerCertificate.Subject)
}

$hash = (Get-FileHash -Algorithm SHA256 -Path $file).Hash
$ver = (Get-Item $file).VersionInfo.ProductVersion
Write-Output ("ok: {0} bytes sha256={1} signer={2} product={3}" -f `
    $bytes.Length, $hash, $sig.SignerCertificate.Subject, $ver)
