# ZwiftANT

Aplicativo nativo em **Rust** (binário único para Windows) que conecta um rolo smart trainer **ThinkRider X2Max via ANT+ FE-C** e o apresenta ao **Zwift** (rodando no mesmo PC) como um rolo compatível com **Marcha Virtual nativa**.

## Como funciona

1. **ThinkRider X2Max ⇄ ZwiftANT (100% ANT+ FE-C):**
   - Lê potência, cadência e velocidade do seu rolo pelo dongle **ANT USB Stick 2 / USB-m**.
   - Envia a inclinação/resistência já compensada pela marcha virtual de volta para o X2Max via ANT+ FE-C.
2. **ZwiftANT ⇄ Zwift (Ponte local automática via Direct Connect):**
   - Sem configurar IP, porta ou Bluetooth extra: o ZwiftANT anuncia o rolo automaticamente na rede local (`KICKR CORE 0001`) com FTMS + Cycling Power + Serviço de Marcha Virtual da Zwift.
   - No Zwift, basta parear o rolo que aparece com o ícone de **Wi-Fi / Rede** em Potência, Cadência e Controlável.
3. **Troca de Marchas:**
   - **Zwift Play / Zwift Click pareado no Zwift:** o próprio Zwift mostra a marcha na tela e envia o `GearRatio` para o ZwiftANT.
   - **Teclado / Interface / BLE direto no App:** você também pode trocar marchas com `←`/`→` (`[`/`]`), pelos botões na tela ou conectando o Zwift Play/Click via BLE direto no ZwiftANT.
4. **Fator único de Gear Ratio (`0.75`, `1.00`, `1.25`...):**
   - Não precisa configurar tabela de marchas, peso nem dificuldade (peso e dificuldade vêm automaticamente do Zwift).
   - Basta escolher um fator único (`0.75` mais leve, `1.00` padrão, `1.25` mais pesado) para calibrar todas as 24 marchas na sua marcha física fixa.

## Como executar

```powershell
.\target\release\zwift-ant.exe
```

O **ZwiftANT** abre automaticamente uma **janela desktop nativa moderna** (via WebView2 com estilo Soft-UI / Neumorphism) contendo duas abas:
- **`Cockpit`**: Gauge radial de Marcha Virtual, curva de potência em tempo real (60s), Fator de Gear Ratio (`0.25×`..`4.00×` com presets, slider e valor exato), gravação de treino (`L`), tema Claro/Escuro e status dos dispositivos.
- **`Logs`**: Logs completos em tempo real (ANT+, Bonjour/DirCon, Zwift, BLE) com filtros e busca.

Modos alternativos de execução:

```powershell
# Interface no terminal (TUI clássica)
.\target\release\zwift-ant.exe --tui

# Modo texto simples no terminal + interface Web em http://127.0.0.1:7878
.\target\release\zwift-ant.exe --headless
```

## Testes

```powershell
cargo test
```
