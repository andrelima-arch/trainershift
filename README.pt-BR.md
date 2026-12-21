# ZwiftANT

[Read in English](README.md) · [Baixar `zwift-ant.exe`](https://github.com/andrelima-arch/zwift-ant/releases/latest) · [Prévia Simulada](https://andrelima-arch.github.io/zwift-ant/demo/)

Use as **24 marchas virtuais nativas do Zwift** em qualquer **smart trainer ANT+ FE-C** no Windows — executável único portátil, 100% local, sem instalador.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/cockpit-pt-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/cockpit-pt-light.png">
    <img alt="Cockpit Desktop do ZwiftANT" src="docs/images/cockpit-pt-light.png" width="100%">
  </picture>
</p>

## O que você precisa

- **Windows 10 / 11 (64 bits)** rodando o Zwift no mesmo PC
- **Dongle ANT+ USB** (`USB Stick 2` ou `USB-m`, funciona com o driver oficial `libusb0` ou WinUSB/Zadig)
- **Qualquer smart trainer ANT+ FE-C** (+ monitor cardíaco ANT+ opcional)
- **Zwift Play / Zwift Click** (opcional — também dá para trocar marchas pelo teclado, controle remoto, gamepad ou na tela)

> **Escopo:** Simulação + 24 Marchas Virtuais para rolos ANT+ FE-C. Modo ERG (watts fixos) e rolos somente Bluetooth não são suportados.

## Como usar (3 passos)

1. **Baixe e abra:** coloque o [`zwift-ant.exe`](https://github.com/andrelima-arch/zwift-ant/releases/latest) em uma pasta própria (ex.: `C:\ZwiftANT\`), plugue o dongle ANT+ USB, dê duplo clique no `zwift-ant.exe` e dê algumas pedaladas até **ANT+ USB** e **Smart Trainer FE-C** ficarem verdes.
   - *Aviso do Windows SmartScreen:* binário open-source sem assinatura paga — clique em **Mais informações → Executar assim mesmo** (ou confira `SHA256SUMS.txt`).
2. **Pareie no Zwift:** em **Dispositivos Pareados**, escolha **`KICKR CORE 0001`** com ícone de **Wi-Fi / Rede** em **Potência**, **Cadência** e **Controlável** (e opcionalmente **Cardíaco**). Pareie o **Zwift Play / Click** direto em **Controles** no Zwift.
3. **Pedale e troque marchas:** use as marchas `1–24` no Zwift Play / Click (ou `←` / `→`). Deixe a corrente em uma marcha física silenciosa e ajuste o **Fator de Gear Ratio** (`0.25×`–`4.00×`) até a marcha `11` ficar neutra no plano.

---

### HUD opcional no Windows

Em **Configurações → Percurso · HUD**, ative Mapa, Altimetria e Subida separadamente. Expanda as opções de cada painel para escolher campos, tamanho, opacidade e zoom do mapa. Clique em **Mostrar HUD** e arraste cada janela com a posição destravada. As preferências são automáticas. Para testar sem pedalar, escolha **Reprodução** e o número de um log antigo com checkpoints. A reprodução roda a 10× apenas nesses painéis. Volte para **Ao vivo** para acompanhar o pedal.

Os painéis leem o log do próprio Zwift: `%LOCALAPPDATA%/Zwift/logs` nas versões atuais ou `Documentos/Zwift/Logs` nas antigas (vale o mais recente), além dos nove logs anteriores para reprodução. Para outro local, defina `ZWIFTANT_ZWIFT_DIR` com a pasta que contém `Logs`. A rota é reconhecida quando você a escolhe no Zwift (pelo hash da rota), então os painéis já a mostram no lead-in; o checkpoint 1 é a largada e as voltas são contadas. Entre checkpoints, a posição ao vivo segue um modelo de potência calibrado pelo espaçamento real dos checkpoints. Desvios, paradas e vácuo ainda podem afetar a precisão. Uma rota reconhecida continua na tela quando você para e some ao terminar o pedal. Se você troca de rota no meio do pedal, entra junto de outro ciclista ou a rota é desligada (numa meia-volta, por exemplo), os painéis acompanham na hora, mostram "A caminho da rota" em vez de lead-in e passam para a rota cujos checkpoints começarem a chegar. Ao entrar num pace partner (ou em outro ciclista) de outra rota, a nova rota e a sua posição nela aparecem na hora, a partir do checkpoint que o Zwift registra na entrada. Inclinação e ganho vêm do perfil offline de [zwift-data 2.2.1](https://github.com/andipaetzold/zwift-data) (MIT), incluindo KOMs nomeadas como o Alpe du Zwift. Fora de subida, o painel Subida mostra os próximos 500 m e sugere a marcha virtual que mantém sua cadência alvo (padrão 90 rpm, ajustável) na potência atual. As demais subidas precisam de pelo menos 250 m, 10 m de ganho e média de 2%. Rotas sem perfil ainda mostram distância e ganho total vindos do log do Zwift. A leitura independe da imagem do jogo e não envia comandos ao rolo.

No cartão de telemetria, clique em **Mostrar HUD**. Arraste a barra ou o painel compacto pelo corpo das métricas. Em **Configurações → HUD**, escolha o formato, as métricas e a opacidade. Ative **Travar posição** para passar os cliques ao jogo. Desative para mover novamente.

O HUD continua visível ao minimizar o ZwiftANT. **Ocultar HUD** encerra a janela e a conexão de leitura. Ao mostrar novamente na mesma sessão, o HUD retorna à última posição.

Se a tela cheia exclusiva cobrir o HUD, use o modo janela ou janela sem bordas. Métricas de sensores pareados diretamente com o MyWhoosh podem ficar indisponíveis no ZwiftANT.

## Mais detalhes

<details>
<summary><strong>Guia visual, arquitetura e temas</strong></summary>

### Arquitetura

O ZwiftANT lê seu rolo ANT+ FE-C (e cinta ANT+ HRM opcional no Canal 1) via USB, converte a marcha virtual + inclinação da pista em resistência para o rolo e anuncia um rolo Direct Connect local (`_wahoo-fitness-tnp._tcp.local.`) para o Zwift.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/architecture-pt-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/architecture-pt-light.svg">
    <img alt="Arquitetura do ZwiftANT" src="docs/images/architecture-pt-light.svg" width="100%">
  </picture>
</p>

### Telas passo a passo

| Passo 1 — Abrir e conferir ANT+ | Passo 2 — Parear via Wi-Fi no Zwift |
| :---: | :---: |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/tutorial-step1-pt-dark.png"><source media="(prefers-color-scheme: light)" srcset="docs/images/tutorial-step1-pt-light.png"><img alt="Passo 1" src="docs/images/tutorial-step1-pt-light.png" width="100%"></picture> | <img alt="Passo 2" src="docs/images/tutorial-step2-pt.svg" width="100%"> |

| Passo 3 — Trocar marchas e calibrar | Temas Claro e Escuro |
| :---: | :---: |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/tutorial-step3-pt-dark.png"><source media="(prefers-color-scheme: light)" srcset="docs/images/tutorial-step3-pt-light.png"><img alt="Passo 3" src="docs/images/tutorial-step3-pt-light.png" width="100%"></picture> | <img alt="Tema Escuro" src="docs/images/cockpit-pt-dark.png" width="100%"> |

</details>

<details>
<summary><strong>Configurações, logs automáticos e modos avançados</strong></summary>

- **Pasta portátil:** `zwift-ant.json` e `logs/` ficam salvos na mesma pasta do `zwift-ant.exe`.
- **Zonas de treino (Configurações):** informe o FTP e a FC máxima para colorir a potência (as seis zonas do Zwift, pela média de 3 s para não piscar) e a frequência cardíaca (cinco zonas) no HUD e no cockpit, com um selo Z1–Z6. 0 desliga. Se o log do Zwift tiver o seu FTP, as Configurações oferecem usá-lo.
- **Saúde do sinal (aba Logs):** perda de pacotes ANT+ e taxa recebida do rolo e da cinta cardíaca nos últimos 30 s, quanto o rolo demora para confirmar comandos (e trocas de marcha ou inclinação) e quantas vezes os filtros de potência atuaram (0 W isolado segurado, potência recuperada pela energia acumulada, buffer congelado zerado). O cartão Dispositivos mostra a mesma qualidade num selo.
- **Log automático por abertura:** cada execução grava automaticamente `logs/treino_AAAAMMDD_HHMMSS.jsonl` (atalho `L` para parar ou iniciar novo arquivo).
- **Configurações (⚙️ ou `,`):**
  - `min_grade_pct` / `max_grade_pct` (aplicado em tempo real; padrão `-10%` a `+16%`)
  - `preferred_ant_device_id` / `preferred_hrm_device_id` (`0` = automático; aplica ao reiniciar)
  - `advertised_name` (padrão `"KICKR CORE 0001"`; aplica ao reiniciar)
  - `global_shift` (aplicado em tempo real): troca de marcha com o Zwift ou MyWhoosh em primeiro plano. Por padrão `]` / `[`, ou qualquer tecla que você pressionar nas Configurações (passador de slides e controle de mídia também servem), e RB / LB num gamepad compatível com Xbox (XInput). As teclas de marcha só deixam de chegar ao jogo quando trocam a marcha; nos outros programas digitam normalmente. Os botões do gamepad continuam chegando ao jogo.
  - Veja [`zwift-ant.example.json`](zwift-ant.example.json) para referência completa.
- **Modos de execução:**
  ```powershell
  .\zwift-ant.exe            # Padrão: janela desktop nativa (WebView2)
  .\zwift-ant.exe --tui      # Interface no terminal (TUI)
  .\zwift-ant.exe --headless # Logs no terminal + interface local em http://127.0.0.1:7878
  ```

</details>

<details>
<summary><strong>Compilar do código-fonte e releases (desenvolvedores)</strong></summary>

Requer [Rust](https://rustup.rs/) (edition 2024, target MSVC no Windows):

```powershell
# Rodar testes e clippy
cargo test
cargo clippy --all-targets -- -D warnings

# Gerar release padronizado em dist/ (zwift-ant.exe, portable/, .zip, SHA256SUMS.txt)
.\scripts\build-release.ps1
```

</details>

---

**Licença:** [GNU GPLv3](LICENSE) · Projeto independente da comunidade, sem vínculo com Zwift, Wahoo Fitness, Garmin ou ANT+.
