"""
Protocolo HOP da Haylou (app "Haylou Sound") — funções puras, sem BLE.

Base: engenharia reversa do Haylou S30 Pro feita em
github.com/revolutedigital/haylou-s30-pro-windows (MIT). Lá o protocolo foi
CONFIRMADO no S30 Pro. Para o N55 nada foi testado em hardware ainda: veja
a coluna `status` de cada recurso em `FEATURES` e o docs/PROTOCOLO-N55.md.

Frames:
  comando (app→fone):  aa bb cc | 80 | 08 | len(2) | sn | 02 <attr> <valor> | dd ee ff
  leitura (app→fone):  aa bb cc | c0 | op | len(2) | sn | params            | dd ee ff
  resposta (fone→app): aa bb cc | 00 | op | len(2) | status | sn | TLVs      | dd ee ff
  report  (fone→app):  aa bb cc | c0 | 0e | len(2) | sn | TLVs              | dd ee ff
  TLV = <len> <id> <valor...>   (len conta id + valor)
"""
from __future__ import annotations

from dataclasses import dataclass

HEADER = bytes([0xAA, 0xBB, 0xCC])
FOOTER = bytes([0xDD, 0xEE, 0xFF])

TYPE_WRITE = 0x80
TYPE_READ = 0xC0
TYPE_RESPONSE = 0x00

OP_GET_INFO = 0x02
OP_SET_INFO = 0x08
OP_GET_RUN_INFO = 0x09
OP_REPORT = 0x0E

# GATT (serviço de controle HOP)
SERVICE_UUID = "0000cf00-0000-1000-8000-00805f9b34fb"
WRITE_UUID = "0000cf05-0000-1000-8000-00805f9b34fb"
NOTIFY_UUID = "0000cf06-0000-1000-8000-00805f9b34fb"
# Serviço que costuma aparecer em chips JieLi (RCSP/OTA). O N55 usa JL7096D6.
# Se o N55 expuser só esse e não o cf00, o protocolo é outro (ver docs).
JIELI_SERVICE_PREFIX = "0000ae00"

# ── attrIds de escrita (enum SetDeviceInfoAttr do app) ──
ATTR_SHUTDOWN = 0x00
ATTR_EQ = 0x02
ATTR_SPORT = 0x03
ATTR_ANC = 0x04
ATTR_GAME = 0x05
ATTR_AUTOPLAY = 0x06
ATTR_ANTILEAK = 0x07
ATTR_LDAC = 0x08
ATTR_MULTI = 0x09
ATTR_SPATIAL = 0x0A
ATTR_SPATIAL_SCENE = 0x0B
ATTR_WIND = 0x0C
ATTR_WEAR = 0x0D

# ── ordinais na resposta do run-info (opcode 09). ordinal == bit da bitmask ──
ORD_ANC = 0x09
ORD_AUTOPLAY = 0x0A
ORD_GAME = 0x0B
ORD_EQ = 0x0C
ORD_LEAK = 0x0F
ORD_SPATIAL = 0x12
ORD_SCENE = 0x13
ORD_WIND = 0x14
ORD_WEAR = 0x15

UNSUPPORTED = 0xFF  # valor que o fone devolve para recurso ausente

# Modos de ruído. N55, 09/12/2026 (`watch` enquanto o Felipe trocava no app
# Haylou Sound): ANC=1, Adaptativo=4, Transparência=2, Desligado=0.
# O valor 3 também é aceito pelo fone, mas o app oficial não usa: significado desconhecido.
ANC_OFF, ANC_ON, ANC_TRANSPARENCY, ANC_ADAPTIVE = 0, 1, 2, 4
ANC_MODE_NAMES = {
    ANC_OFF: "Desligado",
    ANC_ON: "ANC",
    ANC_TRANSPARENCY: "Transparência",
    ANC_ADAPTIVE: "Adaptativo",
    3: "Modo 3 (?)",
}
ANC_NAME_TO_VALUE = {
    "off": 0, "normal": 0, "desligado": 0,
    "anc": 1, "on": 1,
    "transparencia": 2, "transparência": 2, "transp": 2, "ambiente": 2,
    "adaptativo": 4, "adaptive": 4, "auto": 4,
}

# N55 (eq-scan 09/12/2026): o valor que se ESCREVE (attr 02) e o que o fone
# REPORTA no run-info (ordinal 0c) usam numerações diferentes. Escrita inválida
# é ignorada (o fone mantém o preset anterior).
#   escrito -> reportado:  0->0, 2->3, 3->5, 4->1, 6->2, 7->4
#   recusados: 5, 8..12.  1: ambíguo (leu 0 vindo de 0).  reportado 6: origem desconhecida.
# O `watch` mostrou que o valor reportado (0..6) é a POSIÇÃO do preset na tela
# do app. Nomes conferidos com a tela do app pelo Felipe (09/12/2026).
# (nome, valor escrito, valor reportado)
N55_EQ = [
    ("Padrão", 0, 0), ("Pop", 4, 1), ("Grave", 6, 2), ("Rock", 2, 3),
    ("Suave", 7, 4), ("Clássico", 3, 5),
]
N55_EQ_CUSTOM_READ = 6  # 7º item do app; provavelmente o EQ personalizado (não setável por aqui)
N55_EQ_WRITE_TO_READ = {w: r for _, w, r in N55_EQ}
N55_EQ_READ_TO_WRITE = {r: w for w, r in N55_EQ_WRITE_TO_READ.items()}
N55_EQ_BY_NAME = {n.lower(): (w, r) for n, w, r in N55_EQ}
N55_EQ_BY_NAME.update({"padrao": (0, 0), "classico": (3, 5), "bass": (6, 2), "subwoofer": (6, 2)})


def n55_eq_name(read_value) -> str:
    for n, _, r in N55_EQ:
        if r == read_value:
            return n
    return "Personalizado" if read_value == N55_EQ_CUSTOM_READ else "?"

# Presets de EQ (enum DeviceEQMode do app). Os nomes batem com o que os reviews
# do N55 listam no app (Default, Bass, Soft, Rock, Classical, Pop...), mas os
# valores numéricos não foram testados no N55.
EQ_PRESETS = [
    ("Padrão", 0), ("Vocal", 1), ("Rock", 2), ("Clássico", 3), ("Pop", 4),
    ("Grave", 5), ("Subwoofer", 6), ("Suave", 7), ("Outdoor", 8), ("Custom", 9),
]
EQ_NAME_TO_VALUE = {n.lower(): v for n, v in EQ_PRESETS}
EQ_VALUE_TO_NAME = {v: n for n, v in EQ_PRESETS}


@dataclass(frozen=True)
class Feature:  # status: confirmado-n55 | verificado-s30 | suposto
    key: str
    label: str
    attr: int | None          # attrId para escrita (None = só leitura)
    ordinal: int | None       # ordinal no run-info (None = desconhecido)
    status: str               # "verificado-s30" | "suposto" | "desconhecido"
    note: str = ""


# Mapa de recursos para o N55. "verificado-s30" = o comando funcionou no S30 Pro
# (mesmo app, mesmo protocolo), então é a aposta mais segura para o N55.
FEATURES = {
    "anc": Feature("anc", "Modo de ruído", ATTR_ANC, ORD_ANC, "confirmado-n55",
                   "0/1/2/4 confirmados no N55 (leitura + app oficial)."),
    "game": Feature("game", "Game Mode", ATTR_GAME, ORD_GAME, "confirmado-n55",
                    "Confirmado no N55 em 09/12/2026 (liga/desliga, relido do fone)."),
    "eq": Feature("eq", "EQ do fone", ATTR_EQ, ORD_EQ, "confirmado-n55",
                  "Escrita e leitura usam números diferentes; ver N55_EQ."),
    "ldac": Feature("ldac", "LDAC", ATTR_LDAC, None, "suposto",
                    "attrId vem do enum do app; ordinal de leitura desconhecido."),
    "multi": Feature("multi", "Conexão dupla", ATTR_MULTI, None, "suposto",
                     "No N55 a conexão dupla fica indisponível com LDAC ligado."),
    "wear": Feature("wear", "Detecção de uso", ATTR_WEAR, ORD_WEAR, "suposto"),
    "wind": Feature("wind", "Redução de vento", ATTR_WIND, ORD_WIND, "suposto"),
    "autoplay": Feature("autoplay", "Auto-play", ATTR_AUTOPLAY, ORD_AUTOPLAY, "suposto",
                        "N55 reporta 1 no run-info."),
    "antileak": Feature("antileak", "Anti-vazamento", ATTR_ANTILEAK, ORD_LEAK,
                        "verificado-s30", "Recurso do S30 (headphone); improvável no N55."),
}

ATTR_BATTERY = 4          # attrId pedido no GET_INFO
RESP_BATTERY_ID = 0x02    # id do TLV de bateria na resposta (S30: 02 02 <pct>)
REPORT_BATTERY_ID = 0x05  # id do TLV de bateria no report espontâneo
REPORT_ANC_ID = 0x08      # id do TLV de ANC no report espontâneo


# ═══════════════════ montagem ═══════════════════
def _frame(ftype: int, op: int, sn: int, body: bytes) -> bytes:
    n = len(body) + 1  # +1 do sn
    return HEADER + bytes([ftype, op, (n >> 8) & 0xFF, n & 0xFF, sn & 0xFF]) + body + FOOTER


def build_set(attr_id: int, value: int, sn: int = 1) -> bytes:
    """Comando SET de um atributo (1 byte de valor)."""
    if not 0 <= value <= 0xFF:
        raise ValueError("valor fora de 0..255")
    return _frame(TYPE_WRITE, OP_SET_INFO, sn, bytes([0x02, attr_id, value]))


def build_set_anc(mode: int, sn: int = 1) -> bytes:
    return build_set(ATTR_ANC, mode, sn)


def build_set_toggle(attr_id: int, on: bool, sn: int = 1) -> bytes:
    return build_set(attr_id, 1 if on else 0, sn)


OP_SET_DEVICE_CONFIG = 0xF2   # HOP_OPCODE_SET_DEVICE_CONFIG (confirmado no S30)
CFG_NOISE_MODE = 10           # HOP_CONFIG_CHANGE_NOISE_REDUCTION_MODE
CFG_NOISE_LEVEL = 11          # HOP_CONFIG_CHANGE_NOISE_REDUCTION_LEVEL


def build_set_config(config_id: int, payload: bytes, sn: int = 1) -> bytes:
    """Comando F2 (config): cmdData = [len(payload)+2][id_hi][id_lo][payload].
    No S30, aabbcc80f200050103000a02ddeeff mudou o ANC para Transparência."""
    data = bytes([len(payload) + 2, (config_id >> 8) & 0xFF, config_id & 0xFF]) + payload
    return _frame(TYPE_WRITE, OP_SET_DEVICE_CONFIG, sn, data)


def build_get_battery(sn: int = 0x02) -> bytes:
    return _frame(TYPE_READ, OP_GET_INFO, sn, ATTR_BATTERY.to_bytes(4, "big"))


def bitmask_for(ordinals) -> int:
    m = 0
    for o in ordinals:
        m |= 1 << o
    return m


# ordinais conhecidos (lidos todos de uma vez)
KNOWN_ORDINALS = (ORD_ANC, ORD_AUTOPLAY, ORD_GAME, ORD_EQ, ORD_LEAK,
                  ORD_SPATIAL, ORD_SCENE, ORD_WIND, ORD_WEAR)
RUNINFO_KNOWN = bitmask_for(KNOWN_ORDINALS)


def build_get_runinfo(bitmask: int = RUNINFO_KNOWN, sn: int = 0x09) -> bytes:
    return _frame(TYPE_READ, OP_GET_RUN_INFO, sn, (bitmask & 0xFFFFFFFF).to_bytes(4, "big"))


# ═══════════════════ leitura ═══════════════════
def is_valid_frame(frame: bytes) -> bool:
    return len(frame) >= 10 and frame[:3] == HEADER and frame[-3:] == FOOTER


def split_frames(data: bytes) -> list[bytes]:
    """Um notify pode trazer mais de um frame grudado; separa por header/footer."""
    out, i = [], 0
    while True:
        s = data.find(HEADER, i)
        if s < 0:
            break
        e = data.find(FOOTER, s + 3)
        if e < 0:
            break
        out.append(data[s:e + 3])
        i = e + 3
    return out


def _tlv_chain(buf: bytes) -> dict[int, bytes] | None:
    """Lê TLVs <len><id><valor> até o fim. None se a cadeia não fecha exato."""
    out, i = {}, 0
    while i < len(buf):
        ln = buf[i]
        if ln < 1 or i + 1 + ln > len(buf):
            return None
        out[buf[i + 1]] = bytes(buf[i + 2:i + 1 + ln])
        i += 1 + ln
    return out


@dataclass
class Frame:
    ftype: int
    opcode: int
    tlvs: dict[int, bytes]
    raw: bytes


def parse_frame(frame: bytes) -> Frame | None:
    """Decodifica um frame do fone em TLVs. Tolera 1 ou 2 bytes antes dos TLVs
    (resposta = status+sn, report = sn), escolhendo o que fecha a cadeia exata."""
    if not is_valid_frame(frame):
        return None
    ftype, op = frame[3], frame[4]
    n = (frame[5] << 8) | frame[6]
    body = frame[7:-3]
    if len(body) != n:
        return None
    prefer = (2, 1) if ftype == TYPE_RESPONSE else (1, 2)
    for skip in prefer + (0,):
        chain = _tlv_chain(body[skip:])
        if chain is not None:
            return Frame(ftype, op, chain, bytes(frame))
    return Frame(ftype, op, {}, bytes(frame))


@dataclass
class Battery:
    single: int | None = None
    left: int | None = None
    right: int | None = None
    case: int | None = None

    def summary(self) -> str:
        if self.left is not None or self.right is not None:
            parts = [f"E {self.left}%" if self.left is not None else "E ?",
                     f"D {self.right}%" if self.right is not None else "D ?"]
            if self.case is not None:
                parts.append(f"estojo {self.case}%")
            return " · ".join(parts)
        return f"{self.single}%" if self.single is not None else "?"


def _pct(v: int) -> int | None:
    return v if 0 <= v <= 100 else None


def battery_from_value(v: bytes) -> Battery | None:
    """1 byte = bateria única (S30, verificado). 2-3 bytes = E/D(/estojo):
    formato TWS SUPOSTO, ainda não capturado no N55."""
    if len(v) == 1:
        p = _pct(v[0])
        return Battery(single=p) if p is not None else None
    if len(v) in (2, 3):
        b = Battery(left=_pct(v[0]), right=_pct(v[1]))
        if len(v) == 3:
            b.case = _pct(v[2])
        return b
    return None


@dataclass
class DeviceState:
    battery: Battery | None = None
    anc: int | None = None
    values: dict | None = None   # ordinal -> int (só suportados)
    unsupported: set | None = None  # ordinais que voltaram 0xff


def interpret(f: Frame) -> DeviceState:
    st = DeviceState(values={}, unsupported=set())
    if f.opcode == OP_GET_INFO and RESP_BATTERY_ID in f.tlvs:
        st.battery = battery_from_value(f.tlvs[RESP_BATTERY_ID])
    elif f.opcode == OP_GET_INFO and f.ftype == TYPE_RESPONSE and not f.tlvs:
        # N55 (capturado 09/12/2026): aabbcc 00 02 0005 00 02 04 02 32 ddeeff.
        # Não fecha como TLV; o último byte bate com a bateria do fone esquerdo
        # que o Fast Pair informou (0x32 = 50%). Tratado como bateria única.
        last = f.raw[-4]
        if 0 <= last <= 100:
            st.battery = Battery(single=last)
    elif f.opcode == OP_REPORT:
        if REPORT_BATTERY_ID in f.tlvs:
            st.battery = battery_from_value(f.tlvs[REPORT_BATTERY_ID])
        v = f.tlvs.get(REPORT_ANC_ID)
        if v and len(v) == 1 and v[0] in ANC_MODE_NAMES:
            st.anc = v[0]
    elif f.opcode == OP_GET_RUN_INFO:
        for ordinal, v in f.tlvs.items():
            if len(v) != 1:
                continue
            if v[0] == UNSUPPORTED:
                st.unsupported.add(ordinal)
            else:
                st.values[ordinal] = v[0]
        if ORD_ANC in st.values and st.values[ORD_ANC] in ANC_MODE_NAMES:
            st.anc = st.values[ORD_ANC]
    return st


# ═══════════════════ Google Fast Pair (Message Stream, RFCOMM) ═══════════════════
# No N55 o canal RFCOMM 10 manda, ao conectar, mensagens do Fast Pair:
#   <grupo> <código> <len16> <dados>. Grupo 03 = informações do dispositivo.
FP_GROUP_DEVICE_INFO = 0x03
FP_CODE_MODEL_ID = 0x01
FP_CODE_BLE_ADDRESS = 0x02
FP_CODE_BATTERY = 0x03
FP_CODE_FIRMWARE = 0x09


def parse_fastpair(data: bytes) -> list[tuple[int, int, bytes]]:
    out, i = [], 0
    while i + 4 <= len(data):
        g, c, n = data[i], data[i + 1], (data[i + 2] << 8) | data[i + 3]
        if i + 4 + n > len(data):
            break
        out.append((g, c, bytes(data[i + 4:i + 4 + n])))
        i += 4 + n
    return out


def fastpair_battery(v: bytes) -> Battery:
    """Spec do Fast Pair: 1 byte por item (esq, dir, estojo). bit7 = carregando,
    bits 0-6 = nível; 0xff/0x7f = desconhecido."""
    def lvl(b):
        x = b & 0x7F
        return None if b == 0xFF or x > 100 else x
    vals = list(v) + [0xFF] * (3 - len(v))
    return Battery(left=lvl(vals[0]), right=lvl(vals[1]), case=lvl(vals[2]))
