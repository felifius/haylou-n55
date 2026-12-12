# Haylou N55 — controle pelo PC

Controle do fone **Haylou N55 (Flowbuds)** no Windows. Baseado em [revolutedigital/haylou-s30-pro-windows](https://github.com/revolutedigital/haylou-s30-pro-windows).

**Baixar:** página [*Releases*](https://github.com/felifius/haylou-n55/releases) → `haylou-n55-windows.zip`. Extraia e rode `instalar.bat`. Para remover tudo: `desinstalar.bat`.

App não oficial, feito por um usuário do fone. Não tem ligação com a Haylou.

O que vem:

- `haylou-n55.exe` — fica na bandeja (canto direito da barra de tarefas), mostra um popup quando o fone conecta, inicia com o Windows. Clique no ícone ou `Ctrl+Alt+G` abre o painel.
- **Widget da Xbox Game Bar** (`Win+G` → Widgets → Haylou N55): bateria, ruído, modo jogo e EQ. Fala com o fone através do `haylou-n55.exe` (named pipe `\\.\pipe\HaylouN55`, plano B TCP `127.0.0.1:47555`).
- `n55.exe` — linha de comando (`n55 status`, `n55 anc adaptativo`, `n55 eq grave`, `n55 watch`).
- Equalizador com perfis: os 6 padrões do fone e perfis próprios de 10 faixas (31 Hz a 16 kHz), guardados no PC.

## Estrutura

- `src/` — app em Rust (bandeja, popup, painel, CLI, protocolo, RFCOMM).
- `widget/` — widget da Game Bar (C# UWP, `Microsoft.Gaming.XboxGameBar`).
- `install/` — instalador (`instalar.bat`).
- `python/` — protótipo original em Python usado para descobrir o protocolo.
- `.github/workflows/build.yml` — compila tudo num Windows do GitHub e gera o zip.

## Ponte local (widget ↔ app)

Uma linha de texto ida, uma linha de JSON volta: `state`, `anc 0|1|2|4`, `game 0|1`, `eq padrão|pop|grave|rock|suave|clássico|personalizado`.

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

## Privacy / Privacidade

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.
It only talks to the earbuds over Bluetooth and, on the same PC, to its Game Bar widget (named pipe and `127.0.0.1`).

Este programa não envia nenhuma informação para a internet nem para outros computadores. Ele só fala com o fone por Bluetooth e, no próprio PC, com o widget da Game Bar.

## Code signing policy / Política de assinatura de código

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org) (pending approval).

- Committers and reviewers: [felifius](https://github.com/felifius)
- Approvers: [felifius](https://github.com/felifius)

Only binaries built by the GitHub Actions workflow in this repository from this repository's source are signed, and every release is approved by hand.

## License

MIT, see [LICENSE](LICENSE).
