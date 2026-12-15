# ZwiftANT

[Read in English](README.md)

Aplicativo nativo em **Rust** (binário único para Windows) que conecta qualquer **smart trainer ANT+ FE-C** (e opcionalmente um monitor cardíaco ANT+ HRM) ao **Zwift** rodando no mesmo PC, habilitando **Marcha Virtual nativa** via Direct Connect.

## Como funciona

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

## Como usar (executável pronto)

1. Baixe o `zwift-ant.exe` na página de [Releases](https://github.com/andrelima-arch/zwift-ant/releases).
2. Coloque o `zwift-ant.exe` em uma **pasta própria** (por exemplo `C:\ZwiftANT\`). O app é **portátil**: salva `zwift-ant.json` e `logs/` dentro da própria pasta, sem espalhar arquivos pelo PC.
3. Plugue o dongle ANT+ USB (funciona com o driver oficial `libusb0` ou WinUSB via Zadig).
4. Certifique-se de que o **Bonjour** está instalado (o próprio Zwift já instala no Windows; `mdns-sd` atua como fallback).
5. Execute o `zwift-ant.exe` e pareie o rolo de rede dentro do Zwift.

> **Aviso do Windows SmartScreen:** por ser um executável sem assinatura digital comercial, o Windows pode exibir "Editor desconhecido" na primeira execução. Clique em **Mais informações → Executar assim mesmo**, ou compile direto do código-fonte abaixo.

### Modos de execução

```powershell
# Padrão: janela desktop nativa (WebView2) com seletor de idioma PT / EN
.\zwift-ant.exe

# Interface no terminal (TUI)
.\zwift-ant.exe --tui

# Modo texto no terminal + interface Web em http://127.0.0.1:7878
.\zwift-ant.exe --headless
```

Você pode ativar o **Simulador** na tela para testar toda a ponte com o Zwift sem subir na bike.

## Configuração (`zwift-ant.json`)

Criado automaticamente na pasta do executável ao alterar opções (veja [`zwift-ant.example.json`](zwift-ant.example.json)).

Campos que podem ser ajustados manualmente se necessário:
- `min_grade_pct` / `max_grade_pct`: limites de inclinação enviados ao rolo FE-C (padrão `-10.0` a `16.0`, faixa aceita `-25.0..=0.0` e `2.0..=30.0`). Ajuste conforme a inclinação máxima do seu rolo.
- `preferred_ant_device_id` / `preferred_hrm_device_id`: fixa um ID ANT+ específico (`0` = detecção automática).
- `advertised_name`: nome anunciado via Direct Connect (`"KICKR CORE 0001"` por padrão).

## Compilando do código-fonte

Requer o [Rust](https://rustup.rs/) (edition 2024, target MSVC no Windows):

```powershell
cargo test
cargo build --release
```

O executável compilado fica em `target\release\zwift-ant.exe`.

## Aviso legal

O ZwiftANT é um projeto independente da comunidade, sem afiliação, patrocínio ou vínculo com Zwift, Wahoo Fitness, Garmin ou ANT+. Todas as marcas citadas pertencem aos seus respectivos proprietários.

## Licença

Distribuído sob a **GNU General Public License v3.0 (GPLv3)** — veja [`LICENSE`](LICENSE).
