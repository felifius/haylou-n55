# Protocolo — o que sabemos do N55

## ✅ Medido no N55 real (09/12/2026)
- BLE: só `1800` e `fe2c` (Fast Pair; chars `fe2c1233..1237`). Endereço BLE aleatório e rotativo.
- Clássico: endereço fixo, VID `05D6` (JieLi). RFCOMM abertos: 1, 10, 11, 12, 13.
- **Canal 11 = HOP** (sem nenhuma mudança de frame em relação ao S30):
  - GET bateria → `aabbcc 00 02 0005 00 02 04 02 32 ddeeff` (último byte 0x32 = 50%)
  - RUN-INFO → `02 09 00 | 02 0a 01 | 02 0b 00 | 02 0c 06 | 02 0f 00 | 02 12 00 | 02 13 00 | 02 14 00 | 02 15 01`
    (ANC=0, auto-play=1, game=0, EQ=6, leak=0, spatial=0, cena=0, vento=0, detecção de uso=1). Nenhum `0xff`.
- **Canal 10 = Fast Pair Message Stream**, enviado ao conectar:
  `03 01` modelo `228186` · `03 02` endereço BLE · `03 03` bateria `32 09 ff` (E 50%, D 9%, estojo ?) · `03 09` firmware `1.0.0`.
- Canais 1, 12, 13: abrem, mas não responderam às leituras HOP.

A "Hipótese principal" abaixo estava certa no protocolo e errada no transporte.


## Hardware (fontes públicas)
- Chip: **JieLi JL7096D6** (review audioreviews.org). Bluetooth 6.0, LDAC, conexão dupla (desliga com LDAC).
- App oficial: **Haylou Sound**, o mesmo do S30 Pro.
- No app: ANC, ANC adaptativo, Transparência, Desligado; 9 presets de EQ + EQ de 10 bandas;
  Game Mode; LDAC; reforço de graves; toques personalizáveis; detecção de uso.

## Hipótese principal
O app Haylou Sound fala o protocolo "HOP" (camada da Liesheng, que faz o app) por cima
do chip. No S30 Pro ele usa o serviço `cf00` (write `cf05`, notify `cf06`). Curiosamente o
S30 também expõe `ae00/ae01/ae02`, que é o serviço típico da JieLi — então é razoável
que o N55 (JieLi) exponha o mesmo `cf00` e entenda os mesmos comandos.

O app foi feito para confirmar isso rápido:
1. `info` mostra se `cf00` existe.
2. O run-info pede o estado dos recursos; o fone responde valor real ou `0xff` (ausente).

## Frames (confirmados no S30 Pro)
```
SET:      aabbcc 80 08 <len16> <sn> 02 <attr> <valor> ddeeff
GET bat:  aabbcc c0 02 0005 <sn> 00000004 ddeeff
RUN-INFO: aabbcc c0 09 0005 <sn> <bitmask32> ddeeff   (bit N = ordinal N)
Resposta: aabbcc 00 <op> <len16> <status> <sn> [<len> <id> <valor..>]* ddeeff
Report:   aabbcc c0 0e <len16> <sn> [TLVs] ddeeff
```

## Atributos
| Recurso | attr (SET) | ordinal (run-info) | Origem |
|---|---|---|---|
| ANC 0/1/2 | 0x04 | 0x09 | testado no S30 |
| ANC adaptativo | 0x04 = 3 | 0x09 | **chute** |
| Game Mode | 0x05 | 0x0b | testado no S30 |
| EQ preset 0–9 | 0x02 | 0x0c | enum do app; S30 responde 0xff |
| LDAC | 0x08 | ? | enum do app |
| Conexão dupla | 0x09 | ? | enum do app |
| Vento | 0x0c | 0x14 | enum do app |
| Detecção de uso | 0x0d | 0x15 | enum do app |

Bateria: no S30 o TLV `02 02 <pct>` tem 1 byte. Para o N55 o app aceita 2–3 bytes como
E/D/estojo — **formato suposto**; o `sniff` vai mostrar o real.

## Se `cf00` não existir
Então o N55 fala o protocolo nativo da JieLi (RCSP, frames `fedcba … ef`, serviço `ae00`).
Próximo passo seria capturar o tráfego do celular (log HCI do Android) enquanto troca o ANC
no Haylou Sound e implementar esse protocolo como um segundo "backend".
