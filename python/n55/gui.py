"""Janela simples (Flet) para controlar o N55.

Recursos marcados como "suposto" ficam escondidos até você ligar o
"modo experimental", e mesmo assim só aparecem se o fone não respondeu 0xff.
"""
from __future__ import annotations

import asyncio

import flet as ft

from . import protocol as p
from .ble import NoControlService
from .classic import N55Classic

ACCENT = {p.ANC_OFF: "#64748B", p.ANC_ON: "#FF3B5C",
          p.ANC_TRANSPARENCY: "#3B82F6", p.ANC_ADAPTIVE: "#A855F7", 3: "#64748B"}


def main(page: ft.Page) -> None:
    page.title = "Haylou N55"
    page.window.width = 420
    page.window.height = 720
    page.theme_mode = ft.ThemeMode.DARK
    page.padding = 20

    dev = N55Classic()
    busy = asyncio.Lock()

    status = ft.Text("desconectado", color="#8B8B9E")
    battery = ft.Text("Bateria: ?", size=16)
    experimental = ft.Switch(label="Modo experimental (comandos não verificados no N55)", value=False)
    log_box = ft.Text("", size=11, color="#5A5A6E", selectable=True)
    anc_row = ft.Row(wrap=True)
    toggles = ft.Column()
    eq_row = ft.Row(wrap=True)

    def say(msg: str, color: str = "#8B8B9E") -> None:
        status.value, status.color = msg, color
        page.update()

    async def send(coro_factory, ok_msg: str):
        if not dev.connected:
            say("não conectado", "#FBBF24"); return
        async with busy:
            try:
                await coro_factory()
                say(ok_msg, "#22D67B")
                await asyncio.sleep(0.4)
                await dev.refresh()
            except Exception as e:  # noqa: BLE001
                say(f"erro: {e}", "#FF3B5C")

    def anc_click(mode: int):
        async def go(_):
            await send(lambda: dev.set_anc(mode), p.ANC_MODE_NAMES[mode])
        return go

    def toggle_change(key: str):
        async def go(e):
            await send(lambda: dev.set_feature(key, 1 if e.control.value else 0),
                       f"{p.FEATURES[key].label} {'ON' if e.control.value else 'OFF'}")
        return go

    def eq_click(value: int, name: str):
        async def go(_):
            await send(lambda: dev.set_feature("eq", value), f"EQ {name}")
        return go

    def visible(key: str) -> bool:
        f = p.FEATURES[key]
        if dev.supports(key) is False:
            return False                      # o fone disse que não tem
        if f.status == "confirmado-n55":
            return True
        if f.status == "verificado-s30":
            return key != "antileak" or bool(experimental.value)
        return bool(experimental.value)

    def render() -> None:
        battery.value = f"Bateria: {dev.battery.summary() if dev.battery else '?'}"
        anc_row.controls.clear()
        modes = [p.ANC_ON, p.ANC_ADAPTIVE, p.ANC_TRANSPARENCY, p.ANC_OFF]
        for m in modes:
            active = dev.anc == m
            anc_row.controls.append(ft.ElevatedButton(
                p.ANC_MODE_NAMES[m],
                on_click=anc_click(m),
                bgcolor=ACCENT[m] if active else None,
                color="#FFFFFF" if active else None))
        toggles.controls.clear()
        for key in ("game", "ldac", "multi", "wear", "wind", "autoplay", "antileak"):
            if not visible(key):
                continue
            f = p.FEATURES[key]
            val = dev.values.get(f.ordinal) if f.ordinal is not None else None
            label = f.label + ("" if f.status == "confirmado-n55" else " *")
            toggles.controls.append(ft.Switch(label=label, value=bool(val),
                                              on_change=toggle_change(key)))
        eq_row.controls.clear()
        if visible("eq"):
            cur = dev.values.get(p.ORD_EQ)
            for name, w, r in p.N55_EQ:
                eq_row.controls.append(ft.OutlinedButton(
                    ("● " if cur == r else "") + name, on_click=eq_click(w, name)))
            if cur == p.N55_EQ_CUSTOM_READ:
                eq_row.controls.append(ft.Text("● Personalizado (definido no app)", size=12))
        page.update()

    def on_state(_st):
        render()

    def on_raw(b: bytes):
        log_box.value = ("RX " + b.hex() + "\n" + log_box.value)[:1500]
        page.update()

    dev.on_state, dev.on_raw = on_state, on_raw
    experimental.on_change = lambda _: render()

    async def connect(_=None):
        async with busy:
            say("conectando…", "#FBBF24")
            await dev.disconnect()
            try:
                await dev.connect()
            except NoControlService as e:
                say(str(e), "#FF3B5C")
                log_box.value = "Serviços:\n" + "\n".join(e.services)
                page.update(); return
            except Exception as e:  # noqa: BLE001
                say(f"não conectou: {e}", "#FF3B5C"); return
            say(f"conectado: {dev.name or dev.address}", "#22D67B")
            await dev.refresh()
            if not await dev.wait_runinfo(4):
                say("conectado, mas o fone não respondeu ao run-info (protocolo diferente?)",
                    "#FBBF24")
            render()

    async def poll():
        while True:
            await asyncio.sleep(30)
            if dev.connected and not busy.locked():
                try:
                    await dev.refresh()
                except Exception:  # noqa: BLE001
                    pass

    page.add(
        ft.Text("Haylou N55", size=26, weight=ft.FontWeight.BOLD),
        status,
        ft.Row([battery, ft.TextButton("Reconectar", on_click=connect)]),
        ft.Divider(),
        ft.Text("Controle de ruído", weight=ft.FontWeight.BOLD), anc_row,
        ft.Divider(),
        ft.Text("Recursos", weight=ft.FontWeight.BOLD), toggles,
        ft.Text("Equalizador", weight=ft.FontWeight.BOLD), eq_row,
        ft.Divider(),
        experimental,
        ft.Text("* = não verificado no N55", size=11, color="#5A5A6E"),
        ft.ExpansionTile(title=ft.Text("Log bruto (para diagnóstico)", size=12),
                         controls=[log_box]),
    )
    render()
    page.run_task(connect)
    page.run_task(poll)


def run() -> None:
    ft.app(target=main)
