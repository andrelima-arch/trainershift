<#
.SYNOPSIS
    Roda localmente as mesmas verificacoes do CI (.github/workflows/ci.yml).
.DESCRIPTION
    Substitui a espera pelo GitHub Actions antes do merge. Para no primeiro erro.

      Web : node --check web/app.js, build do Pages, testes node, node --check do _site/
      Rust: cargo test, cargo clippy --all-targets -- -D warnings

    -SkipRust / -SkipWeb pulam um dos blocos (ex.: PR que so mexe no site).
#>
[CmdletBinding()]
param(
    [switch]$SkipRust,
    [switch]$SkipWeb
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Push-Location $repoRoot

function Invoke-Step {
    param([string]$Name, [string]$Exe, [string[]]$Arguments)
    Write-Host "==> $Name" -ForegroundColor Cyan
    $sw = [Diagnostics.Stopwatch]::StartNew()
    # cargo/node escrevem progresso no stderr; no Windows PowerShell 5.1 isso nao pode virar erro.
    $ErrorActionPreference = "Continue"
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$Name falhou com codigo $LASTEXITCODE."
    }
    Write-Host ("    ok ({0:N1}s)" -f $sw.Elapsed.TotalSeconds) -ForegroundColor DarkGray
}

$total = [Diagnostics.Stopwatch]::StartNew()
try {
    if (-not $SkipWeb) {
        Invoke-Step "node --check web/app.js" "node" @("--check", "web/app.js")
        Invoke-Step "build do GitHub Pages" "node" @("scripts/build-pages.mjs")
        Invoke-Step "testes node (hud, routes)" "node" @("--test", "scripts/test-hud.mjs", "scripts/test-routes.mjs")
        foreach ($js in @("_site/site.js", "_site/demo/app.js", "_site/demo/demo-sim.js")) {
            Invoke-Step "node --check $js" "node" @("--check", $js)
        }
    }

    if (-not $SkipRust) {
        Invoke-Step "cargo test" "cargo" @("test")
        Invoke-Step "cargo clippy -D warnings" "cargo" @("clippy", "--all-targets", "--", "-D", "warnings")
    }

    Write-Host ("==> Todas as verificacoes passaram ({0:N0}s)." -f $total.Elapsed.TotalSeconds) -ForegroundColor Green
} finally {
    Pop-Location
}
