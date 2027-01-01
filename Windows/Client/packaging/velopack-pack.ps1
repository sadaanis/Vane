param(
    [string]$Version = "0.1.0-alpha",
    [string]$PublishDir = "dist\win-client",
    [string]$OutputDir = "dist\velopack-client",
    [switch]$Voidbreaker
)

$ErrorActionPreference = "Stop"

cargo build --release -p vane-client-windows

$PhononDll = "target\release\phonon.dll"
if (-not (Test-Path $PhononDll)) {
    $Found = Get-ChildItem -Path "target\release\build" -Recurse -Filter "phonon.dll" -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -like "*audionimbus-sys*\out\lib\phonon.dll" } |
        Select-Object -First 1
    if ($Found) { $PhononDll = $Found.FullName }
}
if (-not (Test-Path $PhononDll)) {
    throw "Could not find phonon.dll under target\release or target\release\build\*audionimbus-sys*"
}

if (Test-Path $PublishDir) { Remove-Item -Recurse -Force $PublishDir }
New-Item -ItemType Directory -Force -Path $PublishDir | Out-Null
New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null

$ExeName = if ($Voidbreaker) { "vane-voidbreaker-windows.exe" } else { "vane-client-windows.exe" }
$PackId = if ($Voidbreaker) { "VaneVoidbreaker" } else { "Vane" }
$PackTitle = if ($Voidbreaker) { "Vane: Voidbreaker" } else { "Vane" }
$IconPath = "Vane\core\vane-branding\assets\icons\vane.ico"

Copy-Item "target\release\vane-client-windows.exe" "$PublishDir\$ExeName" -Force
Copy-Item $PhononDll "$PublishDir\phonon.dll" -Force

if (Test-Path "Vane\voidbreaker\spaceship.glb") {
    $VbDst = "$PublishDir\voidbreaker"
    New-Item -ItemType Directory -Force -Path $VbDst | Out-Null
    foreach ($f in @("spaceship.glb", "enemy.glb", "vane-world.manifest.json")) {
        if (Test-Path "Vane\voidbreaker\$f") {
            Copy-Item "Vane\voidbreaker\$f" "$VbDst\$f" -Force
        }
    }
    if (Test-Path "Vane\voidbreaker\assets") {
        Copy-Item "Vane\voidbreaker\assets" "$VbDst\assets" -Recurse -Force
    }
}

vpk pack `
  --packId $PackId `
  --packVersion $Version `
  --packDir $PublishDir `
  --mainExe $ExeName `
  --packTitle $PackTitle `
  --icon $IconPath `
  --outputDir $OutputDir
