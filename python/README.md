# Haylou N55 — controle pelo computador

Primeira versão (0.1.0) de um app para controlar o fone **Haylou Flowbuds N55** por
Bluetooth LE, sem o celular. Roda em Windows, macOS e Linux (Python + [bleak](https://github.com/hbldh/bleak) + [Flet](https://flet.dev)).

Baseado no protocolo descoberto em
[revolutedigital/haylou-s30-pro-windows](https://github.com/revolutedigital/haylou-s30-pro-windows) (MIT),
que foi feito e testado no **S30 Pro**. **Nada aqui foi testado ainda num N55 de verdade.**
Por isso o app separa o que é seguro do que é experimental.

## Descoberta importante (testado no N55 real, 09/12/2026)

- Por **BLE** o N55 só expõe o Google Fast Pair (`fe2c`) e o endereço BLE muda sozinho. Não serve para controle.
- Por **Bluetooth clássico (RFCOMM)**:
  - canal **11** fala o **mesmo protocolo HOP do S30 Pro**: respondeu bateria e o estado de todos os recursos;
  - canal **10** é o Fast Pair Message Stream: bateria esquerda/direita/estojo e firmware (`1.0.0`).
- O app agora usa o RFCOMM canal 11 por padrão (`--ble` volta ao modo do S30).

## O que funciona (testado no N55 real, 09/12/2026)

| Recurso | Situação |
|---|---|
| Bateria esquerda/direita/estojo (via Fast Pair) | ✅ confirmada |
| ANC / Adaptativo / Transparência / Desligado | ✅ confirmado (o fone relê o valor; números mapeados pelo app oficial) |
| Game Mode | ✅ confirmado |
| EQ: 6 presets (Padrão, Pop, Grave, Rock, Suave, Clássico) | ✅ confirmado, nomes conferidos com o app |
| EQ personalizado (10 bandas) | ❌ só aparece como "Personalizado" quando definido no celular |
| Detecção de uso, vento, auto-play | 🟡 o fone informa o valor; mudar ainda não foi testado (`-x`) |
| LDAC, conexão dupla | ❓ não sabemos onde ler; mudar não foi testado (`-x`) |

Valores (N55): ANC `attr 04`: 0 desligado, 1 ANC, 2 transparência, 4 adaptativo (3 é aceito, mas o app não usa).
EQ: escrita e leitura usam números diferentes; ver `N55_EQ` em `n55/protocol.py`.

## Como rodar

```bash
pip install -r requirements.txt
python -m n55            # abre a janela
```

## Primeiro teste (me ajuda a confirmar o protocolo)

Com o fone fora do estojo e conectado:

```bash
python -m n55 scan                 # acha o endereço do fone
python -m n55 -a <ENDEREÇO> info   # serviços GATT + recursos que o fone diz ter
python -m n55 -a <ENDEREÇO> anc anc
python -m n55 -a <ENDEREÇO> anc transparencia
python -m n55 -a <ENDEREÇO> anc off
python -m n55 -a <ENDEREÇO> sniff 30   # aperte os toques / mude no app do celular
```

Mande a saída do `info` e diga o que cada `anc` fez de verdade no ouvido.
Com isso dá para marcar cada recurso como verificado.

Comandos experimentais precisam de `-x` antes do subcomando, ex.:
`python -m n55 -a <END> -x eq grave`, `python -m n55 -a <END> -x anc adaptativo`.

> Windows: se o scan não achar nada com o fone já conectado como áudio, use `-a` com o
> endereço que aparece em Configurações → Bluetooth → Propriedades do dispositivo.

## Estrutura

- `n55/protocol.py` — montagem e leitura dos frames, mapa de recursos (sem BLE, testável)
- `n55/ble.py` — conexão, envio e recepção
- `n55/cli.py` — linha de comando e diagnóstico
- `n55/gui.py` — janela
- `tests/` — `python -m pytest`; usa capturas reais do S30 Pro

## Aviso

Projeto independente, sem relação com a Haylou. Licença MIT; inclui protocolo
documentado pelo projeto base (ver `LICENSE.upstream`).
