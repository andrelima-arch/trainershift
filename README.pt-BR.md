# ZwiftANT

[Read in English](README.md)

Aplicativo nativo em **Rust** (binário único para Windows) que conecta qualquer **smart trainer ANT+ FE-C** (e opcionalmente um monitor cardíaco ANT+ HRM) ao **Zwift** rodando no mesmo PC, habilitando **Marcha Virtual nativa** via Direct Connect.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/cockpit-pt-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/cockpit-pt-light.png">
    <img alt="Interface Desktop do ZwiftANT — Cockpit de Marcha Virtual" src="docs/images/cockpit-pt-light.png" width="100%">
  </picture>
</p>

## Como funciona

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/architecture-pt-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/architecture-pt-light.svg">
    <img alt="Arquitetura do ZwiftANT — ANT+ FE-C para Zwift Direct Connect" src="docs/images/architecture-pt-light.svg" width="100%">
  </picture>
</p>

1. **Smart Trainer ⇄ ZwiftANT (ANT+ FE-C via dongle USB):**
   - Lê potência, cadência e velocidade de qualquer rolo compatível com **ANT+ FE-C** (Device Type `17`) usando um **ANT USB Stick 2 / USB-m**.
   - Opcionalmente lê um **Monitor Cardíaco ANT+ HRM** (Canal 1) no mesmo dongle e repassa os batimentos para o Zwift.
   - Calcula a inclinação/resistência equivalente para a marcha virtual ativa e envia de volta ao rolo via ANT+ FE-C (`Page 0x33` Track Resistance ou `Page 0x30` Basic Resistance).
2. **ZwiftANT ⇄ Zwift (Direct Connect local automático / mDNS):**
   - Anuncia automaticamente o rolo na rede local (`KICKR CORE 0001` por padrão) via mDNS (`Bonjour/dnssd.dll` ou `mdns-sd`) com FTMS, Cycling Power, Heart Rate e o Serviço de Marcha Virtual do Zwift.
   - No Zwift, basta parear o rolo com ícone de **Wi-Fi / Rede** em Potência, Cadência e Controlável.
3. **Troca de marchas:**
   - **Zwift Play / Zwift Click pareado direto no Zwift (recomendado):** o próprio Zwift exibe a marcha no HUD e envia o `GearRatio` ao ZwiftANT via rede, mantendo direção, freio e menus funcionando.
   - **Teclado / Interface / BLE opcional:** troque marchas com `←`/`→` (`[`/`]`), pelos botões da tela ou conectando o Zwift Play/Click via BLE direto no ZwiftANT (útil para outros apps sem suporte nativo).
4. **Fator único de Gear Ratio (`0.25×` .. `4.00×`):**
   - Calibra todas as 24 marchas virtuais para a marcha física em que a corrente da sua bike está (`0.75×` mais leve, `1.00×` neutro, `1.25×` mais pesado).
   - Peso do ciclista/bike e inclinação da pista sincronizam automaticamente com o Zwift (com opção de fixar o peso manualmente).

## Escopo e limitações atuais

- **Sistema operacional:** Windows 10 / 11 (janela desktop nativa via WebView2, além de modos TUI e headless web).
- **Rolos suportados:** qualquer smart trainer **ANT+ FE-C** com dongle ANT+ USB (`0x0FCF:0x1008` / `0x1009`). Rolos somente Bluetooth (sem ANT+ FE-C) não são suportados.
- **Apenas Simulação + Marcha Virtual:** modo ERG (treinos estruturados por watts fixos) não é ativado.

## Tutorial Passo a Passo

### Passo 1 — Baixar, plugar o ANT+ e abrir o ZwiftANT

1. Baixe o `zwift-ant.exe` na página de [Releases](https://github.com/andrelima-arch/zwift-ant/releases) e coloque-o em uma **pasta própria** (por exemplo `C:\ZwiftANT\`). O app é **portátil**: salva `zwift-ant.json` e `logs/` dentro dessa pasta.
2. Plugue seu **dongle ANT+ USB** (funciona com o driver oficial `libusb0` ou WinUSB via Zadig) e verifique se o **Bonjour** está instalado (o próprio Zwift já instala no Windows; `mdns-sd` atua como fallback).
3. Execute o `zwift-ant.exe` e dê algumas pedaladas para acordar o rolo. Confira se **ANT+ USB** e **Smart Trainer FE-C** ficaram verdes e se **Zwift (Wi-Fi / Rede)** está pronto para parear (`Pareie "KICKR CORE 0001"`).
   - Quer testar sem subir na bike? Ative a chave **Simulador**.

> **Aviso do Windows SmartScreen:** por ser um executável sem assinatura digital comercial, o Windows pode exibir "Editor desconhecido" na primeira execução. Clique em **Mais informações → Executar assim mesmo**, ou compile direto do código-fonte abaixo.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/tutorial-step1-pt-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/tutorial-step1-pt-light.png">
    <img alt="Passo 1 — Confira ANT+ USB, Smart Trainer FE-C e status do Direct Connect" src="docs/images/tutorial-step1-pt-light.png" width="100%">
  </picture>
</p>

### Passo 2 — Parear o rolo de rede dentro do Zwift

Abra o **Zwift** e acesse a tela **Dispositivos Pareados (Paired Devices)**:
- Selecione **`KICKR CORE 0001`** com o ícone de **Wi-Fi / Rede** (Direct Connect) em **Potência (Power)**, **Cadência (Cadence)** e **Controlável (Resistance)** (e opcionalmente em **Freq. Cardíaca** se usar cinta ANT+ HRM).
- Em **Controles (Controls)**, pareie o **Zwift Play / Zwift Click** diretamente no Zwift via Bluetooth para manter direção, freio, menus e o HUD nativo de marchas funcionando.

<p align="center">
  <img alt="Passo 2 — Pareie KICKR CORE 0001 via Wi-Fi / Rede e o Zwift Play em Controles" src="docs/images/tutorial-step2-pt.svg" width="100%">
</p>

### Passo 3 — Trocar marchas virtuais e calibrar o Fator de Gear Ratio

Após parear, o selo no topo fica verde (**Marcha Virtual Ativa**):
1. **Troque as marchas (1–24):** use o **Zwift Play / Zwift Click** no jogo (recomendado), ou as teclas `←` / `→` (`[` / `]`) e os botões `−` / `+` na tela.
2. **Calibre o Fator de Gear Ratio (`0.25×`–`4.00×`):** deixe a corrente da sua bike em uma marcha física silenciosa/alinhada e ajuste o fator (`0.75×` mais leve, `1.00×` neutro, `1.25×` mais pesado, ou valor customizado) para que a marcha 11 fique neutra no plano.
3. **Acompanhe a resistência ao vivo:** o ZwiftANT sincroniza inclinação e peso direto do Zwift e envia `Pista Zwift + Ajuste Marcha = Alvo Rolo` em tempo real ao seu rolo FE-C.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/tutorial-step3-pt-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/tutorial-step3-pt-light.png">
    <img alt="Passo 3 — Troque entre 24 marchas virtuais, calibre o Fator de Gear Ratio e acompanhe a resistência" src="docs/images/tutorial-step3-pt-light.png" width="100%">
  </picture>
</p>

### Modos de execução

```powershell
# Padrão: janela desktop nativa (WebView2) com seletor de idioma EN / PT
.\zwift-ant.exe

# Interface no terminal (TUI)
.\zwift-ant.exe --tui

# Modo texto no terminal + interface Web em http://127.0.0.1:7878
.\zwift-ant.exe --headless
```

### Temas Claro e Escuro

A interface desktop e web conta com alternância de tema **Claro / Escuro** e seletor de idioma **EN / PT**:

| Tema Claro | Tema Escuro |
| :---: | :---: |
| ![ZwiftANT Tema Claro](docs/images/cockpit-pt-light.png) | ![ZwiftANT Tema Escuro](docs/images/cockpit-pt-dark.png) |

## Configuração (`zwift-ant.json`)

Criado automaticamente na pasta do executável ao alterar opções (veja [`zwift-ant.example.json`](zwift-ant.example.json)).

Você pode ajustar diretamente no botão **Configurações (⚙️)** da interface (ou editar o `zwift-ant.json` manualmente):
- `min_grade_pct` / `max_grade_pct`: limites de inclinação enviados ao rolo FE-C (padrão `-10.0` a `16.0`, faixa aceita `-25.0..=0.0` e `2.0..=30.0`, com presets rápidos para rolos de 7% / 12% / 16% / 20% / 25%). Aplicados **em tempo real**, sem reiniciar.
- `preferred_ant_device_id` / `preferred_hrm_device_id`: fixa um ID ANT+ específico (`0` = detecção automática; aplica ao reiniciar).
- `advertised_name`: nome anunciado via Direct Connect (`"KICKR CORE 0001"` por padrão; aplica ao reiniciar).

## Compilando do código-fonte

Requer o [Rust](https://rustup.rs/) (edition 2024, target MSVC no Windows):

```powershell
# Empacotamento padronizado de release (testes + build release + pasta portátil + .zip + SHA256SUMS.txt)
.\scripts\build-release.ps1
```

Os arquivos ficam em `dist\` (`dist\zwift-ant.exe`, `dist\portable\`, `dist\zwift-ant-v<versão>-windows-x64.zip` e `dist\SHA256SUMS.txt`). Se preferir, também é possível rodar `cargo build --release` direto (`target\release\zwift-ant.exe`).

## Aviso legal

O ZwiftANT é um projeto independente da comunidade, sem afiliação, patrocínio ou vínculo com Zwift, Wahoo Fitness, Garmin ou ANT+. Todas as marcas citadas pertencem aos seus respectivos proprietários.

## Licença

Distribuído sob a **GNU General Public License v3.0 (GPLv3)** — veja [`LICENSE`](LICENSE).
