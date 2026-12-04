# Starts the title with the settings this fork is played with (README.md, "How to run it").
# It runs as the Series S, at 1280x720.
#   scripts\play.ps1 -Exe <path of your own copy's executable>
# -Safe         without the newer, faster ways (the first thing to try when something is wrong)
# -RayTracing   the title's own ray-traced indirect light: lit interiors, about a third slower
# -Build        target\diag (the default, the build all measurements are of) or target\release
# -More         other settings: -More @{YOTIKZ_PANEL='1'}
# Device-removed data keeps page faults only (YOTIKZ_D3D12_DRED=faults): the runtime's breadcrumbs
# after every command (=light) cost an RTX 2080 Ti about 37 ms of card time a frame. For a device
# loss: -More @{YOTIKZ_D3D12_DRED='light'}
# Run it from a normal window, not as administrator: the driver then keeps its shader cache elsewhere.
# These are the settings docs\findings.md was measured with. scripts\play-nvidia.ps1 and yotikz.exe play set
# more since (the heaps' records at the submit, write-combined copies left on the card, the texture pool's): to
# compare with those, pass them with -More.
param(
    [Parameter(Mandatory)][string]$Exe,
    [switch]$Safe,
    [switch]$RayTracing,
    [ValidateSet('diag', 'release')][string]$Build = 'diag',
    [hashtable]$More = @{}
)
$settings = @{
    YOTIKZ_TEXTURE_NO_WAIT = '1'; YOTIKZ_RELAY = '2'; YOTIKZ_WIDE_BACK = '1'; YOTIKZ_CARD_REHASH_RUNS = '1'
    YOTIKZ_JOIN_COPIES = '1'; YOTIKZ_INDIRECT_WINDOW = '1'; YOTIKZ_RELAY_COPY = '1'; YOTIKZ_CARD_STEPS = '2'
    YOTIKZ_INDIRECT_BATCH = '2'; YOTIKZ_MAP_THREADS = '1'; YOTIKZ_TITLE_PRIORITIES = '0'; YOTIKZ_CARD_AWAKE = '0'
    YOTIKZ_SHOW_AFTER = '1'; YOTIKZ_AMBIENT = '0.8'; YOTIKZ_D3D12_DRED = 'faults'; YOTIKZ_SKIP_PIPELINES = 'none'
    YOTIKZ_DISPLAY_MODE = '1280x720'
}
if ($Safe) {
    $settings.YOTIKZ_UNDER_WIDE = '0'; $settings.YOTIKZ_LAND_ECHO = '0'
} else {
    $settings.YOTIKZ_THIN = '1'; $settings.YOTIKZ_JOIN_PARTS = '8'; $settings.YOTIKZ_UPLOAD_AHEAD = '1'
}
if ($RayTracing) { $settings.YOTIKZ_BVH_BUILDER = '1' }
foreach ($k in $More.Keys) { $settings[$k] = $More[$k] }

$yotikz = Join-Path $PSScriptRoot "..\target\$Build\yotikz.exe"
if (-not (Test-Path $yotikz)) { Write-Host "No $yotikz. Build it first (README.md)."; exit 1 }
if (-not (Test-Path $Exe)) { Write-Host "No $Exe."; exit 1 }
# (Other settings left over in this window go; where your files are, and which card, stay: the launcher's KEPT,
# apps\yotikz\src\play.rs. Without YOTIKZ_HOME here the files went to %LOCALAPPDATA%, #751.)
$paths = 'YOTIKZ_MENU_PAD', 'YOTIKZ_HOME', 'YOTIKZ_ADAPTER', 'YOTIKZ_CONFIG', 'YOTIKZ_GAME_DIR', 'YOTIKZ_CACHE_DIR', 'YOTIKZ_DATA_DIR', 'YOTIKZ_STREAMLINE_DIR', 'YOTIKZ_FIDELITYFX_DIR', 'YOTIKZ_LOG'
Get-ChildItem Env:YOTIKZ_* | Where-Object { $_.Name -notin $paths } | ForEach-Object { Remove-Item "Env:$($_.Name)" }
foreach ($k in $settings.Keys) { Set-Item "Env:$k" $settings[$k] }
$Exe = (Resolve-Path $Exe).Path
Push-Location (Join-Path $PSScriptRoot '..')   # yotikz.toml is looked for here
try { & $yotikz run $Exe --console series-s --execute } finally { Pop-Location }
exit $LASTEXITCODE
