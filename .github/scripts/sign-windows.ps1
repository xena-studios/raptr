# Signs every file matching $Pattern (Tauri's signCommand passes each file it bundles).
#
# Two ways, picked by what the release workflow passes in:
#   - Azure Trusted Signing (Artifact Signing), the usual way now that code-signing keys
#     must live on an HSM: AZURE_SIGNING_ENDPOINT, AZURE_SIGNING_ACCOUNT and
#     AZURE_SIGNING_PROFILE (variables), with AZURE_TENANT_ID, AZURE_CLIENT_ID and
#     AZURE_CLIENT_SECRET (secrets) for an app registration allowed to sign;
#   - a .pfx file: WINDOWS_CERTIFICATE (base64) and WINDOWS_CERTIFICATE_PASSWORD.
# With neither, it signs nothing and says so (the workflow doesn't call it then).
param([Parameter(Mandatory = $true)][string]$Pattern)
$ErrorActionPreference = "Stop"

# The signing client signtool loads for Azure, pinned and checked.
$ClientVersion = "1.0.151"
$ClientSha256 = "35375A4BC4E1102DA729FC3D8D9925F774C3BAAE6B8B7FF6398D948CA9AB0D8A"

function Get-SignTool {
    $found = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\signtool.exe" |
        Sort-Object FullName | Select-Object -Last 1
    if (-not $found) { throw "signtool.exe not found (Windows SDK)" }
    $found.FullName
}

# Downloads the Azure signing client once per job; returns its dlib's path.
function Get-AzureDlib {
    $dir = Join-Path $env:RUNNER_TEMP "artifact-signing-$ClientVersion"
    $dlib = Join-Path $dir "bin\x64\Azure.CodeSigning.Dlib.dll"
    if (Test-Path $dlib) { return $dlib }
    $package = Join-Path $env:RUNNER_TEMP "artifact-signing-$ClientVersion.zip"
    $url = "https://api.nuget.org/v3-flatcontainer/microsoft.artifactsigning.client/$ClientVersion/microsoft.artifactsigning.client.$ClientVersion.nupkg"
    Invoke-WebRequest -Uri $url -OutFile $package
    $hash = (Get-FileHash $package -Algorithm SHA256).Hash
    if ($hash -ne $ClientSha256) { throw "the signing client's checksum doesn't match ($hash)" }
    Expand-Archive -Path $package -DestinationPath $dir -Force
    if (-not (Test-Path $dlib)) { throw "the signing client has no $dlib" }
    $dlib
}

$files = Get-ChildItem $Pattern
if (-not $files) { throw "nothing to sign at $Pattern" }
$signtool = Get-SignTool

if ($env:AZURE_SIGNING_ACCOUNT) {
    foreach ($name in "AZURE_SIGNING_ENDPOINT", "AZURE_SIGNING_PROFILE", "AZURE_TENANT_ID", "AZURE_CLIENT_ID", "AZURE_CLIENT_SECRET") {
        if (-not [Environment]::GetEnvironmentVariable($name)) { throw "Azure signing needs $name too" }
    }
    $dlib = Get-AzureDlib
    $metadata = Join-Path $env:RUNNER_TEMP "artifact-signing.json"
    @{
        Endpoint               = $env:AZURE_SIGNING_ENDPOINT
        CodeSigningAccountName = $env:AZURE_SIGNING_ACCOUNT
        CertificateProfileName = $env:AZURE_SIGNING_PROFILE
    } | ConvertTo-Json | Set-Content -Path $metadata -Encoding utf8
    foreach ($file in $files) {
        & $signtool sign /fd SHA256 /tr http://timestamp.acs.microsoft.com /td SHA256 `
            /dlib $dlib /dmdf $metadata $file.FullName
        if ($LASTEXITCODE -ne 0) { throw "signtool (Azure) failed for $($file.Name)" }
    }
} elseif ($env:WINDOWS_CERTIFICATE) {
    $pfx = Join-Path $env:RUNNER_TEMP "cert.pfx"
    [IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:WINDOWS_CERTIFICATE))
    try {
        foreach ($file in $files) {
            & $signtool sign /f $pfx /p $env:WINDOWS_CERTIFICATE_PASSWORD `
                /fd sha256 /tr http://timestamp.digicert.com /td sha256 $file.FullName
            if ($LASTEXITCODE -ne 0) { throw "signtool failed for $($file.Name)" }
        }
    } finally {
        Remove-Item $pfx -ErrorAction SilentlyContinue
    }
} else {
    Write-Host "No Windows signing set up (Azure Trusted Signing or a .pfx): $Pattern stays unsigned."
}
