$ErrorActionPreference = 'Stop'

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$outDir = Join-Path $repoRoot 'target\release-hosts'
$cnfDir = Join-Path $outDir 'cnf'
New-Item -ItemType Directory -Force $outDir, $cnfDir | Out-Null

$targets = @(
    @{ Feature = 'host-lmb';     Output = (Join-Path $outDir 'larp_direct_action_kbm_lmb.dll') },
    @{ Feature = 'host-vodka';   Output = (Join-Path $outDir 'larp_direct_action_kbm_vodka.dll') },
    @{ Feature = 'host-tequila'; Output = (Join-Path $outDir 'larp_direct_action_kbm_tequila.dll') },
    @{ Feature = 'host-cnf';     Output = (Join-Path $cnfDir 'avrt.dll') }
)

Push-Location $repoRoot
try {
    foreach ($t in $targets) {
        Write-Host "Building $($t.Feature) -> $($t.Output)"
        cargo build --release --locked -p larp-kbm-mod --no-default-features --features $t.Feature -j 16
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        Copy-Item (Join-Path $repoRoot 'target\release\larp_direct_action_kbm.dll') $t.Output -Force
    }
} finally {
    Pop-Location
}

Write-Host "`nBuilt 4 isolated host DLLs:"
foreach ($t in $targets) {
    $item = Get-Item $t.Output
    $hash = (Get-FileHash $t.Output -Algorithm SHA256).Hash
    Write-Output "$($t.Feature) | $($item.FullName) | $($item.Length) | $hash"
}
