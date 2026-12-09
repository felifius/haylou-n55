//! Janela (egui). A conexão roda numa thread separada para a janela nunca travar.
use crate::device::{self, Device};
use crate::protocol::{self as p, Anc};
use eframe::egui::{self, Color32, RichText};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

enum Cmd {
    Connect,
    Set { attr: u8, value: u8, ordinal: u8, expect: u8, label: String },
}

#[derive(Default)]
struct Shared {
    device: Option<Arc<Device>>,
    status: String,
    status_color: Option<Color32>,
}

pub struct App {
    tx: Sender<Cmd>,
    shared: Arc<Mutex<Shared>>,
}

const OK: Color32 = Color32::from_rgb(0x22, 0xD6, 0x7B);
const WARN: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);
const ERR: Color32 = Color32::from_rgb(0xFF, 0x3B, 0x5C);

fn accent(a: Anc) -> Color32 {
    match a {
        Anc::On => Color32::from_rgb(0xFF, 0x3B, 0x5C),
        Anc::Adaptive => Color32::from_rgb(0xA8, 0x55, 0xF7),
        Anc::Transparency => Color32::from_rgb(0x3B, 0x82, 0xF6),
        Anc::Off => Color32::from_rgb(0x64, 0x74, 0x8B),
    }
}

fn say(sh: &Arc<Mutex<Shared>>, ctx: &egui::Context, msg: impl Into<String>, c: Color32) {
    let mut s = sh.lock().unwrap();
    s.status = msg.into();
    s.status_color = Some(c);
    ctx.request_repaint();
}

fn worker(rx: Receiver<Cmd>, sh: Arc<Mutex<Shared>>, ctx: egui::Context) {
    loop {
        let cmd = match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let dev = sh.lock().unwrap().device.clone();
        match cmd {
            None => {
                // a cada 30 s: atualiza; se caiu, tenta reconectar
                match dev {
                    Some(d) if d.is_connected() => {
                        let _ = d.refresh();
                    }
                    _ => connect(&sh, &ctx),
                }
            }
            Some(Cmd::Connect) => connect(&sh, &ctx),
            Some(Cmd::Set { attr, value, ordinal, expect, label }) => {
                let Some(d) = dev.filter(|d| d.is_connected()) else {
                    say(&sh, &ctx, "não conectado — clique em Reconectar", WARN);
                    continue;
                };
                match d.set_confirm(attr, value, ordinal) {
                    Ok(Some(v)) if v == expect => say(&sh, &ctx, format!("{label} ✓"), OK),
                    Ok(v) => say(&sh, &ctx, format!("{label}: o fone não confirmou ({v:?})"), WARN),
                    Err(e) => say(&sh, &ctx, format!("erro: {e}"), ERR),
                }
            }
        }
    }
}

fn connect(sh: &Arc<Mutex<Shared>>, ctx: &egui::Context) {
    if let Some(old) = sh.lock().unwrap().device.take() {
        old.close();
    }
    say(sh, ctx, "conectando…", WARN);
    let mac = match device::resolve_mac(None) {
        Ok(m) => m,
        Err(e) => return say(sh, ctx, e, ERR),
    };
    let c2 = ctx.clone();
    let on_change: device::OnChange = Arc::new(move || c2.request_repaint());
    match Device::connect(mac, Some(on_change)) {
        Ok(d) => {
            let d = Arc::new(d);
            let _ = d.refresh_wait(Duration::from_secs(3));
            sh.lock().unwrap().device = Some(d);
            say(sh, ctx, "conectado", OK);
        }
        Err(e) => say(sh, ctx, format!("não conectou: {e}. O fone está conectado ao PC?"), ERR),
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> App {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (sh2, ctx) = (shared.clone(), cc.egui_ctx.clone());
        std::thread::spawn(move || worker(rx, sh2, ctx));
        tx.send(Cmd::Connect).ok();
        App { tx, shared }
    }

    fn send_set(&self, attr: u8, value: u8, ordinal: u8, expect: u8, label: String) {
        self.tx.send(Cmd::Set { attr, value, ordinal, expect, label }).ok();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let (dev, status, color) = {
            let s = self.shared.lock().unwrap();
            (s.device.clone(), s.status.clone(), s.status_color)
        };
        let st = dev.as_ref().map(|d| d.state()).unwrap_or_default();
        egui::Frame::central_panel(ui.style()).show(ui, |ui| {
            ui.heading(RichText::new("Haylou N55").size(26.0).strong());
            ui.horizontal(|ui| {
                ui.label(RichText::new(&status).color(color.unwrap_or(Color32::GRAY)));
                if dev.is_some() && !st.connected {
                    ui.label(RichText::new("(desconectado)").color(WARN));
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("🔋 {}", st.battery().summary())).size(16.0));
                if ui.button("Reconectar").clicked() {
                    self.tx.send(Cmd::Connect).ok();
                }
            });
            ui.separator();

            ui.label(RichText::new("Controle de ruído").strong());
            ui.horizontal_wrapped(|ui| {
                let cur = st.anc();
                for a in Anc::ALL {
                    let active = cur == Some(a);
                    let mut b = egui::Button::new(RichText::new(a.name()).size(15.0).color(
                        if active { Color32::WHITE } else { ui.visuals().text_color() },
                    ))
                    .min_size(egui::vec2(80.0, 34.0));
                    if active {
                        b = b.fill(accent(a));
                    }
                    if ui.add(b).clicked() {
                        self.send_set(p::ATTR_ANC, a as u8, p::ORD_ANC, a as u8, a.name().into());
                    }
                }
            });
            ui.separator();

            let mut game = st.values.get(&p::ORD_GAME) == Some(&1);
            if ui.checkbox(&mut game, "Game Mode (baixa latência)").changed() {
                let label = format!("Game Mode {}", if game { "ON" } else { "OFF" });
                self.send_set(p::ATTR_GAME, game as u8, p::ORD_GAME, game as u8, label);
            }
            ui.separator();

            ui.label(RichText::new("Equalizador").strong());
            let cur_eq = st.values.get(&p::ORD_EQ).copied();
            ui.horizontal_wrapped(|ui| {
                for (name, w, r) in p::EQ_PRESETS {
                    if ui.selectable_label(cur_eq == Some(r), name).clicked() {
                        self.send_set(p::ATTR_EQ, w, p::ORD_EQ, r, format!("EQ {name}"));
                    }
                }
            });
            if cur_eq == Some(p::EQ_CUSTOM_READ) {
                ui.label(RichText::new("● Personalizado (definido no app do celular)").small());
            }
            ui.separator();
            if let Some(fw) = &st.firmware {
                ui.label(RichText::new(format!("firmware {fw}")).small().weak());
            }
        });
    }
}

pub fn run() -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([400.0, 430.0])
            .with_title("Haylou N55"),
        ..Default::default()
    };
    eframe::run_native("Haylou N55", opts, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
