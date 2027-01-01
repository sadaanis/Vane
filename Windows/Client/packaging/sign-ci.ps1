param(
    [Parameter(Mandatory = $true)][string]$ArtifactPath
)

$ErrorActionPreference = "Stop"

# Trigger 19A Policy: Sign automatically when Authenticode secrets are configured;
# otherwise warn and emit an unsigned Alpha build so releases aren't blocked.
if (-not $env:VANE_CODESIGN_PFX_BASE64 -or -not $env:VANE_CODESIGN_PASSWORD) {
    Write-Warning "VANE_CODESIGN_PFX_BASE64 / VANE_CODESIGN_PASSWORD not set; skipping Authenticode signing for $ArtifactPath"
    exit 0
}

$pfxPath = Join-Path $env:TEMP "vane-codesign.pfx"
[IO.File]::WriteAllBytes($pfxPath, [Convert]::FromBase64String($env:VANE_CODESIGN_PFX_BASE64))
try {
    signtool.exe sign /f $pfxPath /p $env:VANE_CODESIGN_PASSWORD /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 $ArtifactPath
} finally {
    Remove-Item -Force -ErrorAction SilentlyContinue $pfxPath
}
