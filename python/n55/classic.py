"""Bluetooth clássico (RFCOMM). É por aqui que o N55 aceita o protocolo HOP.

Achado em 09/12/2026 com o fone do Felipe (`py -m n55 classic ...`):
  canal 10 = Google Fast Pair Message Stream (modelo, bateria E/D/estojo, firmware)
  canal 11 = protocolo HOP, o mesmo do S30 Pro (respondeu bateria e run-info)
Funciona no Windows com Python 3.9+ (socket AF_BLUETOOTH nativo).
"""
from __future__ import annotations

import asyncio
import json
import os
import re
import socket
import subprocess
import sys
import threading
import time

from . import protocol as p
from .ble import N55

HOP_CHANNEL = 11
FASTPAIR_CHANNEL = 10
CONFIG = os.path.join(os.environ.get("APPDATA") or os.path.expanduser("~"), "haylou-n55", "config.json")


def normalize_mac(mac: str) -> str:
    h = re.sub(r"[^0-9A-Fa-f]", "", mac)
    if len(h) != 12:
        raise ValueError("endereço clássico precisa ter 12 dígitos hex, ex.: AA:BB:CC:DD:EE:FF")
    return ":".join(h[i:i + 2] for i in range(0, 12, 2)).upper()


def load_config() -> dict:
    try:
        with open(CONFIG, encoding="utf-8") as f:
            return json.load(f)
    except Exception:  # noqa: BLE001
        return {}


def save_config(**kw) -> None:
    c = load_config(); c.update(kw)
    os.makedirs(os.path.dirname(CONFIG), exist_ok=True)
    with open(CONFIG, "w", encoding="utf-8") as f:
        json.dump(c, f, indent=2)


def find_windows_mac(name_hint: str = "N55") -> str | None:
    """Acha o endereço clássico do fone pareado no Windows (Get-PnpDevice)."""
    if sys.platform != "win32":
        return None
    cmd = ("Get-PnpDevice -Class Bluetooth | Where-Object FriendlyName -like '*%s*' | "
           "ForEach-Object { $_.InstanceId }" % name_hint)
    try:
        out = subprocess.run(["powershell", "-NoProfile", "-Command", cmd], capture_output=True,
                             text=True, timeout=20, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)).stdout
    except Exception:  # noqa: BLE001
        return None
    m = re.search(r"DEV_([0-9A-Fa-f]{12})", out) or re.search(r"&([0-9A-Fa-f]{12})_", out)
    return normalize_mac(m.group(1)) if m else None


def resolve_mac(mac: str | None) -> str:
    if mac:
        mac = normalize_mac(mac)
    else:
        mac = load_config().get("classic_mac") or find_windows_mac()
    if not mac:
        raise RuntimeError("Não achei o endereço clássico do N55. Pareie o fone no Windows "
                           "ou passe com --mac DCB7DB80314E.")
    save_config(classic_mac=mac)
    return mac


def _rfcomm(mac: str, ch: int, timeout: float = 8) -> socket.socket:
    if not hasattr(socket, "AF_BLUETOOTH") or not hasattr(socket, "BTPROTO_RFCOMM"):
        raise RuntimeError("Este Python não tem Bluetooth clássico (use Windows + Python 3.9+).")
    s = socket.socket(socket.AF_BLUETOOTH, socket.SOCK_STREAM, socket.BTPROTO_RFCOMM)
    s.settimeout(timeout)
    s.connect((mac, ch))
    return s


def _recv_for(sock: socket.socket, seconds: float) -> bytes:
    sock.settimeout(0.3)
    buf, end = b"", time.time() + seconds
    while time.time() < end:
        try:
            chunk = sock.recv(1024)
            if not chunk:
                break
            buf += chunk
        except (socket.timeout, TimeoutError):
            continue
        except OSError:
            break
    return buf


def read_fastpair(mac: str, seconds: float = 1.5) -> dict:
    """Abre o canal Fast Pair, lê o que o fone manda ao conectar e fecha."""
    info: dict = {}
    s = _rfcomm(mac, FASTPAIR_CHANNEL)
    try:
        data = _recv_for(s, seconds)
    finally:
        s.close()
    for g, c, v in p.parse_fastpair(data):
        if g != p.FP_GROUP_DEVICE_INFO:
            continue
        if c == p.FP_CODE_BATTERY:
            info["battery"] = p.fastpair_battery(v)
        elif c == p.FP_CODE_FIRMWARE:
            info["firmware"] = v.decode("ascii", "replace")
        elif c == p.FP_CODE_MODEL_ID:
            info["model_id"] = v.hex()
    return info


class N55Classic(N55):
    """Mesma interface do N55 (BLE), mas falando HOP pelo RFCOMM canal 11."""

    def __init__(self, mac: str | None = None, channel: int = HOP_CHANNEL, **kw):
        super().__init__(None, **kw)
        self.mac = mac
        self.channel = channel
        self.sock: socket.socket | None = None
        self.firmware: str | None = None
        self._loop: asyncio.AbstractEventLoop | None = None

    async def connect(self, timeout: float = 8.0) -> None:
        self._loop = asyncio.get_running_loop()
        self.mac = await self._loop.run_in_executor(None, resolve_mac, self.mac)
        self.address, self.name = self.mac, "HAYLOU Flowbuds N55"
        try:  # bateria E/D/estojo pelo Fast Pair (opcional)
            fp = await self._loop.run_in_executor(None, read_fastpair, self.mac)
            self.battery = fp.get("battery") or self.battery
            self.firmware = fp.get("firmware")
        except Exception:  # noqa: BLE001
            pass
        self.sock = await self._loop.run_in_executor(None, _rfcomm, self.mac, self.channel, timeout)
        self.sock.settimeout(None)
        threading.Thread(target=self._reader, daemon=True).start()

    def _reader(self) -> None:
        sock = self.sock
        buf = b""
        while sock is not None and self.sock is sock:
            try:
                chunk = sock.recv(1024)
            except OSError:
                break
            if not chunk:
                break
            buf += chunk
            # entrega só frames completos; guarda o resto
            end = buf.rfind(p.FOOTER)
            if end >= 0:
                done, buf = buf[:end + 3], buf[end + 3:]
                self._loop.call_soon_threadsafe(self._on_data, done)
        if self.sock is sock:
            self.sock = None

    def _on_data(self, data: bytes) -> None:
        fp_batt = self.battery if self.battery and self.battery.left is not None else None
        self._notify(None, bytearray(data))
        # a bateria do HOP é um número só; se já temos E/D do Fast Pair, mantém
        if fp_batt and self.battery and self.battery.single is not None:
            fp_batt.single = self.battery.single
            self.battery = fp_batt

    async def disconnect(self) -> None:
        s, self.sock = self.sock, None
        if s:
            try:
                s.close()
            except OSError:
                pass

    @property
    def connected(self) -> bool:
        return self.sock is not None

    async def write(self, frame: bytes) -> None:
        if not self.sock:
            raise RuntimeError("Não conectado")
        # frames são pequenos (<30 bytes): sendall direto, sem intercalar envios
        self.sock.sendall(frame)

    def gatt_dump(self) -> str:
        return f"Bluetooth clássico {self.mac}, RFCOMM canal {self.channel}" + \
            (f", firmware {self.firmware}" if self.firmware else "")


def probe(mac: str, channels=range(1, 31), listen: float = 2.0, log=print) -> dict[int, bytes]:
    mac = normalize_mac(mac)
    found: dict[int, bytes] = {}
    for ch in channels:
        try:
            s = _rfcomm(mac, ch, 6)
        except OSError as e:
            log(f"canal {ch:2}: fechado ({getattr(e, 'winerror', None) or e.errno})")
            continue
        log(f"canal {ch:2}: ABERTO — enviando leituras HOP…")
        try:
            hello = _recv_for(s, 0.8)
            s.sendall(p.build_get_battery())
            time.sleep(0.2)
            s.sendall(p.build_get_runinfo())
            data = hello + _recv_for(s, listen)
        except OSError as e:
            log(f"           erro ao enviar/ler: {e}")
            data = b""
        finally:
            s.close()
        found[ch] = data
        log(f"           RX {data.hex()}" if data else "           sem resposta")
        for fr in p.split_frames(data):
            pf = p.parse_frame(fr)
            if pf:
                st = p.interpret(pf)
                log(f"           frame HOP op={pf.opcode:#04x} bateria={st.battery.summary() if st.battery else '-'}"
                    f" anc={st.anc} valores={ {hex(k): v for k, v in (st.values or {}).items()} }")
    return found
