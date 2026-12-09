"""Testes do protocolo. Frames "S30_*" são capturas REAIS do S30 Pro feitas pelo
projeto base; frames "SYNTH_*" são sintéticos (formato suposto para o N55)."""
from n55 import protocol as p

S30_REPORT_ANC = bytes.fromhex("aabbccc00e000d0002055a020801020900020a01ddeeff")
S30_GET_ANC = bytes.fromhex("aabbcc000900050009020901ddeeff")
S30_RUNINFO_ALL = bytes.fromhex("aabbcc000900110009020901020aff020b00020cff020f00ddeeff")
S30_BATTERY = bytes.fromhex("aabbcc000200050002020264ddeeff")
S30_GAME = bytes.fromhex("aabbcc0009001100090204000206000208ff020902020b01ddeeff")


def test_build_matches_verified_s30_frames():
    assert p.build_set_anc(1).hex() == "aabbcc8008000401020401ddeeff"
    assert p.build_set_anc(2).hex() == "aabbcc8008000401020402ddeeff"
    assert p.build_set_toggle(p.ATTR_GAME, True).hex() == "aabbcc8008000401020501ddeeff"
    assert p.build_get_battery().hex() == "aabbccc00200050200000004ddeeff"
    assert p.build_get_runinfo(p.bitmask_for([p.ORD_ANC, p.ORD_GAME])).hex() == \
        "aabbccc00900050900000a00ddeeff"


def test_report_frame():
    st = p.interpret(p.parse_frame(S30_REPORT_ANC))
    assert st.battery.single == 90 and st.anc == 1


def test_runinfo_supported_and_unsupported():
    st = p.interpret(p.parse_frame(S30_RUNINFO_ALL))
    assert st.anc == 1
    assert st.values[p.ORD_GAME] == 0 and st.values[p.ORD_LEAK] == 0
    assert {p.ORD_EQ, p.ORD_AUTOPLAY} <= st.unsupported


def test_battery_single():
    assert p.interpret(p.parse_frame(S30_BATTERY)).battery.single == 100


def test_game_multi_attr():
    st = p.interpret(p.parse_frame(S30_GAME))
    assert st.values[p.ORD_GAME] == 1 and st.anc == 2
    assert 0x08 in st.unsupported


def test_get_anc_minimal():
    assert p.interpret(p.parse_frame(S30_GET_ANC)).anc == 1


def test_synth_tws_battery():
    # SUPOSTO: TLV de bateria com 3 bytes (E, D, estojo)
    f = bytes.fromhex("aabbcc00020007" "0002" "040250461e" "ddeeff")
    b = p.interpret(p.parse_frame(f)).battery
    assert (b.left, b.right, b.case) == (0x50, 0x46, 0x1e)
    assert "estojo" in b.summary()


def test_split_and_reject():
    both = S30_BATTERY + S30_GET_ANC
    assert p.split_frames(both) == [S30_BATTERY, S30_GET_ANC]
    assert p.parse_frame(b"\xaa\xbb\xcc\x00") is None
    assert p.parse_frame(S30_BATTERY[:-4] + S30_BATTERY[-3:]) is None  # tamanho errado


def test_value_range():
    import pytest
    with pytest.raises(ValueError):
        p.build_set(p.ATTR_EQ, 300)


def test_normalize_mac():
    from n55.classic import normalize_mac  # noqa
    assert normalize_mac("ef8cdb80314e") == "EF:8C:DB:80:31:4E"
    assert normalize_mac("EF-8C-DB-80-31-4E") == "EF:8C:DB:80:31:4E"


def test_build_set_config_matches_s30_capture():
    assert p.build_set_config(p.CFG_NOISE_MODE, bytes([2])).hex() == "aabbcc80f200050103000a02ddeeff"
