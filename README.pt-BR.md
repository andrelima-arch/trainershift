# TrainerShift

**Marcha virtual fácil para rolos ANT+ FE-C. Funciona com o Zwift.** *(antigo ZwiftANT)*

[Read in English](README.md) · [Baixar `trainershift.exe`](https://github.com/andrelima-arch/trainershift/releases/latest) · [Prévia Simulada](https://andrelima-arch.github.io/trainershift/demo/)

Use as **24 marchas virtuais nativas do Zwift** em qualquer **smart trainer ANT+ FE-C** no Windows — executável único portátil, 100% local, sem instalador.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/cockpit-pt-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/cockpit-pt-light.png">
    <img alt="Cockpit Desktop do TrainerShift" src="docs/images/cockpit-pt-light.png" width="100%">
  </picture>
</p>

## O que você precisa

- **Windows 10 / 11 (64 bits)** rodando o Zwift no mesmo PC
- **Dongle ANT+ USB** (`USB Stick 2` ou `USB-m`, funciona com o driver oficial `libusb0` ou WinUSB/Zadig)
- **Qualquer smart trainer ANT+ FE-C** (+ monitor cardíaco ANT+ opcional)
- **Zwift Play / Zwift Click** (opcional — também dá para trocar marchas pelo teclado, controle remoto, gamepad ou na tela)

> **Escopo:** Simulação + 24 Marchas Virtuais para rolos ANT+ FE-C. Modo ERG (watts fixos) e rolos somente Bluetooth não são suportados.

## O que você ganha

- **24 marchas virtuais num rolo ANT+:** o TrainerShift aparece no Zwift como um rolo Wi-Fi e transforma marcha + inclinação da pista em resistência no rolo.
- **Troque marcha do seu jeito:** Zwift Play / Click no jogo, os botões na tela ou, com o Zwift em primeiro plano, `]` / `[`, um passador de slides ou um controle (RB / LB).
- **HUD no Windows:** barra de métricas e painéis de Mapa, Altimetria e Subida que acompanham a sua rota no Zwift, com as subidas.
- **Zonas de treino:** potência e frequência cardíaca coloridas por zona, como num ciclocomputador.
- **Saúde do sinal:** perda de pacotes ANT+, tempo de resposta do rolo e filtros de potência num relance.
- **Log automático** de cada sessão, 100% local.

## Como usar (3 passos)

1. **Baixe e abra:** coloque o [`trainershift.exe`](https://github.com/andrelima-arch/trainershift/releases/latest) em uma pasta própria (ex.: `C:\TrainerShift\`), plugue o dongle ANT+ USB, dê duplo clique no `trainershift.exe` e dê algumas pedaladas até **ANT+ USB** e **Smart Trainer FE-C** ficarem verdes.
   - *Aviso do Windows SmartScreen:* binário open-source sem assinatura paga — clique em **Mais informações → Executar assim mesmo** (ou confira `SHA256SUMS.txt`).
2. **Pareie no Zwift:** em **Dispositivos Pareados**, escolha **`KICKR CORE 0001`** com ícone de **Wi-Fi / Rede** em **Potência**, **Cadência** e **Controlável** (e opcionalmente **Cardíaco**). Pareie o **Zwift Play / Click** direto em **Controles** no Zwift.
3. **Pedale e troque marchas:** use as marchas `1–24` no Zwift Play / Click, `←` / `→` na janela do TrainerShift ou `]` / `[` com o Zwift em primeiro plano. Deixe a corrente em uma marcha física silenciosa e ajuste o **Fator de Gear Ratio** (`0.25×`–`4.00×`) até a marcha `11` ficar neutra no plano.

---

## HUD e painéis de percurso no Windows

<p align="center">
  <img alt="Barra do HUD do TrainerShift com os painéis de Mapa, Altimetria e Subida no Road to Sky" src="docs/images/hud-pt.png" width="100%">
</p>

- **Barra de métricas:** potência, cadência, frequência cardíaca, marcha, inclinação e W/kg. No cartão de telemetria, clique em **Mostrar HUD** e escolha o formato, as métricas e a opacidade em **Configurações → HUD**. Com as zonas de treino ligadas, potência, W/kg e FC ficam na cor da zona.
- **Painéis de percurso:** ative **Mapa**, **Altimetria** e **Subida** separadamente em **Configurações → Percurso · HUD**. Expanda as opções de cada painel para escolher campos, tamanho, opacidade e zoom do mapa.
- **Posição:** arraste a barra ou qualquer painel. **Travar posição** passa os cliques ao jogo. O HUD continua visível ao minimizar o TrainerShift, **Ocultar HUD** o fecha e, ao mostrar de novo na mesma sessão, ele volta à última posição. As preferências são salvas automaticamente.
- Se a tela cheia exclusiva cobrir o HUD, use o modo janela ou janela sem bordas. Métricas de sensores pareados diretamente com o MyWhoosh podem ficar indisponíveis no TrainerShift.

<details>
<summary><strong>Como a rota e as subidas são reconhecidas</strong></summary>

- **Fonte:** o log do próprio Zwift, em `%LOCALAPPDATA%/Zwift/logs` nas versões atuais ou `Documentos/Zwift/Logs` nas antigas (vale o mais recente). Para outro local, defina `TRAINERSHIFT_ZWIFT_DIR` com a pasta que contém `Logs`. Nada de captura de tela nem comandos ao rolo.
- **Rota:** reconhecida quando você a escolhe no Zwift (pelo hash da rota), então os painéis já a mostram no lead-in. O checkpoint 1 é a largada e as voltas são contadas. Uma rota reconhecida continua na tela quando você para e some ao terminar o pedal.
- **Posição:** entre checkpoints, um modelo de potência calibrado pelo espaçamento real dos checkpoints. Desvios, paradas e vácuo ainda podem afetar a precisão.
- **Troca de rota:** se você troca de rota no meio do pedal, entra junto de outro ciclista ou a rota é desligada (numa meia-volta, por exemplo), os painéis acompanham na hora, mostram "A caminho da rota" em vez de lead-in e passam para a rota cujos checkpoints começarem a chegar. Ao entrar num pace partner (ou em outro ciclista) de outra rota, a nova rota e a sua posição nela aparecem na hora, a partir do checkpoint que o Zwift registra na entrada.
- **Subidas:** inclinação e ganho vêm do perfil offline de [zwift-data 2.2.1](https://github.com/andipaetzold/zwift-data) (MIT), incluindo KOMs nomeadas como o Alpe du Zwift. As demais subidas precisam de pelo menos 250 m, 10 m de ganho e média de 2%. Fora de subida, o painel Subida mostra os próximos 500 m e sugere a marcha virtual que mantém sua cadência alvo (padrão 90 rpm, ajustável) na potência atual. Rotas sem perfil ainda mostram distância e ganho total vindos do log do Zwift.
- **Reprodução:** para testar um pedal anterior, escolha **Reprodução** e um log antigo (até nove) com checkpoints. Roda a 10× apenas nos painéis de percurso; volte para **Ao vivo** para acompanhar o pedal.

</details>

## Zonas de treino

Em **Configurações → Zonas de treino**, informe o **FTP** e a **FC máxima** (0 desliga cada um). Se o log do Zwift tiver o seu FTP, as Configurações oferecem usá-lo.

| Zona | Potência (% do FTP) | Frequência cardíaca (% da FC máx.) |
| :---: | :---: | :---: |
| Z1 | < 60 | < 60 |
| Z2 | 60–75 | 60–69 |
| Z3 | 76–89 | 70–79 |
| Z4 | 90–104 | 80–89 |
| Z5 | 105–118 | ≥ 90 |
| Z6 | ≥ 119 | — |

A potência usa as seis zonas do Zwift, pela média de 3 s, para a cor não piscar. No cockpit os cards ganham uma barra colorida e um selo `Z1`–`Z6`; no HUD o próprio número fica na cor da zona.

## Saúde do sinal

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/signal-pt-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/signal-pt-light.png">
    <img alt="Painel de saúde do sinal" src="docs/images/signal-pt-light.png" width="100%">
  </picture>
</p>

A aba **Logs** mostra, nos últimos 30 s, a perda de pacotes ANT+ e a taxa recebida do rolo e da cinta cardíaca, quanto o rolo demora para confirmar comandos (e trocas de marcha ou inclinação) e quantas vezes os filtros de potência atuaram (0 W isolado segurado, potência recuperada pela energia acumulada, buffer congelado zerado). O cartão Dispositivos mostra a mesma qualidade num selo.

## Mais detalhes

<details>
<summary><strong>Guia visual, arquitetura e temas</strong></summary>

### Arquitetura

O TrainerShift lê seu rolo ANT+ FE-C (e cinta ANT+ HRM opcional no Canal 1) via USB, converte a marcha virtual + inclinação da pista em resistência para o rolo e anuncia um rolo Direct Connect local (`_wahoo-fitness-tnp._tcp.local.`) para o Zwift.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/architecture-pt-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/architecture-pt-light.svg">
    <img alt="Arquitetura do TrainerShift" src="docs/images/architecture-pt-light.svg" width="100%">
  </picture>
</p>

### Telas passo a passo

| Passo 1 — Abrir e conferir ANT+ | Passo 2 — Parear via Wi-Fi no Zwift |
| :---: | :---: |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/tutorial-step1-pt-dark.png"><source media="(prefers-color-scheme: light)" srcset="docs/images/tutorial-step1-pt-light.png"><img alt="Passo 1" src="docs/images/tutorial-step1-pt-light.png" width="100%"></picture> | <img alt="Passo 2" src="docs/images/tutorial-step2-pt.svg" width="100%"> |

| Passo 3 — Marchas, calibragem e zonas | Temas Claro e Escuro |
| :---: | :---: |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/tutorial-step3-pt-dark.png"><source media="(prefers-color-scheme: light)" srcset="docs/images/tutorial-step3-pt-light.png"><img alt="Passo 3" src="docs/images/tutorial-step3-pt-light.png" width="100%"></picture> | <img alt="Tema Escuro" src="docs/images/cockpit-pt-dark.png" width="100%"> |

</details>

<details>
<summary><strong>Configurações, logs automáticos e modos avançados</strong></summary>

- **Pasta portátil:** `trainershift.json` e `logs/` ficam salvos na mesma pasta do `trainershift.exe`.
- **Vindo do ZwiftANT (v0.3.0 ou anterior):** coloque o `trainershift.exe` na mesma pasta do antigo `zwift-ant.exe`. As configurações do `zwift-ant.json` são importadas na primeira abertura e a pasta `logs/` continua valendo; depois pode apagar o `.exe` antigo.
- **Log automático por abertura:** cada execução grava automaticamente `logs/treino_AAAAMMDD_HHMMSS.jsonl` (atalho `L` para parar ou iniciar novo arquivo).
- **Configurações (⚙️ ou `,`):**
  - `min_grade_pct` / `max_grade_pct` (aplicado em tempo real; padrão `-10%` a `+16%`)
  - `preferred_ant_device_id` / `preferred_hrm_device_id` (`0` = automático; aplica ao reiniciar)
  - `advertised_name` (padrão `"KICKR CORE 0001"`; aplica ao reiniciar)
  - `global_shift` (aplicado em tempo real): troca de marcha com o Zwift ou MyWhoosh em primeiro plano. Por padrão `]` / `[`, ou qualquer tecla que você pressionar nas Configurações (passador de slides e controle de mídia também servem), e RB / LB num gamepad compatível com Xbox (XInput). As teclas de marcha só deixam de chegar ao jogo quando trocam a marcha; nos outros programas digitam normalmente. Os botões do gamepad continuam chegando ao jogo.
  - Veja [`trainershift.example.json`](trainershift.example.json) para referência completa.
- **Modos de execução:**
  ```powershell
  .\trainershift.exe            # Padrão: janela desktop nativa (WebView2)
  .\trainershift.exe --tui      # Interface no terminal (TUI)
  .\trainershift.exe --headless # Logs no terminal + interface local em http://127.0.0.1:7878
  ```

</details>

<details>
<summary><strong>Compilar do código-fonte e releases (desenvolvedores)</strong></summary>

Requer [Rust](https://rustup.rs/) (edition 2024, target MSVC no Windows):

```powershell
# Rodar testes e clippy
cargo test
cargo clippy --all-targets -- -D warnings

# Atualizar as imagens do README a partir da prévia simulada (Chrome ou Edge sem janela)
node scripts/build-pages.mjs
node scripts/capture-docs.mjs

# Gerar release padronizado em dist/ (trainershift.exe, portable/, .zip, SHA256SUMS.txt)
.\scripts\build-release.ps1
```

</details>

---

**Licença:** [GNU GPLv3](LICENSE) · Projeto independente da comunidade, sem vínculo com Zwift, Wahoo Fitness, Garmin ou ANT+.
