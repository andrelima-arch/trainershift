<#
.SYNOPSIS
    Atualiza a versao do TrainerShift de forma atomica para preparar um novo release.
.DESCRIPTION
    Atualiza:
      - Cargo.toml
      - Cargo.lock (via cargo update -p trainershift --offline)
      - site/version.json
      - Fallbacks estaticos de versao em site/site.js e site/index.html
    Em seguida valida o build do GitHub Pages e a sintaxe JS.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Version,
    [switch]$BuildRelease
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$cleanVer = $Version.Trim().TrimStart("v", "V")
if ($cleanVer -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$') {
    throw "Versao invalida '$Version'. Use semver como 0.2.1 ou v0.2.1."
}
$tag = "v$cleanVer"
$todayUtc = (Get-Date).ToUniversalTime().ToString("yyyy-MM-dd")
$utf8NoBom = [System.Text.UTF8Encoding]::new($false)

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Push-Location $repoRoot

try {
    # 1. Cargo.toml
    $cargoPath = Join-Path $repoRoot "Cargo.toml"
    $cargoText = [System.IO.File]::ReadAllText($cargoPath)
    $updatedCargo = [regex]::Replace($cargoText, '(?m)^(version\s*=\s*)"[^"]+"', "`${1}`"$cleanVer`"", 1)
    if ($updatedCargo -eq $cargoText -and $cargoText -notmatch "(?m)^version\s*=\s*`"$([regex]::Escape($cleanVer))`"") {
        throw "Nao foi possivel atualizar version em Cargo.toml."
    }
    [System.IO.File]::WriteAllText($cargoPath, $updatedCargo, $utf8NoBom)

    # 2. Cargo.lock (sincroniza versao do pacote local sem alterar dependencias)
    Write-Host "==> Sincronizando Cargo.lock para $cleanVer..." -ForegroundColor Cyan
    & cargo update -p trainershift --offline | Out-Null
    if ($LASTEXITCODE -ne 0) {
        & cargo check --offline | Out-Null
        if ($LASTEXITCODE -ne 0) {
            throw "Falha ao sincronizar Cargo.lock (codigo $LASTEXITCODE)."
        }
    }

    # 3. site/version.json
    $versionJsonPath = Join-Path $repoRoot "site\version.json"
    $repoUrl = "https://github.com/andrelima-arch/trainershift"
    $versionJson = @"
{
  "version": "$cleanVer",
  "tag": "$tag",
  "published_at": "$todayUtc",
  "release_url": "$repoUrl/releases/tag/$tag",
  "download_exe_url": "$repoUrl/releases/latest/download/trainershift.exe",
  "download_zip_url": "$repoUrl/releases/download/$tag/trainershift-$tag-windows-x64.zip",
  "checksums_url": "$repoUrl/releases/latest/download/SHA256SUMS.txt",
  "notes_url": "$repoUrl/releases/latest"
}
"@
    $versionJson = ($versionJson -replace "`r`n", "`n").TrimEnd() + "`n"
    [System.IO.File]::WriteAllText($versionJsonPath, $versionJson, $utf8NoBom)

    # 4. Fallbacks estaticos em site/site.js e site/index.html
    $siteJsPath = Join-Path $repoRoot "site\site.js"
    $siteJs = [System.IO.File]::ReadAllText($siteJsPath)
    $siteJs = [regex]::Replace($siteJs, '(?m)^(\s*tag:\s*)"v[^"]+"', "`${1}`"$tag`"", 1)
    $siteJs = [regex]::Replace($siteJs, '(?m)^(\s*version:\s*)"[^"]+"', "`${1}`"$cleanVer`"", 1)
    $siteJs = [regex]::Replace(
        $siteJs,
        'releases/download/v[^/]+/trainershift-v[^"]+-windows-x64\.zip',
        "releases/download/$tag/trainershift-$tag-windows-x64.zip",
        1
    )
    [System.IO.File]::WriteAllText($siteJsPath, $siteJs, $utf8NoBom)

    $siteHtmlPath = Join-Path $repoRoot "site\index.html"
    $siteHtml = [System.IO.File]::ReadAllText($siteHtmlPath)
    $siteHtml = [regex]::Replace(
        $siteHtml,
        '(<span id="heroVersionBadge">)v[^<]+(</span>)',
        "`${1}$tag · Windows 10/11`${2}",
        1
    )
    $siteHtml = [regex]::Replace(
        $siteHtml,
        '(<strong id="dlVersionValue">)v[^<]+(</strong>)',
        "`${1}$tag`${2}",
        1
    )
    $siteHtml = [regex]::Replace(
        $siteHtml,
        'releases/download/v[^/]+/trainershift-v[^"]+-windows-x64\.zip',
        "releases/download/$tag/trainershift-$tag-windows-x64.zip",
        1
    )
    [System.IO.File]::WriteAllText($siteHtmlPath, $siteHtml, $utf8NoBom)

    # 5. Validar build do GitHub Pages e sintaxe JS
    Write-Host "==> Validando build do GitHub Pages e sintaxe JS..." -ForegroundColor Cyan
    & node scripts/build-pages.mjs
    if ($LASTEXITCODE -ne 0) { throw "scripts/build-pages.mjs falhou." }
    foreach ($jsFile in @("_site/site.js", "_site/demo/app.js", "_site/demo/demo-sim.js")) {
        & node --check $jsFile
        if ($LASTEXITCODE -ne 0) { throw "node --check falhou em $jsFile." }
    }

    if ($BuildRelease) {
        & (Join-Path $PSScriptRoot "build-release.ps1") -Version $tag -CheckTagMatch
        if ($LASTEXITCODE -ne 0) { throw "build-release.ps1 falhou." }
    }

    Write-Host ""
    Write-Host "==> Versao $tag preparada com sucesso!" -ForegroundColor Green
    Write-Host "    Proximo passo: validar cargo test/clippy, mergear PR em main e criar tag $tag."
} finally {
    Pop-Location
}
