<#
.SYNOPSIS
    Compila e empacota o release padronizado do ZwiftANT para Windows (x64).
.DESCRIPTION
    Unica fonte de verdade para gerar os artefatos de release tanto localmente quanto
    no GitHub Actions (.github/workflows/release.yml).

    Saida padronizada em dist/ (ou -OutDir):
      - dist/zwift-ant.exe
      - dist/zwift-ant-<versao>-windows-x64.zip
      - dist/SHA256SUMS.txt
      - dist/portable/  (pasta pronta para executar localmente)
#>
[CmdletBinding()]
param(
    [string]$Version = "",
    [string]$OutDir = "dist",
    [switch]$SkipTests,
    [switch]$CheckTagMatch
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Push-Location $repoRoot

try {
    $cargoToml = Get-Content -Path (Join-Path $repoRoot "Cargo.toml") -Raw
    if ($cargoToml -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
        throw "Nao foi possivel ler a versao em Cargo.toml."
    }
    $cargoVersion = $Matches[1]
    $expectedTag = "v$cargoVersion"

    if ([string]::IsNullOrWhiteSpace($Version)) {
        $tag = $expectedTag
    } else {
        $tag = $Version.Trim()
        if (-not $tag.StartsWith("v")) {
            $tag = "v$tag"
        }
    }

    if ($CheckTagMatch -and $tag -ne $expectedTag) {
        throw "Tag de release ($tag) difere da versao em Cargo.toml ($expectedTag)."
    }

    if (-not $SkipTests) {
        Write-Host "==> Executando testes (cargo test)..." -ForegroundColor Cyan
        & cargo test
        if ($LASTEXITCODE -ne 0) {
            throw "cargo test falhou com codigo $LASTEXITCODE."
        }
    }

    Write-Host "==> Compilando binario release (cargo build --release)..." -ForegroundColor Cyan
    & cargo build --release
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build --release falhou com codigo $LASTEXITCODE."
    }

    $exeSrc = Join-Path $repoRoot "target\release\zwift-ant.exe"
    if (-not (Test-Path $exeSrc)) {
        throw "Binario compilado nao encontrado em $exeSrc."
    }

    $outPath = if ([System.IO.Path]::IsPathRooted($OutDir)) {
        $OutDir
    } else {
        Join-Path $repoRoot $OutDir
    }

    if (Test-Path $outPath) {
        try {
            Remove-Item -Path $outPath -Recurse -Force
        } catch {
            throw "Nao foi possivel limpar '$outPath' (feche qualquer zwift-ant.exe em execucao nessa pasta e tente novamente): $($_.Exception.Message)"
        }
    }

    $portableDir = Join-Path $outPath "portable"
    New-Item -ItemType Directory -Path $portableDir -Force | Out-Null

    $exeOut = Join-Path $outPath "zwift-ant.exe"
    Copy-Item -Path $exeSrc -Destination $exeOut -Force
    Copy-Item -Path $exeSrc -Destination (Join-Path $portableDir "zwift-ant.exe") -Force
    Copy-Item -Path (Join-Path $repoRoot "zwift-ant.example.json") -Destination (Join-Path $portableDir "zwift-ant.example.json") -Force
    Copy-Item -Path (Join-Path $repoRoot "LICENSE") -Destination (Join-Path $portableDir "LICENSE") -Force

    $zipName = "zwift-ant-$tag-windows-x64.zip"
    $zipPath = Join-Path $outPath $zipName
    Compress-Archive -Path (Join-Path $portableDir "*") -DestinationPath $zipPath -Force

    $exeHash = (Get-FileHash -Path $exeOut -Algorithm SHA256).Hash.ToLowerInvariant()
    $zipHash = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $checksumsPath = Join-Path $outPath "SHA256SUMS.txt"
    $checksumContent = "$exeHash  zwift-ant.exe`n$zipHash  $zipName`n"
    [System.IO.File]::WriteAllText($checksumsPath, $checksumContent, [System.Text.UTF8Encoding]::new($false))

    Write-Host ""
    Write-Host "==> Release padronizado pronto ($tag):" -ForegroundColor Green
    Write-Host "    Pasta:     $outPath"
    Write-Host "    Binario:   $exeOut"
    Write-Host "    Portatil:  $portableDir"
    Write-Host "    Arquivo:   $zipPath"
    Write-Host "    Checksums: $checksumsPath"
    Write-Host ""
    Write-Host $checksumContent.TrimEnd()
} finally {
    Pop-Location
}
