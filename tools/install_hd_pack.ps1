# [MIKADO] T050: links an HD texture pack (Citra / Azahar format, PNGs named
# tex1_<w>x<h>_<hash>_<format>_mip0.png) into the project's mods folder (T070) for
# Shin Megami Tensei IV (USA), without copying it. The pack is the user's
# own download and is never part of this repository.
#
#   powershell -ExecutionPolicy Bypass -File tools\install_hd_pack.ps1 -Pack "E:\...\SMT IV HD 1.3"
param(
    [Parameter(Mandatory = $true)][string]$Pack,
    [string]$Name = "hd"
)
$ErrorActionPreference = "Stop"
$titleId = "00040000000E5C00"
if (-not (Test-Path -LiteralPath $Pack -PathType Container)) { throw "Pack folder not found: $Pack" }
$pngs = @(Get-ChildItem -LiteralPath $Pack -Recurse -Filter "tex1_*.png" -File)
if ($pngs.Count -eq 0) { throw "No tex1_*.png pictures in ${Pack}: not a Citra / Azahar texture pack" }
$textures = Join-Path (Split-Path -Parent $PSScriptRoot) "mods\$titleId\textures"
New-Item -ItemType Directory -Force -Path $textures | Out-Null
$link = Join-Path $textures $Name
if (Test-Path -LiteralPath $link) {
    $item = Get-Item -LiteralPath $link -Force
    if ($item.LinkType -eq "Junction") { $item.Delete() } else { throw "$link exists and is not a link made by this script" }
}
New-Item -ItemType Junction -Path $link -Target (Resolve-Path -LiteralPath $Pack).Path | Out-Null
Write-Host "HD pack linked: $link -> $Pack ($($pngs.Count) pictures)"
