"""Camada BLE (bleak). Funciona em Windows, macOS e Linux."""
from __future__ import annotations

import asyncio
import logging
from typing import Callable

from bleak import BleakClient, BleakScanner
from bleak.backends.device import BLEDevice

from . import protocol as p

log = logging.getLogger("n55")

NAME_HINTS = ("n55", "flowbuds", "haylou")


class NoControlService(RuntimeError):
    """Conectou, mas o fone não expõe o serviço cf00 (protocolo diferente)."""

    def __init__(self, services: list[str], dump: str = ""):
        self.services = services
        self.dump = dump
        jl = any(s.lower().startswith(p.JIELI_SERVICE_PREFIX) for s in services)
        fp = any(s.lower().startswith("0000fe2c") for s in services)
        hint = (" Só apareceu o fe2c (Google Fast Pair): o controle do N55 provavelmente"
                " não passa por este canal BLE (pode ser Bluetooth clássico/SPP)."
                if fp and not jl else "")
        hint += (" O serviço ae00 (JieLi) está presente: o N55 pode usar o protocolo"
                " RCSP da JieLi em vez do HOP. Rode `python -m n55 info` e mande a saída."
                if jl else "")
        super().__init__("Serviço de controle cf00 não encontrado." + hint)


async def scan(timeout: float = 6.0) -> list[BLEDevice]:
    found = await BleakScanner.discover(timeout=timeout)
    return [d for d in found if any(h in (d.name or "").lower() for h in NAME_HINTS)]


class N55:
    def __init__(self, address: str | None = None,
                 on_state: Callable[[p.DeviceState], None] | None = None,
                 on_raw: Callable[[bytes], None] | None = None):
        self.address = address
        self.on_state = on_state
        self.on_raw = on_raw
        self.client: BleakClient | None = None
        self.name: str | None = None
        self.sn = 0
        self.values: dict[int, int] = {}
        self.unsupported: set[int] = set()
        self.battery: p.Battery | None = None
        self.anc: int | None = None
        self.runinfo_seen = asyncio.Event()

    # ── conexão ──
    async def connect(self, timeout: float = 10.0) -> None:
        target: BLEDevice | str | None = self.address
        if not target:
            devs = await scan()
            if not devs:
                raise RuntimeError("Nenhum Haylou/N55 encontrado no scan. Ligue o fone, "
                                   "tire do estojo e confira se o Bluetooth está ativo.")
            target = devs[0]
            self.address, self.name = devs[0].address, devs[0].name
        # 1ª tentativa normal; 2ª ignorando o cache de serviços do Windows, que às
        # vezes guarda uma tabela GATT incompleta (visto no S30 Pro).
        services, dump = [], ""
        for fresh in (False, True):
            winrt = {"use_cached_services": False} if fresh else {}
            self.client = BleakClient(target, timeout=timeout, winrt=winrt)
            await self.client.connect()
            if self.has_control_service():
                await self.client.start_notify(p.NOTIFY_UUID, self._notify)
                return
            services, dump = self.service_uuids(), self.gatt_dump()
            await self.disconnect()
            await asyncio.sleep(1.0)
        raise NoControlService(services, dump)

    async def disconnect(self) -> None:
        if self.client:
            try:
                await self.client.disconnect()
            except Exception:  # noqa: BLE001
                pass
        self.client = None

    @property
    def connected(self) -> bool:
        return bool(self.client and self.client.is_connected)

    def service_uuids(self) -> list[str]:
        try:
            return [s.uuid for s in self.client.services]
        except Exception:  # noqa: BLE001
            return []

    def has_control_service(self) -> bool:
        try:
            return any(c.uuid.lower() == p.NOTIFY_UUID
                       for s in self.client.services for c in s.characteristics)
        except Exception:  # noqa: BLE001
            return False

    def gatt_dump(self) -> str:
        lines = []
        for s in self.client.services:
            lines.append(f"[serviço] {s.uuid}  {s.description}")
            for c in s.characteristics:
                lines.append(f"    {c.uuid}  {','.join(c.properties)}")
        return "\n".join(lines)

    # ── envio ──
    def _next_sn(self) -> int:
        self.sn = (self.sn % 0xFF) + 1
        return self.sn

    async def write(self, frame: bytes) -> None:
        if not self.connected:
            raise RuntimeError("Não conectado")
        log.debug("TX %s", frame.hex())
        await self.client.write_gatt_char(p.WRITE_UUID, frame, response=False)

    async def refresh(self, bitmask: int = p.RUNINFO_KNOWN) -> None:
        self.runinfo_seen.clear()
        await self.write(p.build_get_battery(self._next_sn()))
        await self.write(p.build_get_runinfo(bitmask, self._next_sn()))

    async def wait_runinfo(self, timeout: float = 3.0) -> bool:
        try:
            await asyncio.wait_for(self.runinfo_seen.wait(), timeout)
            return True
        except asyncio.TimeoutError:
            return False

    def supports(self, key: str) -> bool | None:
        """True/False se o fone respondeu sobre o recurso; None se não sabemos."""
        f = p.FEATURES[key]
        if f.ordinal is None:
            return None
        if f.ordinal in self.values:
            return True
        if f.ordinal in self.unsupported:
            return False
        return None

    async def set_anc(self, mode: int) -> None:
        await self.write(p.build_set_anc(mode, self._next_sn()))

    async def set_feature(self, key: str, value: int) -> None:
        f = p.FEATURES[key]
        if f.attr is None:
            raise ValueError(f"{key} é somente leitura")
        await self.write(p.build_set(f.attr, value, self._next_sn()))

    # ── recepção ──
    def _notify(self, _char, data: bytearray) -> None:
        raw = bytes(data)
        log.debug("RX %s", raw.hex())
        if self.on_raw:
            self.on_raw(raw)
        for fr in p.split_frames(raw):
            parsed = p.parse_frame(fr)
            if not parsed:
                continue
            st = p.interpret(parsed)
            if st.battery:
                self.battery = st.battery
            if st.anc is not None:
                self.anc = st.anc
            self.values.update(st.values or {})
            for o in st.unsupported or ():
                self.values.pop(o, None)
                self.unsupported.add(o)
            if parsed.opcode == p.OP_GET_RUN_INFO:
                self.runinfo_seen.set()
            if self.on_state:
                self.on_state(st)
