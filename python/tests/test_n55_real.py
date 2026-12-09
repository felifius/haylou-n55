"""Frames REAIS do N55 do Felipe (09/12/2026, `py -m n55 classic`)."""
import asyncio
import socket

from n55 import protocol as p
from n55 import classic

N55_CH11 = bytes.fromhex(
    "aabbcc000200050002040232ddeeff"
    "aabbcc0009001d0009020900020a01020b00020c06020f00021200021300021400021501ddeeff")
N55_CH10 = bytes.fromhex(
    "0301000322818603020006c35adb80314e030300033209ff03090005312e302e30030a00080102030405060708")


def test_n55_battery_and_runinfo():
    fr = p.split_frames(N55_CH11)
    assert p.interpret(p.parse_frame(fr[0])).battery.single == 50
    st = p.interpret(p.parse_frame(fr[1]))
    assert st.anc == 0
    assert st.values == {0x09: 0, 0x0a: 1, 0x0b: 0, 0x0c: 6, 0x0f: 0,
                         0x12: 0, 0x13: 0, 0x14: 0, 0x15: 1}
    assert not st.unsupported


def test_n55_fastpair():
    msgs = {(g, c): v for g, c, v in p.parse_fastpair(N55_CH10)}
    assert msgs[(3, 1)].hex() == "228186"
    assert msgs[(3, 9)] == b"1.0.0"
    b = p.fastpair_battery(msgs[(3, 3)])
    assert (b.left, b.right, b.case) == (50, 9, None)


def test_classic_transport_roundtrip(monkeypatch, tmp_path):
    """Simula o fone com um socketpair: o app manda frames e recebe as respostas reais."""
    app_side, fone = socket.socketpair()
    monkeypatch.setattr(classic, "CONFIG", str(tmp_path / "c.json"))
    monkeypatch.setattr(classic, "_rfcomm", lambda mac, ch, timeout=8: app_side)
    monkeypatch.setattr(classic, "read_fastpair",
                        lambda mac: {"battery": p.fastpair_battery(b"\x32\x09\xff"), "firmware": "1.0.0"})

    async def go():
        dev = classic.N55Classic("DC:B7:DB:80:31:4E")
        await dev.connect()
        await dev.refresh()
        sent = fone.recv(1024)
        assert p.build_get_battery(1).hex() in sent.hex()
        fone.sendall(N55_CH11)
        assert await dev.wait_runinfo(2)
        await asyncio.sleep(0.05)
        assert dev.anc == 0 and dev.supports("wear") is True and dev.supports("eq") is True
        assert (dev.battery.left, dev.battery.right) == (50, 9)
        await dev.set_anc(p.ANC_ON)
        assert fone.recv(1024)[:-3].endswith(bytes([0x02, p.ATTR_ANC, 1]))
        await dev.disconnect()
    asyncio.run(go())
    fone.close()


def test_n55_anctest_frames():
    # capturas do anc-test: ack do SET e run-info com ANC=3 e ANC=4
    ack = p.parse_frame(bytes.fromhex("aabbcc000800020003ddeeff"))
    assert ack.opcode == p.OP_SET_INFO and ack.tlvs == {}
    st = p.interpret(p.parse_frame(bytes.fromhex(
        "aabbcc0009001d0007020903020a01020b00020c00020f00021200021300021400021501ddeeff")))
    assert st.anc == 3
    bat = p.interpret(p.parse_frame(bytes.fromhex("aabbcc000200050001040246ddeeff"))).battery
    assert bat.single == 70


def test_n55_mapping_from_watch():
    assert p.ANC_ADAPTIVE == 4 and p.ANC_NAME_TO_VALUE["adaptativo"] == 4
    assert [r for _, _, r in p.N55_EQ] == [0, 1, 2, 3, 4, 5]
    assert p.N55_EQ_WRITE_TO_READ == {0: 0, 2: 3, 3: 5, 4: 1, 6: 2, 7: 4}  # eq-scan
    assert p.n55_eq_name(6) == "Personalizado"
