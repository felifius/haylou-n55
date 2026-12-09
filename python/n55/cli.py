"""Linha de comando: diagnóstico e controle. `python -m n55 --help`"""
from __future__ import annotations

import argparse
import asyncio
import logging
import time
import sys

from . import protocol as p
from .ble import N55, NoControlService, scan
from .classic import N55Classic

ON = {"on": True, "1": True, "liga": True, "ligar": True, "sim": True,
      "off": False, "0": False, "desliga": False, "desligar": False, "nao": False, "não": False}


def _bool(s: str) -> bool:
    try:
        return ON[s.lower()]
    except KeyError:
        raise argparse.ArgumentTypeError("use on/off") from None


def print_state(dev: N55) -> None:
    print(f"Bateria: {dev.battery.summary() if dev.battery else '?'}")
    print(f"Modo de ruído: {p.ANC_MODE_NAMES.get(dev.anc, '?') if dev.anc is not None else '?'}")
    print("Recursos (resposta do fone ao run-info):")
    for key, f in p.FEATURES.items():
        s = dev.supports(key)
        txt = {True: "suportado", False: "AUSENTE (0xff)", None: "sem resposta/desconhecido"}[s]
        val = dev.values.get(f.ordinal) if f.ordinal is not None else None
        extra = f" = {val}" if val is not None else ""
        if key == "eq" and val is not None:
            extra += f" ({p.n55_eq_name(val)})"
        print(f"  - {f.label:<18} {txt}{extra}   [{f.status}]")
    others = {o: v for o, v in dev.values.items()
              if o not in {f.ordinal for f in p.FEATURES.values()}}
    if others:
        print("  Ordinais extras que o fone respondeu:", {hex(o): v for o, v in others.items()})


async def confirm(dev, ordinal: int, expected: int) -> None:
    """Relê o estado e diz se o fone aceitou o comando."""
    await asyncio.sleep(0.6)
    await dev.refresh()
    await dev.wait_runinfo(3)
    got = dev.values.get(ordinal)
    if got == expected:
        print(f"Confirmado pelo fone: valor agora = {got}")
    else:
        print(f"Atenção: o fone reporta {got} (esperado {expected}). Diga o que aconteceu no ouvido.")


async def run(args) -> int:
    if args.cmd == "scan":
        devs = await scan(args.timeout)
        if not devs:
            print("Nada encontrado. Dica: tire os fones do estojo; no Windows o fone"
                  " pode não anunciar BLE se já estiver conectado como áudio — use --address.")
        for d in devs:
            print(f"{d.address}  {d.name}")
        return 0

    if args.cmd == "probe":
        from .classic import probe
        lo, hi = args.channels
        res = probe(args.mac, range(lo, hi + 1), args.listen)
        opened = sorted(res)
        print("\nCanais abertos:", opened or "nenhum")
        print("Com resposta:", [c for c in opened if res[c]] or "nenhum")
        return 0

    raw_log = (lambda b: print("RX", b.hex())) if args.cmd in ("sniff", "info", "anc-test") or args.verbose else None
    if args.ble:
        dev = N55(args.address, on_raw=raw_log)
    else:
        dev = N55Classic(args.mac, on_raw=raw_log)
    try:
        await dev.connect()
    except NoControlService as e:
        print(e)
        print("Tabela GATT completa:")
        print(e.dump or "\n".join(e.services))
        return 2
    print(f"Conectado em {dev.address} {dev.name or ''}")
    try:
        if args.cmd == "info":
            print(dev.gatt_dump())
            if getattr(dev, "firmware", None) is None and not args.ble:
                print("(Fast Pair não respondeu; bateria E/D indisponível)")
            mask = 0xFFFFFFFF if args.all_bits else p.RUNINFO_KNOWN
            await dev.refresh(mask)
            await dev.wait_runinfo(4)
            await asyncio.sleep(1)
            print_state(dev)
        elif args.cmd == "status":
            await dev.refresh()
            await dev.wait_runinfo()
            await asyncio.sleep(0.5)
            print_state(dev)
        elif args.cmd == "anc":
            mode = p.ANC_NAME_TO_VALUE.get(args.mode.lower())
            if mode is None:
                print("modos: off, anc, transparencia, adaptativo"); return 1
            if mode not in (0, 1, 2, 4) and not args.experimental:
                print("Valor não usado pelo app oficial. Repita com -x."); return 1
            await dev.set_anc(mode)
            print("Enviado:", p.ANC_MODE_NAMES[mode])
            await confirm(dev, p.ORD_ANC, mode)
        elif args.cmd in ("game", "ldac", "multi", "wear", "wind", "autoplay"):
            f = p.FEATURES[args.cmd]
            if f.status == "suposto" and not args.experimental:
                print(f"{f.label} é SUPOSTO para o N55. Repita com --experimental."); return 1
            await dev.set_feature(args.cmd, 1 if args.state else 0)
            print(f"Enviado: {f.label} {'ON' if args.state else 'OFF'}")
            if f.ordinal is not None:
                await confirm(dev, f.ordinal, 1 if args.state else 0)
        elif args.cmd == "eq":
            hit = p.N55_EQ_BY_NAME.get(args.preset.lower())
            if hit is None:
                print("presets:", ", ".join(n for n, _, _ in p.N55_EQ)); return 1
            w, r = hit
            await dev.set_feature("eq", w)
            print("Enviado: EQ", args.preset)
            await confirm(dev, p.ORD_EQ, r)
        elif args.cmd == "eq-scan":
            if not args.experimental:
                print("Repita com -x (envia vários valores de EQ)."); return 1
            await dev.refresh(); await dev.wait_runinfo(3)
            original = dev.values.get(p.ORD_EQ)
            print(f"EQ atual = {original}. Testando 0..{args.max}, {args.pause}s cada (ouça a diferença).")
            ok = []
            baseline = 2  # lê 3 no N55; se o valor testado for recusado, continua 3
            for v in range(args.max + 1):
                if v != baseline:
                    await dev.set_feature("eq", baseline)
                    await asyncio.sleep(0.5)
                await dev.set_feature("eq", v)
                await asyncio.sleep(0.6)
                await dev.refresh(); await dev.wait_runinfo(3)
                got = dev.values.get(p.ORD_EQ)
                base_read = p.N55_EQ_WRITE_TO_READ.get(baseline)
                if v == baseline or got != base_read:
                    ok.append((v, got))
                    mark = f"aceito -> fone reporta {got}"
                else:
                    mark = f"recusado/sem mudança (continua {got})"
                print(f"  EQ {v:2} ({p.EQ_VALUE_TO_NAME.get(v, '?')}): {mark}")
                await asyncio.sleep(max(0.0, args.pause - 1))
            if original is not None:
                await dev.set_feature("eq", original)
                print(f"Voltei para o EQ {original}.")
            print("Aceitos (escrito -> reportado):", ok)
        elif args.cmd == "anc-test":
            if not args.experimental:
                print("Repita com -x."); return 1
            await dev.refresh(); await dev.wait_runinfo(3)
            before = dev.values.get(p.ORD_ANC)
            print(f"ANC atual = {before}")
            tries = [
                ("SET attr 04 = 3", p.build_set(p.ATTR_ANC, 3, dev._next_sn())),
                ("SET attr 04 = 4", p.build_set(p.ATTR_ANC, 4, dev._next_sn())),
                ("F2 config 10 = 3", p.build_set_config(p.CFG_NOISE_MODE, bytes([3]), dev._next_sn())),
            ]
            for label, frame in tries:
                print(f"\n>> {label}: {frame.hex()}")
                await dev.write(frame)
                await asyncio.sleep(args.pause)
                await dev.refresh(); await dev.wait_runinfo(3)
                print(f"   fone reporta ANC = {dev.values.get(p.ORD_ANC)}"
                      f"{' (0xff)' if p.ORD_ANC in dev.unsupported else ''}. O que você ouviu?")
            await dev.set_anc(before if before in (0, 1, 2) else p.ANC_ON)
            print(f"\nVoltei para ANC = {before if before in (0, 1, 2) else 1}.")
        elif args.cmd == "watch":
            print("Mude o modo de ruído e o EQ pelo app do celular ou pelos toques no fone.")
            print("Cada mudança aparece aqui. Ctrl+C para sair.\n")
            last = None
            end = asyncio.get_running_loop().time() + args.seconds
            while asyncio.get_running_loop().time() < end:
                await dev.refresh(); await dev.wait_runinfo(2)
                cur = {k: dev.values.get(o) for k, o in
                       (("ANC", p.ORD_ANC), ("EQ", p.ORD_EQ), ("Game", p.ORD_GAME), ("Uso", p.ORD_WEAR))}
                if cur != last:
                    print(time.strftime("%H:%M:%S"), "  ".join(f"{k}={v}" for k, v in cur.items()))
                    last = cur
                await asyncio.sleep(1)
        elif args.cmd == "sniff":
            print(f"Escutando por {args.seconds}s. Mexa no fone (toque, estojo, app do celular)…")
            await dev.refresh()
            await asyncio.sleep(args.seconds)
        elif args.cmd == "raw":
            frame = bytes.fromhex(args.hex)
            if not p.is_valid_frame(frame):
                print("Frame precisa começar com aabbcc e terminar com ddeeff"); return 1
            if not args.yes:
                print("Comandos brutos podem ser mal interpretados pelo chip (ex.: virar volume)."
                      " Repita com --yes se tem certeza."); return 1
            await dev.write(frame)
            await asyncio.sleep(2)
        await asyncio.sleep(0.3)
    finally:
        await dev.disconnect()
    return 0


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(prog="n55", description="Controle do Haylou N55 via BLE")
    ap.add_argument("--mac", "-m", help="endereço Bluetooth clássico (padrão: acha sozinho no Windows)")
    ap.add_argument("--ble", action="store_true", help="usa BLE em vez do clássico (modelos tipo S30)")
    ap.add_argument("--address", "-a", help="endereço BLE (só com --ble)")
    ap.add_argument("--experimental", "-x", action="store_true",
                    help="permite comandos ainda não verificados no N55")
    ap.add_argument("--verbose", "-v", action="store_true")
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("scan", help="procura fones Haylou"); s.add_argument("--timeout", type=float, default=6)
    i = sub.add_parser("info", help="diagnóstico: GATT + recursos que o fone reporta")
    i.add_argument("--all-bits", action="store_true", help="pede todos os 32 bits do run-info")
    sub.add_parser("status", help="bateria, modo e recursos")
    a = sub.add_parser("anc", help="off | anc | transparencia | adaptativo"); a.add_argument("mode")
    for k in ("game", "ldac", "multi", "wear", "wind", "autoplay"):
        sub.add_parser(k, help=f"{p.FEATURES[k].label} on/off").add_argument("state", type=_bool)
    e = sub.add_parser("eq", help="preset de EQ"); e.add_argument("preset")
    es = sub.add_parser("eq-scan", help="descobre quais valores de EQ o fone aceita (-x)")
    es.add_argument("--max", type=int, default=12); es.add_argument("--pause", type=float, default=3)
    at = sub.add_parser("anc-test", help="tenta formas de ligar o ANC adaptativo (-x)")
    at.add_argument("--pause", type=float, default=4)
    w = sub.add_parser("watch", help="mostra mudanças de ANC/EQ feitas no celular ou nos toques")
    w.add_argument("seconds", type=int, nargs="?", default=180)
    sn = sub.add_parser("sniff", help="mostra tudo que o fone manda"); sn.add_argument("seconds", type=int, nargs="?", default=30)
    c = sub.add_parser("probe", help="testa os canais RFCOMM 1..30 (diagnóstico)")
    c.add_argument("mac", help="endereço Bluetooth clássico do fone")
    c.add_argument("--channels", type=int, nargs=2, default=(1, 30), metavar=("DE", "ATE"))
    c.add_argument("--listen", type=float, default=2.0, help="segundos ouvindo por canal")
    r = sub.add_parser("raw", help="envia um frame em hex"); r.add_argument("hex"); r.add_argument("--yes", action="store_true")
    args = ap.parse_args(argv)
    logging.basicConfig(level=logging.DEBUG if args.verbose else logging.WARNING)
    try:
        return asyncio.run(run(args))
    except KeyboardInterrupt:
        return 0
    except Exception as ex:  # noqa: BLE001
        print("Erro:", ex, file=sys.stderr)
        return 1
