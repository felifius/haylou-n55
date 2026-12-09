# Haylou N55 — controle pelo PC (Rust)

Reescrita em Rust do protótipo em Python. Dois executáveis, sem instalar nada:

- `haylou-n55.exe` — a janela (bateria, ANC/Adaptativo/Transparência/Desligado, Game Mode, EQ)
- `n55.exe` — linha de comando (`n55 status`, `n55 anc adaptativo`, `n55 eq grave`, `n55 watch`)

## Protocolo (confirmado no N55 em 09/12/2026)
- Bluetooth clássico, RFCOMM **canal 11**: protocolo HOP da Haylou (o mesmo do S30 Pro).
- RFCOMM **canal 10**: Google Fast Pair Message Stream (bateria esquerda/direita/estojo, firmware).
- ANC (`attr 04`): 0 desligado, 1 ANC, 2 transparência, 4 adaptativo.
- EQ: o valor escrito e o valor lido são diferentes; ver `EQ_PRESETS` em `src/protocol.rs`.
- O endereço do fone vem do Windows (`Get-PnpDevice`, `DEV_xxxxxxxxxxxx`) e fica salvo em `%APPDATA%\haylou-n55\mac.txt`.

## Compilar
```
cargo test
cargo build --release                     # no Windows
cargo build --release --target x86_64-pc-windows-gnu   # do Linux, com mingw-w64
```
