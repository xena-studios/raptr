# Signs every file matching $Pattern with the base64 .pfx in $env:WINDOWS_CERTIFICATE.
param([Parameter(Mandatory = $true)][string]$Pattern)
$ErrorActionPreference = "Stop"

$pfx = Join-Path $env:RUNNER_TEMP "cert.pfx"
[IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:WINDOWS_CERTIFICATE))
try {
    $signtool = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\signtool.exe" |
        Sort-Object FullName | Select-Object -Last 1
    $files = Get-ChildItem $Pattern
    if (-not $files) { throw "nothing to sign at $Pattern" }
    foreach ($file in $files) {
        & $signtool.FullName sign /f $pfx /p $env:WINDOWS_CERTIFICATE_PASSWORD `
            /fd sha256 /tr http://timestamp.digicert.com /td sha256 $file.FullName
        if ($LASTEXITCODE -ne 0) { throw "signtool failed for $($file.Name)" }
    }
} finally {
    Remove-Item $pfx -ErrorAction SilentlyContinue
}
