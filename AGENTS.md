# AGENTS.md — Padrões de Engenharia, PR, Release e Deploy do TrainerShift

Este arquivo define os padrões obrigatórios do repositório. Todo agente de IA e contribuidor deve segui-lo integralmente em cada tarefa.

---

## 1. Git, `main` atualizado e ciclo completo de PR

1. **Sempre começar a partir de `origin/main` atualizado:**
   - Antes de criar branch ou alterar arquivos, executar `git fetch origin --prune --tags` e confirmar que a base está em dia com `origin/main` (fazer rebase/merge com `origin/main` se estiver atrás).
   - Nunca trabalhar nem compilar artefatos locais sobre uma `main` defasada.
2. **Sempre usar Pull Request e ir até o fim (nunca deixar PR aberto):**
   - Toda alteração deve ser feita em uma branch dedicada (nunca commit direto em `main`).
   - Validar tudo localmente antes do push (ver seção 3).
   - **O gate de merge é local, não o GitHub Actions.** Com a branch commitada, rodar:
     ```powershell
     .\scripts\ship.ps1            # ou -Title "..." -Body "..."; -NoMerge para só abrir o PR
     ```
     O script confere a base com `origin/main`, roda `scripts/check.ps1` (as mesmas verificações do CI), faz push, abre o PR contra `main` se não existir, marca o commit com o status `local-checks`, **faz o merge** (só se o head do PR for o commit validado) e atualiza a `main` local. Não esperar o CI do GitHub para mergear (salvo se o usuário pedir explicitamente para pausar em revisão ou houver bloqueio real).
   - O `ci.yml` roda apenas após o merge em `main` (rede de segurança) ou via `workflow_dispatch`. Se ele falhar na `main`, corrigir imediatamente em um novo PR.
   - Após o merge, **sempre atualizar a `main` local** (`git pull --ff-only origin main` no checkout principal; o `ship.ps1` já faz isso) para evitar arquivos ou binários locais desatualizados.
   - Logo em seguida, **sempre gerar o arquivo local** rodando `.\scripts\build-release.ps1` no checkout principal atualizado (o `ship.ps1` já faz isso, exceto com `-NoBuild`), para que `dist\trainershift.exe` (e `dist\portable\`) reflitam exatamente a `main` mergeada. Vale para todo merge, não só para releases.
     - O script preserva os dados do usuário em `dist\` e `dist\portable\` (`trainershift.json`, o antigo `zwift-ant.json` e `logs\`); nunca apagar essas pastas manualmente.
     - Se o `trainershift.exe` de `dist\` estiver aberto, o build falha ao limpar a pasta: avisar o usuário para fechar o app (nunca encerrar o processo dele sem pedir) e rodar o build de novo.
     - Informar no fim da tarefa o caminho e o horário do `dist\trainershift.exe` gerado.
   - Nunca abandonar um PR aberto sem concluir o merge e a sincronização da `main`.

---

## 2. Fluxo padronizado de Release e Deploy

Os scripts em `scripts/` são a **única fonte de verdade** tanto para builds locais quanto para o GitHub Actions:

- **Preparar nova versão (`vX.Y.Z`):**
  ```powershell
  .\scripts\prepare-release.ps1 -Version X.Y.Z
  ```
  Atualiza atomicamente `Cargo.toml`, `Cargo.lock`, `site/version.json` e os fallbacks de versão em `site/site.js` / `site/index.html`, além de validar o build do GitHub Pages.

- **Build local padronizado de release (`dist/`):**
  ```powershell
  .\scripts\build-release.ps1
  ```
  Executa `cargo test` + `cargo build --release` (LTO + strip) e gera a saída padronizada em `dist/` (mesma estrutura publicada no GitHub Releases):
  - `dist/trainershift.exe`
  - `dist/portable/` (`trainershift.exe`, `trainershift.example.json`, `LICENSE`)
  - `dist/trainershift-vX.Y.Z-windows-x64.zip`
  - `dist/SHA256SUMS.txt`

  Configurações e logs do usuário (`trainershift.json` e `logs/`) em `dist/` e `dist/portable/` são mantidos entre builds e nunca entram no `.zip`.

- **Sequência completa de Deploy (GitHub Pages + GitHub Release + artefato local):**
  1. Rodar `.\scripts\prepare-release.ps1 -Version X.Y.Z` na branch do PR.
  2. Commitar e rodar `.\scripts\ship.ps1` (valida localmente, abre o PR e **faz merge na `main`**).
     - O merge em `main` dispara automaticamente o deploy do **GitHub Pages** (`.github/workflows/pages.yml`).
  3. Atualizar a `main` local (`git pull --ff-only origin main`).
  4. Criar e enviar a tag anotada `vX.Y.Z` apontando para o commit já mergeado em `main`:
     ```powershell
     git tag -a vX.Y.Z -m "TrainerShift vX.Y.Z"
     git push origin vX.Y.Z
     ```
     - A tag `v*` dispara automaticamente o **GitHub Release** (`.github/workflows/release.yml`), que usa `.\scripts\build-release.ps1 -Version "${{ github.ref_name }}" -CheckTagMatch`.
  5. Recompilar o release local no checkout atualizado de `main` (`.\scripts\build-release.ps1`) para que `dist\` local reflita exatamente a versão publicada.

---

## 3. Verificações obrigatórias antes de abrir/atualizar PR

Sempre executar e garantir 0 erros e 0 avisos. Tudo abaixo roda de uma vez com `.\scripts\check.ps1` (`-SkipRust` / `-SkipWeb` para pular um bloco):

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
node --check web/app.js
node scripts/build-pages.mjs
node --test scripts/test-hud.mjs scripts/test-routes.mjs
node --check _site/site.js
node --check _site/demo/app.js
node --check _site/demo/demo-sim.js
```

Sempre incluir testes automatizados cobrindo edge cases para qualquer bug corrigido ou novo comportamento.

---

## 4. Invariantes técnicos do TrainerShift (não regredir)

- **Escopo:** apenas Simulação + Marcha Virtual (24 marchas) para rolos ANT+ FE-C; modo ERG e rolos somente Bluetooth estão fora de escopo.
- **Potência ANT+ FE-C (Page `0x19`) — anti-*sticky watts*:**
  - Usar `Accumulated Power` (`Δaccum / Δevents`) quando válido em perda de pacotes ou zero instantâneo com energia acumulada (com proteção de wraparound `u16`/`u8` e teto plausível).
  - Nunca introduzir *sticky watts*: se `cadence_rpm == 0`, zerar potência imediatamente; filtro de glitch isolado de `0 W` só pode atuar com `cadence_rpm > 0`, por no máximo 1 pacote / `600 ms`, com cooldown de `3 s` para não inflar oscilações reais.
  - Diferenciar comandos urgentes (`urgent_rev` em `FecTxScheduler`: troca de marcha, inclinação Zwift, fator, peso, limites) de micro-oscilações puras de cadência para evitar flood de `Page 0x33` em 4 Hz.
- **Busca do canal do rolo (`fec_lp_search`):** nunca usar `0xFF` (infinito) na busca em baixa prioridade (`0x63`) do canal FE-C. Isso impede a busca em alta prioridade e, com a cinta ativa, o rolo demora a voltar depois de uma falha curta de sinal.
- **Monitor Cardíaco ANT+ HRM → DirCon BLE (`0x2A37`):**
  - `encode_heart_rate_measurement` deve sinalizar *Sensor Contact Status*: `[0x06, bpm]` para `bpm > 0` e `[0x04, 0x00]` para `bpm == 0`.
  - `dircon.rs` deve notificar imediatamente `[0x04, 0x00]` ao desconectar/zerar o HRM (e manter 1 Hz enquanto inscrito), pois o socket TCP DirCon permanece aberto pelo rolo.
- **Log automático por abertura:**
  - `Bridge::start` deve iniciar automaticamente 1 arquivo `.jsonl` único por abertura em `logs/` (com `flush` imediato em eventos e `raw_power` + `hrm_connected` nas amostras), finalizando com `session_end` ao encerrar.
- **Site GitHub Pages e UI embutida:**
  - O GitHub Pages publica apenas a landing page + prévia simulada (`/demo/`, claramente identificada como simulação sem hardware real). O app real roda localmente via `trainershift.exe` (janela desktop WebView2 ou `127.0.0.1:7878` no `--headless`), mantendo CORS/WS restritos a loopback em `src/web.rs`.
- **Compatibilidade com o nome antigo (ZwiftANT, até a v0.3.0):**
  - Não renomear identificadores que guardam estado do usuário: chaves `zwiftant-*` do `localStorage`, pasta `%LOCALAPPDATA%\ZwiftANT` do WebView2, mutex de instância única e prefixo do ID OpenBikeControl.
  - `AppConfig::load` deve continuar importando `zwift-ant.json` quando `trainershift.json` não existir, sem apagar o original.
- **Privacidade / higiene do repositório:**
  - Nunca commitar `/target/`, `/dist/`, `/_site/`, `/logs/`, `*.jsonl`, `/trainershift.json`, `/zwift-ant.json` ou caminhos pessoais/segredos.
