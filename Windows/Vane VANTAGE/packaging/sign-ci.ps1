param(
    [Parameter(Mandatory = $true)][string]$ArtifactPath
)

$ErrorActionPreference = "Stop"

& "$PSScriptRoot\..\..\Client\packaging\sign-ci.ps1" -ArtifactPath $ArtifactPath
