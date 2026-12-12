//! Linha de comando: `haylou-n55.exe status | anc <modo> | game on|off | eq <preset> | watch`
use crate::device::{self, Device};
use crate::protocol::{self as p, Anc};
use std::time::Duration;

const HELP: &str = "Haylou N55 — controle pelo PC

Uso: haylou-n55.exe [--mac DCB7DB80314E] <comando>

Sem comando abre a janela.

Comandos:
  status                     bateria, modo de ruído, EQ e recursos
  anc <anc|adaptativo|transparencia|off>
  game <on|off>
  eq <padrão|pop|grave|rock|suave|clássico>
  eq-custom <10 ganhos>      EQ personalizado, de -12 a 12, das barras 31 Hz .. 16 kHz
                             ex.: eq-custom -12 1 0 0 0 2 2 2 4 0
  eq-raw \"<texto>\"            diagnóstico: manda o texto do EQ como o app (ganhoE,ganhoD,N,tipo,ganho,freq,Q,...)
  toque <tipo> <esq> <dir>   muda um toque. tipo: unico|duplo|triplo|longo
                             função: nada|play|anterior|proxima|vol+|vol-|anc|assistente
                             ex.: toque duplo play anc
  toques                     diagnóstico: lê a configuração dos toques (resposta crua)
  toques-padrao              volta os 4 toques para o padrão do N55
  watch [segundos]           mostra mudanças feitas no celular ou nos toques
  fastpair [segundos]        diagnóstico do canal da bateria esquerdo/direito/estojo
  scan                       diagnóstico: pergunta ao fone cada informação do protocolo HOP
  watch-all [segundos]       diagnóstico: mostra QUALQUER informação do fone que mudar
  eq-probe                   diagnóstico: só LEITURAS, procura onde o fone guarda o EQ personalizado
  ble [segundos]             diagnóstico: escuta a bateria anunciada por Bluetooth LE (Fast Pair)
  help";

fn on(s: &str) -> Option<bool> {
    match s.to_lowercase().as_str() {
        "on" | "1" | "liga" | "ligar" | "sim" => Some(true),
        "off" | "0" | "desliga" | "desligar" | "nao" | "não" => Some(false),
        _ => None,
    }
}

fn print_status(d: &Device) {
    let st = d.state();
    println!("Bateria: {}", st.battery().summary());
    if let Some(fw) = &st.firmware {
        println!("Firmware: {fw}");
    }
    let anc = st.values.get(&p::ORD_ANC).copied();
    println!(
        "Modo de ruído: {}",
        anc.map(|v| Anc::from_value(v).map(|a| a.name().to_string()).unwrap_or(format!("valor {v}")))
            .unwrap_or("?".into())
    );
    if let Some(eq) = st.values.get(&p::ORD_EQ) {
        println!("EQ: {}", p::eq_name(*eq));
    }
    let yn = |o: u8| match st.values.get(&o) {
        Some(1) => "ligado",
        Some(0) => "desligado",
        Some(_) => "?",
        None => "sem resposta",
    };
    println!("Game Mode: {}", yn(p::ORD_GAME));
    println!("Detecção de uso: {}", yn(p::ORD_WEAR));
    println!("Auto-play: {}", yn(p::ORD_AUTOPLAY));
}

fn report(got: Option<u8>, expected: u8) {
    if got == Some(expected) {
        println!("Confirmado pelo fone.");
    } else {
        println!("Atenção: o fone reporta {got:?} (esperado {expected}).");
    }
}

pub fn run(args: Vec<String>) -> i32 {
    let mut args = args;
    let mut mac_arg = None;
    if let Some(i) = args.iter().position(|a| a == "--mac" || a == "-m") {
        if i + 1 < args.len() {
            mac_arg = Some(args.remove(i + 1));
        }
        args.remove(i);
    }
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("help");
    if matches!(cmd, "help" | "-h" | "--help") {
        println!("{HELP}");
        return 0;
    }
    if cmd == "ble" {
        return ble_dump(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(30));
    }
    let mac = match device::resolve_mac(mac_arg.as_deref()) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("Erro: {e}");
            return 1;
        }
    };
    if cmd == "scan" {
        return hop_scan(mac);
    }
    if cmd == "toque" || cmd == "toques" || cmd == "toques-padrao" {
        let mut frames: Vec<(String, Vec<u8>)> = vec![];
        if cmd == "toque" {
            let t = args.get(1).and_then(|s| p::gesture_type_parse(s));
            let l = args.get(2).and_then(|s| p::gesture_fun_parse(s));
            let r = args.get(3).and_then(|s| p::gesture_fun_parse(s));
            let (Some(t), Some(l), Some(r)) = (t, l, r) else {
                println!("use: toque <unico|duplo|triplo|longo> <esquerdo> <direito>\nfunções: nada play anterior proxima vol+ vol- anc assistente");
                return 1;
            };
            println!(
                "{}: esquerdo = {}, direito = {}",
                p::GESTURE_TYPES[t as usize],
                p::gesture_fun_name(l),
                p::gesture_fun_name(r)
            );
            frames.push(("mudar".into(), p::build_gesture(t, l, r, 1)));
        }
        if cmd == "toques-padrao" {
            for (t, (l, r)) in p::GESTURE_DEFAULTS.iter().enumerate() {
                frames.push((p::GESTURE_TYPES[t].into(), p::build_gesture(t as u8, *l, *r, t as u8 + 1)));
            }
        }
        frames.push(("ler".into(), p::build_get_gestures(9)));
        return raw_exchange(mac, &frames);
    }
    if cmd == "eq-probe" {
        return eq_probe(mac);
    }
    if cmd == "watch-all" {
        return watch_all(mac, args.get(1).and_then(|s| s.parse().ok()).unwrap_or(300));
    }
    if cmd == "fastpair" {
        return fastpair_dump(mac, args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20));
    }
    let d = match Device::connect(mac, None) {
        Ok(d) => d,
        Err(e) => {
            eprintln!(
                "Erro ao conectar em {}: {e}\nO fone está fora do estojo e conectado ao PC?",
                crate::rfcomm::fmt_mac(mac)
            );
            return 1;
        }
    };
    println!("Conectado em {} HAYLOU Flowbuds N55", crate::rfcomm::fmt_mac(mac));
    let arg1 = args.get(1).map(|s| s.as_str()).unwrap_or("");
    let res: std::io::Result<i32> = (|| {
        match cmd {
            "status" => {
                d.refresh_wait(Duration::from_secs(3))?;
                // bateria E/D/estojo chega pelo canal Fast Pair, em paralelo
                let end = std::time::Instant::now() + Duration::from_secs(4);
                while d.state().fastpair.is_none() && std::time::Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(100));
                }
                print_status(&d);
            }
            "anc" => {
                let Some(m) = Anc::parse(arg1) else {
                    println!("modos: anc, adaptativo, transparencia, off");
                    return Ok(1);
                };
                println!("Enviado: {}", m.name());
                report(d.set_confirm(p::ATTR_ANC, m as u8, p::ORD_ANC)?, m as u8);
            }
            "game" => {
                let Some(b) = on(arg1) else {
                    println!("use: game on | game off");
                    return Ok(1);
                };
                println!("Enviado: Game Mode {}", if b { "ON" } else { "OFF" });
                report(d.set_confirm(p::ATTR_GAME, b as u8, p::ORD_GAME)?, b as u8);
            }
            "eq" => {
                let Some((w, r)) = p::eq_parse(arg1) else {
                    let names: Vec<_> = p::EQ_PRESETS.iter().map(|x| x.0).collect();
                    println!("presets: {}", names.join(", "));
                    return Ok(1);
                };
                println!("Enviado: EQ {arg1}");
                report(d.set_confirm(p::ATTR_EQ, w, p::ORD_EQ)?, r);
            }
            "eq-custom" => {
                let txt = args[1..].join(" ");
                let Some(g) = p::parse_gains(&txt) else {
                    println!("use: eq-custom <10 números de -12 a 12>  (31 62 125 250 500 1k 2k 4k 8k 16k)");
                    return Ok(1);
                };
                println!("Enviado: EQ personalizado {}", p::gains_string(&g));
                d.set_custom_eq(&g)?;
                std::thread::sleep(Duration::from_millis(800));
                d.refresh_wait(Duration::from_secs(3))?;
                let got = d.state().values.get(&p::ORD_EQ).copied();
                match got {
                    Some(v) if v == p::EQ_CUSTOM_READ => println!("Confirmado: o fone está no EQ Personalizado."),
                    Some(v) => println!("Atenção: o fone reporta EQ {} ({v}), não Personalizado.", p::eq_name(v)),
                    None => println!("Sem resposta do fone sobre o EQ."),
                }
            }
            "eq-raw" => {
                let txt = p::eq_raw_text(&args[1..].join(" "));
                println!("Enviado ({} bytes): {}", txt.len(), txt.lines().next().unwrap_or(""));
                d.send_eq_text(&txt)?;
                std::thread::sleep(Duration::from_millis(800));
                d.refresh_wait(Duration::from_secs(3))?;
                let got = d.state().values.get(&p::ORD_EQ).copied();
                println!("EQ agora: {}", got.map(|v| p::eq_name(v).to_string()).unwrap_or("sem resposta".into()));
            }
            "watch" => {
                let secs: u64 = arg1.parse().unwrap_or(180);
                println!("Mude no celular ou nos toques. Ctrl+C para sair.\n");
                let end = std::time::Instant::now() + Duration::from_secs(secs);
                let mut last = String::new();
                while std::time::Instant::now() < end && d.is_connected() {
                    d.refresh_wait(Duration::from_secs(2))?;
                    let st = d.state();
                    let g = |o| st.values.get(&o).map(|v| v.to_string()).unwrap_or("?".into());
                    let line = format!(
                        "ANC={} EQ={} Game={} Uso={} | bateria {}",
                        g(p::ORD_ANC), g(p::ORD_EQ), g(p::ORD_GAME), g(p::ORD_WEAR), st.battery().summary()
                    );
                    if line != last {
                        println!("{line}");
                        last = line;
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
            other => {
                println!("Comando desconhecido: {other}\n\n{HELP}");
                return Ok(1);
            }
        }
        Ok(0)
    })();
    d.close();
    match res {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Erro: {e}");
            1
        }
    }
}

/// Diagnóstico: abre só o canal Fast Pair (10), manda o "olá" do Android e mostra tudo que chega.
fn fastpair_dump(mac: u64, secs: u64) -> i32 {
    use crate::rfcomm::Socket;
    let s = match Socket::connect(mac, p::FASTPAIR_CHANNEL) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Canal 10 não abriu: {e}\n(feche o Haylou N55 da bandeja antes: clique direito no ícone > Sair)");
            return 1;
        }
    };
    println!("Canal 10 aberto. Ouvindo {secs} s. Tire e coloque um fone no estojo durante o teste.");
    let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
    let t0 = std::time::Instant::now();
    let mut sent = false;
    let mut buf = [0u8; 512];
    while t0.elapsed() < Duration::from_secs(secs) {
        if !sent && t0.elapsed() > Duration::from_secs(3) {
            println!("[{:>5.1}s] enviando olá do Android", t0.elapsed().as_secs_f32());
            for m in p::FASTPAIR_HELLO {
                let _ = s.send_all(m);
            }
            sent = true;
        }
        match s.recv(&mut buf) {
            Ok(0) => {
                println!("canal fechado pelo fone");
                break;
            }
            Ok(n) => {
                println!("[{:>5.1}s] {}", t0.elapsed().as_secs_f32(), p::hex(&buf[..n]));
                for (g, c, v) in p::parse_fastpair(&buf[..n]) {
                    let what = match (g, c) {
                        (0x03, 0x03) => format!("bateria {:?}", p::fastpair_battery(&v)),
                        (0x03, 0x09) => format!("firmware {}", String::from_utf8_lossy(&v)),
                        (0x03, 0x01) => format!("modelo {}", p::hex(&v)),
                        _ => format!("grupo {g:02x} código {c:02x} dados {}", p::hex(&v)),
                    };
                    println!("         {what}");
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => {
                println!("erro: {e}");
                break;
            }
        }
    }
    s.shutdown();
    0
}

/// Diagnóstico: no canal 11, pede cada bit de "info" (op 02) e de "run-info" (op 09) e mostra a resposta crua.
fn hop_scan(mac: u64) -> i32 {
    use crate::rfcomm::Socket;
    let s = match Socket::connect(mac, p::HOP_CHANNEL) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Canal 11 não abriu: {e}\n(feche o Haylou N55 da bandeja antes)");
            return 1;
        }
    };
    let _ = s.set_read_timeout(Some(Duration::from_millis(150)));
    let mut sn = 0u8;
    let mut buf = [0u8; 1024];
    for (op, nome) in [(p::OP_GET_INFO, "info"), (p::OP_GET_RUN_INFO, "run-info")] {
        println!("== {nome} (op {op:02x}) ==");
        for bit in 0..32u32 {
            sn = sn % 0xFE + 1;
            if s.send_all(&p::build_read(op, 1u32 << bit, sn)).is_err() {
                println!("envio falhou");
                return 1;
            }
            let mut got = vec![];
            let end = std::time::Instant::now() + Duration::from_millis(450);
            while std::time::Instant::now() < end {
                match s.recv(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => got.extend_from_slice(&buf[..n]),
                    Err(_) => {}
                }
            }
            let txt = if got.is_empty() { "(nada)".to_string() } else { p::hex(&got) };
            println!("bit {bit:>2}: {txt}");
        }
    }
    s.shutdown();
    0
}

/// Diagnóstico: escuta anúncios BLE do Fast Pair (0xFE2C) e mostra a bateria que vier neles.
#[cfg(windows)]
fn ble_dump(secs: u64) -> i32 {
    println!("Escutando Bluetooth LE por {secs} s (abra e feche o estojo, tire um fone)...");
    let w = match crate::ble::watch::start(|addr, rssi, data| {
        let parsed = match crate::ble::parse_fastpair_adv(&data) {
            Some((b, c)) => format!(
                "E {:?}{} · D {:?}{} · estojo {:?}{}",
                b.left, if c[0] { "⚡" } else { "" },
                b.right, if c[1] { "⚡" } else { "" },
                b.case, if c[2] { "⚡" } else { "" }
            ),
            None => "sem bateria (modo pareamento ou outro aparelho)".into(),
        };
        println!("{} {:>4} dBm  {}  -> {}", crate::rfcomm::fmt_mac(addr), rssi, p::hex(&data), parsed);
    }) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("Não consegui ligar o scanner BLE: {e}");
            return 1;
        }
    };
    std::thread::sleep(Duration::from_secs(secs));
    let _ = w.Stop();
    0
}
#[cfg(not(windows))]
fn ble_dump(_secs: u64) -> i32 {
    eprintln!("só no Windows");
    1
}

/// Diagnóstico: lê tudo (info 0..16 e run-info 2..23) a cada ~2 s e imprime só o que mudar.
fn watch_all(mac: u64, secs: u64) -> i32 {
    use crate::rfcomm::Socket;
    use std::collections::BTreeMap;
    let s = match Socket::connect(mac, p::HOP_CHANNEL) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Canal 11 não abriu: {e}\n(feche o Haylou N55 da bandeja antes)");
            return 1;
        }
    };
    let _ = s.set_read_timeout(Some(Duration::from_millis(60)));
    println!("Observando por {secs} s. Mexa em UMA coisa por vez (app do celular ou toques no fone)");
    println!("e anote o que fez; cada mudança aparece aqui com o horário. Ctrl+C para sair.\n");
    let t0 = std::time::Instant::now();
    let mut last: BTreeMap<String, String> = BTreeMap::new();
    let mut sn = 0u8;
    let mut buf = [0u8; 2048];
    let mut first = true;
    while t0.elapsed() < Duration::from_secs(secs) {
        let mut data = vec![];
        let mut ask = |op: u8, mask: u32, data: &mut Vec<u8>| {
            sn = sn % 0xFE + 1;
            let _ = s.send_all(&p::build_read(op, mask, sn));
            let end = std::time::Instant::now() + Duration::from_millis(140);
            while std::time::Instant::now() < end {
                if let Ok(n) = s.recv(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    data.extend_from_slice(&buf[..n]);
                }
            }
        };
        for bit in 0..17u32 {
            ask(p::OP_GET_INFO, 1 << bit, &mut data);
        }
        ask(p::OP_GET_RUN_INFO, 0x00FF_FFFC, &mut data);
        let mut now: BTreeMap<String, String> = BTreeMap::new();
        for fr in p::split_frames(&data) {
            let Some(f) = p::parse_frame(fr) else { continue };
            if f.opcode == p::OP_GET_INFO {
                let body = &f.raw[7..f.raw.len() - 3];
                if body.len() > 4 {
                    now.insert(format!("info {:02}", body[3]), p::hex(&body[4..]));
                }
            } else if f.opcode == p::OP_GET_RUN_INFO {
                for (k, v) in &f.tlvs {
                    now.insert(format!("run  {:02}", k), p::hex(v));
                }
            } else {
                println!("[{}] outro frame: {}", hora(), p::hex(fr));
            }
        }
        for (k, v) in &now {
            match last.get(k) {
                Some(old) if old != v => println!("[{}] {k}: {old} -> {v}", hora()),
                None if !first => println!("[{}] {k}: (novo) {v}", hora()),
                _ => {}
            }
        }
        if first {
            println!("[{}] estado inicial: {} itens lidos", hora(), now.len());
            for (k, v) in &now {
                println!("          {k} = {v}");
            }
            first = false;
        }
        last.extend(now);
        std::thread::sleep(Duration::from_millis(500));
    }
    s.shutdown();
    0
}

/// Horário local aproximado (UTC-3, Brasília) só para o diagnóstico.
fn hora() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let l = (t + 86400 - 3 * 3600) % 86400;
    format!("{:02}:{:02}:{:02}", l / 3600, (l / 60) % 60, l % 60)
}

/// Diagnóstico do EQ personalizado: manda só pedidos de LEITURA (tipo c0) em opcodes vizinhos
/// do 0x12 (que o app usa para gravar as barras) e mostra o que o fone responde.
/// Manda quadros crus no canal 11 e mostra o que o fone responde (o app precisa estar fechado).
fn raw_exchange(mac: u64, frames: &[(String, Vec<u8>)]) -> i32 {
    use crate::rfcomm::Socket;
    let s = match Socket::connect(mac, p::HOP_CHANNEL) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Canal 11 não abriu: {e}\n(feche o Haylou N55 da bandeja antes)");
            return 1;
        }
    };
    let _ = s.set_read_timeout(Some(Duration::from_millis(100)));
    let mut buf = [0u8; 1024];
    for (label, f) in frames {
        println!("{label}: enviado {}", p::hex(f));
        let _ = s.send_all(f);
        let mut got = vec![];
        let end = std::time::Instant::now() + Duration::from_millis(800);
        while std::time::Instant::now() < end {
            if let Ok(n) = s.recv(&mut buf) {
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
            }
        }
        let frs = p::split_frames(&got);
        if frs.is_empty() {
            println!("  resposta: {}", if got.is_empty() { "(nada)".to_string() } else { p::hex(&got) });
        }
        for fr in frs {
            println!("  resposta: {}", p::hex(fr));
        }
    }
    s.shutdown();
    0
}

fn eq_probe(mac: u64) -> i32 {
    use crate::rfcomm::Socket;
    let s = match Socket::connect(mac, p::HOP_CHANNEL) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Canal 11 não abriu: {e}\n(feche o Haylou N55 da bandeja antes)");
            return 1;
        }
    };
    let _ = s.set_read_timeout(Some(Duration::from_millis(100)));
    let bodies: [&[u8]; 6] = [&[], &[0x00], &[0x01], &[0x06], &[0, 0, 0, 0], &[0xff, 0xff, 0xff, 0xff]];
    let mut sn = 0u8;
    let mut buf = [0u8; 1024];
    for op in [0x10u8, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18] {
        println!("== leitura op {op:02x} ==");
        for b in bodies {
            sn = sn % 0xFE + 1;
            let mut f = vec![0xAA, 0xBB, 0xCC, p::TYPE_READ, op];
            let n = b.len() + 1;
            f.extend_from_slice(&[(n >> 8) as u8, n as u8, sn]);
            f.extend_from_slice(b);
            f.extend_from_slice(&[0xDD, 0xEE, 0xFF]);
            let _ = s.send_all(&f);
            let mut got = vec![];
            let end = std::time::Instant::now() + Duration::from_millis(500);
            while std::time::Instant::now() < end {
                if let Ok(n) = s.recv(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    got.extend_from_slice(&buf[..n]);
                }
            }
            let txt = if got.is_empty() { "(nada)".to_string() } else { p::hex(&got) };
            println!("corpo [{}] -> {txt}", p::hex(b));
        }
    }
    s.shutdown();
    0
}
