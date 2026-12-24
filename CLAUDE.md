# Haylou N55 — notas para o Claude

App não oficial para controlar o fone Haylou N55 no Windows. Visão geral, estrutura e ponte do widget: `README.md`. Constantes do protocolo: `src/protocol.rs`.

## Como o Felipe trabalha

- Escreva para ele em português. Ele usa Windows (`cmd`, `py`).
- Builds no GitHub só quando realmente precisar: o CI compila apenas com `[build]` na mensagem do commit (ou disparo manual). Antes, mande um guia de teste que use a versão já instalada (skill `guia-de-teste`). Para gerar a versão: skill `gerar-build`.
- Não adicione atalhos de teclado (ele não quer). Só existe `Ctrl+Alt+G` para o painel.
- Visual: aparência nativa do Windows/Xbox Game Bar, nada que pareça "feito por IA". Prefere padrões conhecidos a ideias novas.

## Compilar e testar aqui (Linux)

- `cargo check --target x86_64-pc-windows-gnu --all-targets`: confere o código Windows (`cfg(windows)`). O hook `.claude/hooks/check-windows.sh` roda isso sozinho a cada edição de `.rs`.
- `cargo test` no Linux precisa das bibliotecas GTK (tray-icon). Sem elas, teste só a lógica com `cargo check`.
- Prévia do layout no Linux: `HAYLOU_DEMO=panel|popup|eq|eqedit|toques|more|busca` (e `HAYLOU_ANC=0|1|2|4`) com Xvfb em 1920x1080.
- Python (`python/`): protótipo antigo, `pytest` em `python/tests`.

## Protocolo (confirmado no N55)

- Bluetooth clássico. RFCOMM canal 11 = HOP (mesmo do S30 Pro). Canal 10 = Fast Pair, mas o fone não manda nada por ele.
- Frame: `aa bb cc <tipo> <op> <len16> <corpo> dd ee ff`. Tipo `80` escrita, `c0` leitura, `00` resposta.
- Ops: `02` GET_INFO, `08` SET, `09` GET_RUN_INFO, `0E` relatório do fone, `12` envia arquivo (EQ personalizado), `F2`/`F3` config (toques).
- ANC attr `04`: 0 desligado, 1 ANC, 2 transparência, 4 adaptativo. Modo jogo attr `05`. EQ attr `02`: valor escrito ≠ valor lido (`EQ_PRESETS`); lido 6 = personalizado.
- Bateria E/D/estojo: GET_INFO bit 10 (passos de 10%) ou anúncio BLE do Fast Pair `FE2C` (1 em 1%, bit 7 = carregando).
- EQ personalizado: 10 faixas de 31 Hz a 16 kHz, -12..+12 dB, texto ASCII no op `12` (formato do app oficial).
- O app oficial é o "Haylou Sound"; o N55 é o modelo interno T021. Para descobrir um comando novo, use o subagente `explorador-apk`.
- O app precisa estar fechado (bandeja > Sair) antes de rodar comandos de diagnóstico do `n55.exe`, senão dá erro 10048.
