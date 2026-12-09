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
  watch [segundos]           mostra mudanças feitas no celular ou nos toques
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
    let mac = match device::resolve_mac(mac_arg.as_deref()) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("Erro: {e}");
            return 1;
        }
    };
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
