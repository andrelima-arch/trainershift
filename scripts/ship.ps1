<#
.SYNOPSIS
    Valida localmente, abre (ou reaproveita) o PR, faz o merge e atualiza a main local.
.DESCRIPTION
    Fluxo sem esperar o GitHub Actions:
      1. Confere branch dedicada, arvore limpa e base em dia com origin/main.
      2. Roda scripts/check.ps1 (mesmas verificacoes do CI).
      3. git push e cria o PR contra main se ainda nao existir.
      4. Marca o commit com o status "local-checks" = success no GitHub.
      5. Faz o merge (merge commit) somente se o head do PR for o commit validado.
      6. Atualiza a main local (git pull --ff-only no checkout que tem a main).
      7. Gera dist\ nesse checkout com scripts/build-release.ps1 -SkipTests (pule com -NoBuild).

    Exemplo:
      .\scripts\ship.ps1
      .\scripts\ship.ps1 -Title "Corrige X" -Body "Detalhes..."
      .\scripts\ship.ps1 -NoMerge     # so valida, envia e abre o PR
      .\scripts\ship.ps1 -NoBuild     # mergeia sem gerar dist\
#>
[CmdletBinding()]
param(
    [string]$Title = "",
    [string]$Body = "",
    [switch]$NoMerge,
    [switch]$NoBuild
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Invoke-Native {
    param([string]$Exe, [string[]]$Arguments)
    $ErrorActionPreference = "Continue"
    $out = & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$Exe $($Arguments -join ' ') falhou com codigo $LASTEXITCODE."
    }
    return $out
}

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Push-Location $repoRoot

try {
    $branch = (Invoke-Native "git" @("rev-parse", "--abbrev-ref", "HEAD")).Trim()
    if ($branch -eq "main" -or $branch -eq "HEAD") {
        throw "Use uma branch dedicada (atual: $branch). Nunca envie direto para a main."
    }
    if (Invoke-Native "git" @("status", "--porcelain")) {
        throw "Ha alteracoes nao commitadas. Commite antes de rodar o ship."
    }

    Write-Host "==> Atualizando origin..." -ForegroundColor Cyan
    Invoke-Native "git" @("fetch", "origin", "--prune", "--tags") | Out-Null
    $ErrorActionPreference = "Continue"
    & git merge-base --is-ancestor origin/main HEAD
    $behind = $LASTEXITCODE -ne 0
    $ErrorActionPreference = "Stop"
    if ($behind) {
        throw "A branch esta atras de origin/main. Rode 'git rebase origin/main' (ou merge) e tente de novo."
    }
    $ahead = [int](Invoke-Native "git" @("rev-list", "--count", "origin/main..HEAD"))
    if ($ahead -eq 0) {
        throw "Nenhum commit novo em relacao a origin/main."
    }

    & (Join-Path $PSScriptRoot "check.ps1")

    $sha = (Invoke-Native "git" @("rev-parse", "HEAD")).Trim()

    Write-Host "==> Enviando $branch..." -ForegroundColor Cyan
    Invoke-Native "git" @("push", "-u", "origin", "HEAD") | Out-Null

    $pr = Invoke-Native "gh" @("pr", "list", "--head", $branch, "--base", "main", "--state", "open", "--json", "number", "--jq", ".[0].number")
    if ([string]::IsNullOrWhiteSpace("$pr")) {
        Write-Host "==> Criando PR..." -ForegroundColor Cyan
        $createArgs = @("pr", "create", "--base", "main", "--head", $branch)
        if ($Title) {
            $createArgs += @("--title", $Title, "--body", $Body)
        } else {
            $createArgs += "--fill"
        }
        Invoke-Native "gh" $createArgs | Out-Null
        $pr = Invoke-Native "gh" @("pr", "list", "--head", $branch, "--base", "main", "--state", "open", "--json", "number", "--jq", ".[0].number")
    }
    $pr = "$pr".Trim()
    $url = (Invoke-Native "gh" @("pr", "view", $pr, "--json", "url", "--jq", ".url")).Trim()
    Write-Host "    PR #$pr $url" -ForegroundColor DarkGray

    Invoke-Native "gh" @("api", "--method", "POST", "repos/{owner}/{repo}/statuses/$sha",
        "-f", "state=success", "-f", "context=local-checks",
        "-f", "description=scripts/check.ps1 passou localmente") | Out-Null

    if ($NoMerge) {
        Write-Host "==> PR pronto, merge nao realizado (-NoMerge)." -ForegroundColor Yellow
        return
    }

    Write-Host "==> Fazendo merge do PR #$pr..." -ForegroundColor Cyan
    Invoke-Native "gh" @("pr", "merge", $pr, "--merge", "--match-head-commit", $sha) | Out-Null

    Write-Host "==> Atualizando a main local..." -ForegroundColor Cyan
    $mainPath = $null
    $current = $null
    foreach ($line in (Invoke-Native "git" @("worktree", "list", "--porcelain"))) {
        if ($line -like "worktree *") { $current = $line.Substring(9) }
        if ($line -eq "branch refs/heads/main") { $mainPath = $current }
    }
    if ($mainPath) {
        Invoke-Native "git" @("-C", $mainPath, "pull", "--ff-only", "origin", "main") | Out-Null
        Write-Host "    main atualizada em $mainPath" -ForegroundColor DarkGray
    } else {
        Invoke-Native "git" @("fetch", "origin", "main:main") | Out-Null
        Write-Host "    ref main local atualizada (nenhum checkout com a main)" -ForegroundColor DarkGray
    }

    if ($mainPath -and -not $NoBuild) {
        # Os testes ja rodaram no check.ps1 sobre a mesma arvore mergeada.
        Write-Host "==> Gerando dist\ na main atualizada..." -ForegroundColor Cyan
        & (Join-Path $mainPath "scripts\build-release.ps1") -SkipTests
        $exe = Get-Item (Join-Path $mainPath "dist\trainershift.exe")
        Write-Host "    $($exe.FullName) ($($exe.LastWriteTime))" -ForegroundColor DarkGray
    }

    Write-Host "==> PR #$pr mergeado: $url" -ForegroundColor Green
} finally {
    Pop-Location
}
