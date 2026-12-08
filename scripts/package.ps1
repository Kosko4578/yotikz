# Makes the package people download, in one folder:
#
#   Yotikz.exe                the app (apps\launcher): finds the game, sets the PC up, PLAY
#   bin\yotikz.exe            the layer
#   bin\shader-replace\       the replacement shaders, compiled by the layer's build
#   bin\pipeline-lists\       what the runs it was made from drew with (pipeline-lists\README.md)
#   bin\D3D12\                Microsoft's Agility SDK runtime, which the layer's device needs
#   bin\SDL3.dll              SDL, for pads
#   bin\msvcp140.dll ...      Microsoft's Visual C++ runtime
#   LICENSE, README.md, CREDITS.md, THIRD-PARTY-NOTICES.md (the redistributables' terms)
#
# DLSS, Streamline and FSR are not in it: the app downloads them from NVIDIA's and AMD's own
# repositories when the user agrees. What runs write (cache\, data\, logs\, options.ini,
# bindings.ini) is made beside Yotikz.exe at the first start.
#
#   scripts\package.ps1 -Redist <folder> -Out <folder> [-Target target\release]
#
# -Redist holds what the package carries but the build does not make, each under its own licence:
# D3D12\D3D12Core.dll and D3D12\d3d12SDKLayers.dll (the Microsoft.Direct3D.D3D12 package on
# nuget.org, build\native\bin\x64), SDL3.dll (SDL's releases on GitHub), msvcp140.dll,
# vcruntime140.dll and vcruntime140_1.dll (Microsoft's Visual C++ redistributable).
param(
    [Parameter(Mandatory)][string]$Redist,
    [Parameter(Mandatory)][string]$Out,
    [string]$Target = 'target\release'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$built = Join-Path $root $Target
$bin = Join-Path $Out 'bin'

$needed = @(
    @{ from = Join-Path $built 'yotikz-launcher.exe'; to = Join-Path $Out 'Yotikz.exe' }
    @{ from = Join-Path $built 'yotikz.exe'; to = Join-Path $bin 'yotikz.exe' }
    @{ from = Join-Path $Redist 'D3D12\D3D12Core.dll'; to = Join-Path $bin 'D3D12\D3D12Core.dll' }
    @{ from = Join-Path $Redist 'D3D12\d3d12SDKLayers.dll'; to = Join-Path $bin 'D3D12\d3d12SDKLayers.dll' }
    @{ from = Join-Path $Redist 'SDL3.dll'; to = Join-Path $bin 'SDL3.dll' }
    @{ from = Join-Path $Redist 'msvcp140.dll'; to = Join-Path $bin 'msvcp140.dll' }
    @{ from = Join-Path $Redist 'vcruntime140.dll'; to = Join-Path $bin 'vcruntime140.dll' }
    @{ from = Join-Path $Redist 'vcruntime140_1.dll'; to = Join-Path $bin 'vcruntime140_1.dll' }
    @{ from = Join-Path $root 'LICENSE'; to = Join-Path $Out 'LICENSE' }
    @{ from = Join-Path $root 'README.md'; to = Join-Path $Out 'README.md' }
    @{ from = Join-Path $root 'CREDITS.md'; to = Join-Path $Out 'CREDITS.md' }
    @{ from = Join-Path $root 'THIRD-PARTY-NOTICES.md'; to = Join-Path $Out 'THIRD-PARTY-NOTICES.md' }
)
$absent = @($needed | Where-Object { -not (Test-Path -LiteralPath $_.from) } | ForEach-Object { $_.from })
$shaders = Join-Path $root 'target\shader-replace'
if (-not (Test-Path -LiteralPath $shaders)) { $absent += $shaders }
if ($absent.Count) { throw "not there (build first, or name the redistributables' folder):`n  $($absent -join "`n  ")" }

New-Item -ItemType Directory -Force (Join-Path $bin 'D3D12') | Out-Null
foreach ($f in $needed) { Copy-Item -LiteralPath $f.from -Destination $f.to -Force }
$replace = Join-Path $bin 'shader-replace'
if (Test-Path -LiteralPath $replace) { Remove-Item -LiteralPath $replace -Recurse -Force }
Copy-Item -LiteralPath $shaders -Destination $replace -Recurse
$count = @(Get-ChildItem -LiteralPath $replace -Filter '*.dxil').Count
$lists = Join-Path $bin 'pipeline-lists'
New-Item -ItemType Directory -Force $lists | Out-Null
Copy-Item -Path (Join-Path $root 'pipeline-lists\*.txt') -Destination $lists -Force
Write-Host "package in ${Out}: Yotikz.exe, bin\yotikz.exe, $count replacement shaders, the pipeline lists"
