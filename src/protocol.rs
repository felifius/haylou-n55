//! Protocolo HOP da Haylou (app "Haylou Sound"), confirmado no N55 em 09/12/2026.
//!
//! Transporte: Bluetooth clássico, RFCOMM canal 11. Canal 10 = Fast Pair Message Stream.
//!
//! comando:  aa bb cc | 80 | 08 | len16 | sn | 02 <attr> <valor> | dd ee ff
//! leitura:  aa bb cc | c0 | op | len16 | sn | params            | dd ee ff
//! resposta: aa bb cc | 00 | op | len16 | status | sn | TLVs      | dd ee ff
//! TLV = <len> <id> <valor..> (len conta id + valor)

use std::collections::BTreeMap;

pub const HEADER: [u8; 3] = [0xAA, 0xBB, 0xCC];
pub const FOOTER: [u8; 3] = [0xDD, 0xEE, 0xFF];
pub const TYPE_WRITE: u8 = 0x80;
pub const TYPE_READ: u8 = 0xC0;
pub const TYPE_RESPONSE: u8 = 0x00;
pub const OP_GET_INFO: u8 = 0x02;
pub const OP_SET_INFO: u8 = 0x08;
pub const OP_GET_RUN_INFO: u8 = 0x09;
pub const OP_REPORT: u8 = 0x0E;
/// "Enviar arquivo" do app oficial (BtSendFile2DevRequest): é por aqui que vai o EQ personalizado.
pub const OP_SEND_FILE: u8 = 0x12;

pub const HOP_CHANNEL: u8 = 11;
pub const FASTPAIR_CHANNEL: u8 = 10;

// attrIds de escrita
pub const ATTR_EQ: u8 = 0x02;
pub const ATTR_ANC: u8 = 0x04;
pub const ATTR_GAME: u8 = 0x05;
#[allow(dead_code)]
pub const ATTR_AUTOPLAY: u8 = 0x06;
#[allow(dead_code)]
pub const ATTR_WIND: u8 = 0x0C;
#[allow(dead_code)]
pub const ATTR_WEAR: u8 = 0x0D;

// ordinais no run-info (ordinal == bit da bitmask)
pub const ORD_ANC: u8 = 0x09;
pub const ORD_AUTOPLAY: u8 = 0x0A;
pub const ORD_GAME: u8 = 0x0B;
pub const ORD_EQ: u8 = 0x0C;
pub const ORD_LEAK: u8 = 0x0F;
pub const ORD_SPATIAL: u8 = 0x12;
pub const ORD_SCENE: u8 = 0x13;
pub const ORD_WIND: u8 = 0x14;
pub const ORD_WEAR: u8 = 0x15;
pub const KNOWN_ORDINALS: [u8; 9] = [
    ORD_ANC, ORD_AUTOPLAY, ORD_GAME, ORD_EQ, ORD_LEAK, ORD_SPATIAL, ORD_SCENE, ORD_WIND, ORD_WEAR,
];
pub const UNSUPPORTED: u8 = 0xFF;

/// Modos de ruído do N55 (mapeados com o app oficial).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anc {
    Off = 0,
    On = 1,
    Transparency = 2,
    Adaptive = 4,
}

impl Anc {
    pub const ALL: [Anc; 4] = [Anc::On, Anc::Adaptive, Anc::Transparency, Anc::Off];
    pub fn from_value(v: u8) -> Option<Anc> {
        match v {
            0 => Some(Anc::Off),
            1 => Some(Anc::On),
            2 => Some(Anc::Transparency),
            4 => Some(Anc::Adaptive),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Anc::Off => "Desligado",
            Anc::On => "ANC",
            Anc::Transparency => "Transparência",
            Anc::Adaptive => "Adaptativo",
        }
    }
    pub fn parse(s: &str) -> Option<Anc> {
        match s.to_lowercase().as_str() {
            "off" | "desligado" | "normal" => Some(Anc::Off),
            "anc" | "on" => Some(Anc::On),
            "transparencia" | "transparência" | "transp" | "ambiente" => Some(Anc::Transparency),
            "adaptativo" | "adaptive" | "auto" => Some(Anc::Adaptive),
            _ => None,
        }
    }
}

/// Presets de EQ do N55: (nome, valor escrito, valor reportado = posição na tela do app).
pub const EQ_PRESETS: [(&str, u8, u8); 6] = [
    ("Padrão", 0, 0),
    ("Pop", 4, 1),
    ("Grave", 6, 2),
    ("Rock", 2, 3),
    ("Suave", 7, 4),
    ("Clássico", 3, 5),
];
pub const EQ_CUSTOM_READ: u8 = 6;

pub fn eq_name(read: u8) -> &'static str {
    EQ_PRESETS
        .iter()
        .find(|p| p.2 == read)
        .map(|p| p.0)
        .unwrap_or(if read == EQ_CUSTOM_READ { "Personalizado" } else { "?" })
}

pub fn eq_parse(s: &str) -> Option<(u8, u8)> {
    let s = s.to_lowercase();
    let alias = match s.as_str() {
        "padrao" => "padrão",
        "classico" => "clássico",
        "bass" | "subwoofer" => "grave",
        x => x,
    };
    EQ_PRESETS
        .iter()
        .find(|p| p.0.to_lowercase() == alias)
        .map(|p| (p.1, p.2))
}

// ───────── montagem ─────────
fn frame(ftype: u8, op: u8, sn: u8, body: &[u8]) -> Vec<u8> {
    let n = body.len() + 1;
    let mut v = Vec::with_capacity(n + 10);
    v.extend_from_slice(&HEADER);
    v.extend_from_slice(&[ftype, op, (n >> 8) as u8, n as u8, sn]);
    v.extend_from_slice(body);
    v.extend_from_slice(&FOOTER);
    v
}

pub fn build_set(attr: u8, value: u8, sn: u8) -> Vec<u8> {
    frame(TYPE_WRITE, OP_SET_INFO, sn, &[0x02, attr, value])
}

/// Leitura genérica (diagnóstico): opcode + bitmask de 32 bits.
pub fn build_read(op: u8, mask: u32, sn: u8) -> Vec<u8> {
    frame(TYPE_READ, op, sn, &mask.to_be_bytes())
}

pub fn build_get_battery(sn: u8) -> Vec<u8> {
    frame(TYPE_READ, OP_GET_INFO, sn, &4u32.to_be_bytes())
}

/// Info bit 10 (achado com `n55 scan` em 09/12/2026): bateria por lado.
/// Resposta: aabbcc 00 02 0008 00 <sn> 04 0a <esq> <dir> <estojo> <?> ddeeff (ff = sem leitura)
pub const INFO_TWS_BATTERY: u8 = 0x0A;
pub fn build_get_info_bit(bit: u8, sn: u8) -> Vec<u8> {
    frame(TYPE_READ, OP_GET_INFO, sn, &(1u32 << bit).to_be_bytes())
}

pub fn build_get_tws_battery(sn: u8) -> Vec<u8> {
    frame(TYPE_READ, OP_GET_INFO, sn, &(1u32 << INFO_TWS_BATTERY).to_be_bytes())
}

pub fn bitmask(ordinals: &[u8]) -> u32 {
    ordinals.iter().fold(0u32, |m, o| m | (1u32 << o))
}

pub fn build_get_runinfo(sn: u8) -> Vec<u8> {
    frame(TYPE_READ, OP_GET_RUN_INFO, sn, &bitmask(&KNOWN_ORDINALS).to_be_bytes())
}

// ───────── EQ personalizado ─────────
// Tirado do app oficial 1.5.3 (CustomsEqInfo.getEqByteArray + BtSendFile2DevRequest):
// o app manda um TEXTO "ganhoE,ganhoD,N,tipo,ganho,freq,Q,...," duas vezes, separado por \n,
// no opcode 0x12 com params = <len16> 01 <texto>. O padrão do N55 (modelo T021) vem de
// assets/eq/s35/default_eq.txt: 10 filtros tipo 1 (pico), Q 1.0, ganho -12..+12 dB.
pub const EQ_BANDS: [u16; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
pub const EQ_BAND_LABELS: [&str; 10] = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
pub const EQ_MIN: i8 = -12;
pub const EQ_MAX: i8 = 12;

pub fn custom_eq_text(gains: &[i8; 10]) -> String {
    let mut s = String::from("0.0,0.0,10,");
    let items: Vec<String> = EQ_BANDS
        .iter()
        .zip(gains)
        .map(|(f, g)| format!("1,{}.0,{f},1.0", (*g).clamp(EQ_MIN, EQ_MAX)))
        .collect();
    s.push_str(&items.join(","));
    s.push(',');
    format!("{s}\n{s}")
}

pub fn build_custom_eq(gains: &[i8; 10], sn: u8) -> Vec<u8> {
    build_eq_text(&custom_eq_text(gains), sn)
}

/// Texto livre no formato do app (diagnóstico das opções avançadas: frequência, Q, tipo, ganho E/D).
/// Se o texto não tiver a segunda cópia, ela é acrescentada como o app faz.
pub fn eq_raw_text(s: &str) -> String {
    let s = s.trim();
    if s.contains('\n') {
        return s.to_string();
    }
    let s = if s.ends_with(',') { s.to_string() } else { format!("{s},") };
    format!("{s}\n{s}")
}

pub fn build_eq_text(text: &str, sn: u8) -> Vec<u8> {
    let b = text.as_bytes();
    let mut body = vec![(b.len() >> 8) as u8, b.len() as u8, 0x01];
    body.extend_from_slice(b);
    frame(TYPE_READ, OP_SEND_FILE, sn, &body)
}

// ───────── toques dos fones (gestos) ─────────
// Do app oficial (N55 = modelo T021): SET_DEVICE_CONFIG op 0xF2, config 2 (botões personalizados).
// corpo = [tam=5, 00, 02, tipo, funçãoE, funçãoD]. Leitura: op 0xF3 com corpo [00, 02].
pub const OP_SET_CONFIG: u8 = 0xF2;
pub const OP_GET_CONFIG: u8 = 0xF3;
pub const CONFIG_BUTTONS: u16 = 2;
pub const GESTURE_TYPES: [&str; 4] = ["Toque único", "Toque duplo", "Toque triplo", "Toque longo"];
/// (código, nome) na ordem do menu
pub const GESTURE_FUNS: [(u8, &str); 8] = [
    (255, "Nada"),
    (1, "Tocar/pausar"),
    (2, "Faixa anterior"),
    (3, "Próxima faixa"),
    (4, "Aumentar volume"),
    (5, "Diminuir volume"),
    (6, "Modo de ruído"),
    (0, "Assistente de voz"),
];
/// Padrão do N55: [tipo] = (esquerdo, direito)
pub const GESTURE_DEFAULTS: [(u8, u8); 4] = [(255, 255), (1, 1), (2, 3), (6, 6)];

pub fn gesture_fun_name(code: u8) -> &'static str {
    GESTURE_FUNS.iter().find(|f| f.0 == code).map(|f| f.1).unwrap_or("?")
}

/// "unico|duplo|triplo|longo" ou 0..3
pub fn gesture_type_parse(s: &str) -> Option<u8> {
    let s = s.to_lowercase();
    Some(match s.as_str() {
        "0" | "unico" | "único" | "1x" => 0,
        "1" | "duplo" | "2x" => 1,
        "2" | "triplo" | "3x" => 2,
        "3" | "longo" => 3,
        _ => return None,
    })
}

/// nome curto ou código numérico
pub fn gesture_fun_parse(s: &str) -> Option<u8> {
    let s = s.to_lowercase();
    Some(match s.as_str() {
        "nada" | "nenhum" | "255" => 255,
        "assistente" | "0" => 0,
        "play" | "pausa" | "tocar" | "1" => 1,
        "anterior" | "voltar" | "2" => 2,
        "proxima" | "próxima" | "3" => 3,
        "vol+" | "volume+" | "4" => 4,
        "vol-" | "volume-" | "5" => 5,
        "anc" | "ruido" | "ruído" | "6" => 6,
        _ => s.parse().ok()?,
    })
}

pub fn build_gesture(gtype: u8, left: u8, right: u8, sn: u8) -> Vec<u8> {
    let id = CONFIG_BUTTONS.to_be_bytes();
    frame(TYPE_READ, OP_SET_CONFIG, sn, &[5, id[0], id[1], gtype, left, right])
}

pub fn build_get_gestures(sn: u8) -> Vec<u8> {
    let id = CONFIG_BUTTONS.to_be_bytes();
    frame(TYPE_READ, OP_GET_CONFIG, sn, &[id[0], id[1]])
}

/// "t:E,D;..." (4 tipos) <-> mapa
pub fn gestures_string(g: &[(u8, u8); 4]) -> String {
    g.iter().map(|(l, r)| format!("{l},{r}")).collect::<Vec<_>>().join(";")
}

pub fn parse_gestures(s: &str) -> Option<[(u8, u8); 4]> {
    let mut out = GESTURE_DEFAULTS;
    let parts: Vec<&str> = s.split(';').collect();
    if parts.len() != 4 {
        return None;
    }
    for (i, p) in parts.iter().enumerate() {
        let (l, r) = p.split_once(',')?;
        out[i] = (l.trim().parse().ok()?, r.trim().parse().ok()?);
    }
    Some(out)
}

/// "-12,1,0,0,0,2,2,2,4,0" -> ganhos (aceita espaço ou vírgula)
pub fn parse_gains(s: &str) -> Option<[i8; 10]> {
    let v: Vec<i8> = s
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|x| !x.is_empty())
        .map(|x| x.parse::<i8>().ok())
        .collect::<Option<_>>()?;
    if v.len() != 10 || v.iter().any(|g| *g < EQ_MIN || *g > EQ_MAX) {
        return None;
    }
    let mut out = [0i8; 10];
    out.copy_from_slice(&v);
    Some(out)
}

pub fn gains_string(g: &[i8; 10]) -> String {
    g.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")
}

// ───────── leitura ─────────
pub fn split_frames(data: &[u8]) -> Vec<&[u8]> {
    let mut out = vec![];
    let mut i = 0;
    while let Some(s) = find(data, &HEADER, i) {
        match find(data, &FOOTER, s + 3) {
            Some(e) => {
                out.push(&data[s..e + 3]);
                i = e + 3;
            }
            None => break,
        }
    }
    out
}

fn find(h: &[u8], n: &[u8], from: usize) -> Option<usize> {
    if from >= h.len() {
        return None;
    }
    h[from..].windows(n.len()).position(|w| w == n).map(|p| p + from)
}

fn tlv_chain(buf: &[u8]) -> Option<BTreeMap<u8, Vec<u8>>> {
    let mut out = BTreeMap::new();
    let mut i = 0;
    while i < buf.len() {
        let ln = buf[i] as usize;
        if ln < 1 || i + 1 + ln > buf.len() {
            return None;
        }
        out.insert(buf[i + 1], buf[i + 2..i + 1 + ln].to_vec());
        i += 1 + ln;
    }
    Some(out)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub ftype: u8,
    pub opcode: u8,
    pub tlvs: BTreeMap<u8, Vec<u8>>,
    pub raw: Vec<u8>,
}

pub fn parse_frame(f: &[u8]) -> Option<Frame> {
    if f.len() < 10 || f[..3] != HEADER || f[f.len() - 3..] != FOOTER {
        return None;
    }
    let n = ((f[5] as usize) << 8) | f[6] as usize;
    let body = &f[7..f.len() - 3];
    if body.len() != n {
        return None;
    }
    let prefer: [usize; 3] = if f[3] == TYPE_RESPONSE { [2, 1, 0] } else { [1, 2, 0] };
    let tlvs = prefer
        .iter()
        .filter(|&&s| s <= body.len())
        .find_map(|&s| tlv_chain(&body[s..]))
        .unwrap_or_default();
    Some(Frame { ftype: f[3], opcode: f[4], tlvs, raw: f.to_vec() })
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Battery {
    pub single: Option<u8>,
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case: Option<u8>,
    /// carregando: esquerdo, direito, estojo (só o anúncio BLE informa)
    pub charging: [bool; 3],
}

impl Battery {
    pub fn summary(&self) -> String {
        if self.left.is_some() || self.right.is_some() {
            let f = |v: Option<u8>| v.map(|x| format!("{x}%")).unwrap_or("?".into());
            let mut s = format!("E {} · D {}", f(self.left), f(self.right));
            if let Some(c) = self.case {
                s += &format!(" · estojo {c}%");
            }
            s
        } else {
            self.single.map(|x| format!("{x}%")).unwrap_or("?".into())
        }
    }
}

/// O que um frame do fone informa.
#[derive(Debug, Default, PartialEq)]
pub struct Update {
    pub battery_single: Option<u8>,
    pub tws: Option<Battery>,
    pub name: Option<String>,
    pub firmware: Option<String>,
    pub values: BTreeMap<u8, u8>,
    pub unsupported: Vec<u8>,
    pub is_runinfo: bool,
}

pub fn interpret(f: &Frame) -> Update {
    let mut u = Update::default();
    match f.opcode {
        OP_GET_INFO if f.ftype == TYPE_RESPONSE => {
            // corpo: <status> <sn> <len> <id> <valores..>
            let body = &f.raw[7..f.raw.len() - 3];
            if body.len() >= 5 {
                match body[3] {
                    // N55: 00 <sn> 04 02 <pct>
                    0x02 if body[4] <= 100 => u.battery_single = Some(body[4]),
                    // info bit 0: nome (texto com zeros no fim)
                    0x00 => {
                        let t: Vec<u8> = body[4..].iter().copied().take_while(|&b| b != 0).collect();
                        u.name = Some(String::from_utf8_lossy(&t).trim().to_string());
                    }
                    // info bit 1: versão do firmware em bytes (ex.: 10 10 36 00 00 00)
                    0x01 => {
                        let v: Vec<String> = body[4..].iter().rev().skip_while(|&&b| b == 0).collect::<Vec<_>>().into_iter().rev().map(|b| format!("{b:02x}")).collect();
                        if !v.is_empty() {
                            u.firmware = Some(v.join("."));
                        }
                    }
                    INFO_TWS_BATTERY if body.len() >= 7 => {
                        let lvl = |b: u8| if b != 0xFF && (b & 0x7F) <= 100 { Some(b & 0x7F) } else { None };
                        u.tws = Some(Battery { single: None, left: lvl(body[4]), right: lvl(body[5]), case: lvl(body[6]), ..Default::default() });
                    }
                    _ => {}
                }
            }
        }
        OP_REPORT => {
            if let Some(v) = f.tlvs.get(&0x05) {
                if v.len() == 1 && v[0] <= 100 {
                    u.battery_single = Some(v[0]);
                }
            }
            if let Some(v) = f.tlvs.get(&0x08) {
                if v.len() == 1 {
                    u.values.insert(ORD_ANC, v[0]);
                }
            }
        }
        OP_GET_RUN_INFO => {
            u.is_runinfo = true;
            for (&ord, v) in &f.tlvs {
                if v.len() != 1 {
                    continue;
                }
                if v[0] == UNSUPPORTED {
                    u.unsupported.push(ord);
                } else {
                    u.values.insert(ord, v[0]);
                }
            }
        }
        _ => {}
    }
    u
}

// ───────── Fast Pair (canal 10) ─────────
/// O que um celular Android manda ao abrir o Message Stream: tipo de plataforma
/// (Android, SDK 31), pedido de componentes ativos e pedido de capacidades.
/// Alguns fones só mandam bateria/modelo depois disso.
pub const FASTPAIR_HELLO: [&[u8]; 3] = [
    &[0x05, 0x01, 0x00, 0x02, 0x01, 0x1F],
    &[0x03, 0x05, 0x00, 0x00],
    &[0x08, 0x01, 0x00, 0x00],
];
pub fn parse_fastpair(data: &[u8]) -> Vec<(u8, u8, Vec<u8>)> {
    let mut out = vec![];
    let mut i = 0;
    while i + 4 <= data.len() {
        let n = ((data[i + 2] as usize) << 8) | data[i + 3] as usize;
        if i + 4 + n > data.len() {
            break;
        }
        out.push((data[i], data[i + 1], data[i + 4..i + 4 + n].to_vec()));
        i += 4 + n;
    }
    out
}

/// bit7 = carregando, bits 0-6 = nível; 0xff = desconhecido.
pub fn fastpair_battery(v: &[u8]) -> Battery {
    let lvl = |b: Option<&u8>| match b {
        Some(&b) if b != 0xFF && (b & 0x7F) <= 100 => Some(b & 0x7F),
        _ => None,
    };
    Battery { single: None, left: lvl(v.first()), right: lvl(v.get(1)), case: lvl(v.get(2)), ..Default::default() }
}

#[derive(Debug, Default, Clone)]
pub struct FastPairInfo {
    pub battery: Option<Battery>,
    pub firmware: Option<String>,
}

pub fn fastpair_info(data: &[u8]) -> FastPairInfo {
    let mut info = FastPairInfo::default();
    for (g, c, v) in parse_fastpair(data) {
        if g != 0x03 {
            continue;
        }
        match c {
            0x03 => info.battery = Some(fastpair_battery(&v)),
            0x09 => info.firmware = Some(String::from_utf8_lossy(&v).into_owned()),
            _ => {}
        }
    }
    info
}

#[allow(dead_code)]
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gestures() {
        assert_eq!(hex(&build_gesture(1, 1, 6, 7)), "aabbcc c0 f2 0007 07 05 00 02 01 01 06 ddeeff".replace(' ', ""));
        assert_eq!(hex(&build_get_gestures(3)), "aabbccc0f300030300 02ddeeff".replace(' ', ""));
        let g = [(255, 255), (1, 1), (2, 3), (6, 6)];
        assert_eq!(parse_gestures(&gestures_string(&g)), Some(g));
        assert_eq!(gesture_fun_parse("vol+"), Some(4));
    }

    #[test]
    fn custom_eq() {
        // mesmo texto que o app gera para o padrão (assets/eq/s35/default_eq.txt + ",")
        let flat = "0.0,0.0,10,1,0.0,31,1.0,1,0.0,62,1.0,1,0.0,125,1.0,1,0.0,250,1.0,1,0.0,500,1.0,1,0.0,1000,1.0,1,0.0,2000,1.0,1,0.0,4000,1.0,1,0.0,8000,1.0,1,0.0,16000,1.0,";
        assert_eq!(custom_eq_text(&[0; 10]), format!("{flat}\n{flat}"));
        let g = parse_gains("-12,1,0,0,0,2,2,2,4,0").unwrap();
        assert!(custom_eq_text(&g).starts_with("0.0,0.0,10,1,-12.0,31,1.0,1,1.0,62,1.0,"));
        let f = build_custom_eq(&[0; 10], 5);
        let n = custom_eq_text(&[0; 10]).len();
        assert_eq!(&f[..8], &[0xAA, 0xBB, 0xCC, 0xC0, 0x12, ((n + 4) >> 8) as u8, (n + 4) as u8, 5]);
        assert_eq!(&f[8..11], &[(n >> 8) as u8, n as u8, 1]);
        assert!(parse_gains("1,2,3").is_none());
        assert!(parse_gains("13,0,0,0,0,0,0,0,0,0").is_none());
    }

    #[test]
    fn about() {
        let name = p_hex("aabbcc00020019000114004841594c4f5520466c6f7762756473204e35350000ddeeff");
        assert_eq!(interpret(&parse_frame(&name).unwrap()).name.as_deref(), Some("HAYLOU Flowbuds N55"));
        let fw = p_hex("aabbcc0002000a00020701101036000000ddeeff");
        assert_eq!(interpret(&parse_frame(&fw).unwrap()).firmware.as_deref(), Some("10.10.36"));
    }

    fn p_hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn tws_battery() {
        let raw = [0xaa,0xbb,0xcc,0x00,0x02,0x00,0x08,0x00,0x0b,0x04,0x0a,0x64,0x5a,0xff,0x00,0xdd,0xee,0xff];
        let u = interpret(&parse_frame(&raw).unwrap());
        assert_eq!(u.tws, Some(Battery { single: None, left: Some(100), right: Some(90), case: None, ..Default::default() }));
        assert_eq!(u.battery_single, None);
        let raw = [0xaa,0xbb,0xcc,0x00,0x02,0x00,0x05,0x00,0x03,0x04,0x02,0x64,0xdd,0xee,0xff];
        assert_eq!(interpret(&parse_frame(&raw).unwrap()).battery_single, Some(100));
    }

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    // capturas reais do N55 do Felipe (09/12/2026)
    const CH11: &str = "aabbcc000200050002040232ddeeffaabbcc0009001d0009020900020a01020b00020c06020f00021200021300021400021501ddeeff";
    const CH10: &str = "0301000322818603020006c35adb80314e030300033209ff03090005312e302e30030a00080102030405060708";

    #[test]
    fn builds_match_python_and_s30() {
        assert_eq!(hex(&build_set(ATTR_ANC, 1, 1)), "aabbcc8008000401020401ddeeff");
        assert_eq!(hex(&build_set(ATTR_GAME, 1, 1)), "aabbcc8008000401020501ddeeff");
        assert_eq!(hex(&build_get_battery(2)), "aabbccc00200050200000004ddeeff");
        assert_eq!(bitmask(&[ORD_ANC, ORD_GAME]), 0x0a00);
    }

    #[test]
    fn n55_battery_and_runinfo() {
        let data = unhex(CH11);
        let fr = split_frames(&data);
        assert_eq!(fr.len(), 2);
        assert_eq!(interpret(&parse_frame(fr[0]).unwrap()).battery_single, Some(50));
        let u = interpret(&parse_frame(fr[1]).unwrap());
        assert!(u.is_runinfo);
        assert_eq!(u.values.get(&ORD_ANC), Some(&0));
        assert_eq!(u.values.get(&ORD_EQ), Some(&6));
        assert_eq!(u.values.get(&ORD_WEAR), Some(&1));
        assert_eq!(u.values.len(), 9);
    }

    #[test]
    fn n55_adaptive_readback() {
        let f = unhex("aabbcc0009001d0009020904020a01020b00020c00020f00021200021300021400021501ddeeff");
        let u = interpret(&parse_frame(&f).unwrap());
        assert_eq!(u.values.get(&ORD_ANC).copied().and_then(Anc::from_value), Some(Anc::Adaptive));
        let ack = parse_frame(&unhex("aabbcc000800020003ddeeff")).unwrap();
        assert_eq!(ack.opcode, OP_SET_INFO);
        assert!(ack.tlvs.is_empty());
    }

    #[test]
    fn n55_fastpair() {
        let i = fastpair_info(&unhex(CH10));
        let b = i.battery.unwrap();
        assert_eq!((b.left, b.right, b.case), (Some(50), Some(9), None));
        assert_eq!(i.firmware.as_deref(), Some("1.0.0"));
    }

    #[test]
    fn eq_and_anc_names() {
        assert_eq!(eq_parse("grave"), Some((6, 2)));
        assert_eq!(eq_parse("classico"), Some((3, 5)));
        assert_eq!(eq_name(6), "Personalizado");
        assert_eq!(Anc::parse("adaptativo"), Some(Anc::Adaptive));
        assert_eq!(Anc::Adaptive as u8, 4);
    }

    #[test]
    fn rejects_bad_frames() {
        assert!(parse_frame(&[0xaa, 0xbb, 0xcc, 0]).is_none());
        let mut b = unhex("aabbcc000200050002040232ddeeff");
        b.remove(10);
        assert!(parse_frame(&b).is_none());
    }
}
