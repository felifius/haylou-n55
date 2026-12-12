//! App residente: ícone na bandeja, popup ao conectar e painel estilo Game Bar.
//! Uma única janela sem borda que muda de papel: escondida, popup ou painel.
use crate::device::{self, Device};
use crate::protocol::{self as p, Anc};
use crate::eq;
use crate::sys;
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const POPUP: Vec2 = Vec2::new(360.0, 214.0);
const PANEL: Vec2 = Vec2::new(340.0, 552.0);
const PANEL_MORE: Vec2 = Vec2::new(340.0, 612.0);
const EQ_WIN: Vec2 = Vec2::new(340.0, 660.0);
const TOUCH_WIN: Vec2 = Vec2::new(340.0, 492.0);
// cores da Xbox Game Bar (tema escuro do Windows 11)
const BG: Color32 = Color32::from_rgb(0x20, 0x20, 0x20);
const BORDER: Color32 = Color32::from_rgb(0x3A, 0x3A, 0x3A);
const CARD: Color32 = Color32::from_rgb(0x2D, 0x2D, 0x2D);
const CARD_HOVER: Color32 = Color32::from_rgb(0x38, 0x38, 0x38);
const CARD_LINE: Color32 = Color32::from_rgb(0x3D, 0x3D, 0x3D);
const SEP: Color32 = Color32::from_rgb(0x33, 0x33, 0x33);
const TRACK: Color32 = Color32::from_rgb(0x3A, 0x3A, 0x3A);
const TEXT: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
const DIM: Color32 = Color32::from_rgb(0x9E, 0x9E, 0x9E);
const ACCENT: Color32 = Color32::from_rgb(0x4C, 0xC2, 0xFF);
const ON_ACCENT: Color32 = Color32::from_rgb(0x00, 0x00, 0x00);
const YELLOW: Color32 = Color32::from_rgb(0xFC, 0xE1, 0x00);
const RED: Color32 = Color32::from_rgb(0xFF, 0x99, 0xA4);
// glifos da fonte de ícones do Windows (Segoe Fluent Icons / MDL2), os mesmos da Game Bar
const IC_MIN: &str = "\u{E921}";
const IC_CLOSE: &str = "\u{E8BB}";
const IC_CHEVRON: &str = "\u{E76C}";
const IC_CHARGING: &str = "\u{E945}";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Hidden,
    Popup,
    Panel,
}

enum Cmd {
    Set { attr: u8, value: u8, ordinal: u8 },
    CustomEq([i8; 10]),
    Gesture { gtype: u8, left: u8, right: u8 },
}

#[derive(Default)]
struct Shared {
    device: Option<Arc<Device>>,
    popup_request: bool,
    last_error: Option<String>,
    /// bateria de 1 em 1% do anúncio BLE (Fast Pair) e quando chegou
    ble: Option<(p::Battery, Instant)>,
}

/// Junta a bateria do canal de controle (10 em 10%) com a do anúncio BLE (1 em 1%, se recente).
fn with_ble(mut st: device::State, ble: &Option<(p::Battery, Instant)>) -> device::State {
    let b = merged_battery(&st, ble);
    st.fastpair = Some(b);
    st
}

fn merged_battery(st: &device::State, ble: &Option<(p::Battery, Instant)>) -> p::Battery {
    let mut b = st.battery();
    if let Some((x, t)) = ble {
        if t.elapsed() < Duration::from_secs(90) && st.connected {
            if x.left.is_some() || x.right.is_some() {
                b.left = x.left.or(b.left);
                b.right = x.right.or(b.right);
                b.charging[0] = x.charging[0];
                b.charging[1] = x.charging[1];
            }
            if x.case.is_some() {
                b.case = x.case;
                b.charging[2] = x.charging[2];
            }
        }
    }
    b
}

/// Liga o scanner BLE e guarda a bateria anunciada pelo NOSSO fone
/// (o endereço BLE muda, mas os 4 últimos bytes são os mesmos do endereço clássico).
#[cfg(windows)]
fn start_ble(sh: Arc<Mutex<Shared>>, ctx: egui::Context) -> Option<Box<dyn std::any::Any>> {
    let w = crate::ble::watch::start(move |addr, _rssi, data| {
        let Some((b, _)) = crate::ble::parse_fastpair_adv(&data) else { return };
        if b.left == Some(0) && b.right == Some(0) {
            return; // fones guardados / sem leitura
        }
        let mac = sh.lock().unwrap().device.as_ref().map(|d| d.mac);
        let mac = match mac {
            Some(m) => m,
            None => return,
        };
        if addr & 0xFFFF_FFFF != mac & 0xFFFF_FFFF {
            return;
        }
        sh.lock().unwrap().ble = Some((b, Instant::now()));
        ctx.request_repaint();
    })
    .ok()?;
    Some(Box::new(w))
}
#[cfg(not(windows))]
fn start_ble(_sh: Arc<Mutex<Shared>>, _ctx: egui::Context) -> Option<Box<dyn std::any::Any>> {
    None
}

/// Perfil sendo criado (idx None) ou editado.
struct EqEdit {
    idx: Option<usize>,
    name: String,
    gains: [i8; 10],
}

enum UiEvent {
    TogglePanel,
    ShowPanel,
    Quit,
    Autostart,
}

pub struct App {
    tx: Sender<Cmd>,
    shared: Arc<Mutex<Shared>>,
    events: Receiver<UiEvent>,
    mode: Mode,
    applied: Option<Mode>,
    popup_until: Instant,
    pending: Option<(u8, u8, Instant)>,
    /// (ordinal, quando) de um comando que o fone não aceitou
    rejected: Option<(u8, Instant)>,
    /// texto em destaque no popup (atalho, bateria baixa)
    alert: Option<(String, Color32)>,
    battery_warned: u8,
    more_open: bool,
    /// janela do equalizador (perfis do fone + perfis do PC)
    eq_win: bool,
    eq_pos: egui::Pos2,
    profiles: Vec<eq::Profile>,
    eq_active: Option<String>,
    eq_edit: Option<EqEdit>,
    /// janela "Toques dos fones" (abas Esquerdo/Direito)
    touch_win: bool,
    touch_pos: egui::Pos2,
    touch_side: usize,
    gestures: [(u8, u8); 4],
    touch_sent: Option<Instant>,
    was_focused: bool,
    shown_at: Instant,
    hotkey_label: String,
    _hotkeys: Option<GlobalHotKeyManager>,
    _ble: Option<Box<dyn std::any::Any>>,
    tray: Option<TrayIcon>,
    tray_tip: String,
    tray_level: u8,
    autostart_item: Option<CheckMenuItem>,
    logo: Option<egui::TextureHandle>,
}

// ───────── conexão em segundo plano ─────────
fn worker(rx: Receiver<Cmd>, sh: Arc<Mutex<Shared>>, ctx: egui::Context) {
    let mut next_try = Instant::now();
    loop {
        let dev = sh.lock().unwrap().device.clone();
        let connected = dev.as_ref().is_some_and(|d| d.is_connected());
        if !connected && Instant::now() >= next_try {
            if let Some(old) = sh.lock().unwrap().device.take() {
                old.close();
            }
            match device::resolve_mac(None) {
                Ok(mac) => {
                    let c2 = ctx.clone();
                    let on_change: device::OnChange = Arc::new(move || c2.request_repaint());
                    match Device::connect(mac, Some(on_change)) {
                        Ok(d) => {
                            let d = Arc::new(d);
                            let _ = d.refresh(); // a resposta chega pelo leitor e redesenha
                            let _ = d.request_about();
                            let mut s = sh.lock().unwrap();
                            s.device = Some(d);
                            s.popup_request = true;
                            s.last_error = None;
                        }
                        Err(e) => sh.lock().unwrap().last_error = Some(e.to_string()),
                    }
                }
                Err(e) => sh.lock().unwrap().last_error = Some(e),
            }
            next_try = Instant::now() + Duration::from_secs(3);
            ctx.request_repaint();
        }
        match rx.recv_timeout(Duration::from_secs(if connected { 30 } else { 1 })) {
            Ok(Cmd::Set { attr, value, ordinal }) => {
                if let Some(d) = sh.lock().unwrap().device.clone() {
                    let _ = d.set_confirm(attr, value, ordinal);
                }
                ctx.request_repaint();
            }
            Ok(Cmd::CustomEq(g)) => {
                if let Some(d) = sh.lock().unwrap().device.clone() {
                    if d.set_custom_eq(&g).is_ok() {
                        std::thread::sleep(Duration::from_millis(600));
                        let _ = d.refresh_wait(Duration::from_secs(3));
                    }
                }
                ctx.request_repaint();
            }
            Ok(Cmd::Gesture { gtype, left, right }) => {
                if let Some(d) = sh.lock().unwrap().device.clone() {
                    let _ = d.set_gesture(gtype, left, right);
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if let Some(d) = dev.filter(|d| d.is_connected()) {
                    let _ = d.refresh();
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

// ───────── ponte para o widget da Game Bar ─────────
fn state_json(sh: &Arc<Mutex<Shared>>) -> String {
    use crate::bridge::{js, opt};
    let s = sh.lock().unwrap();
    let st = with_ble(s.device.as_ref().map(|d| d.state()).unwrap_or_default(), &s.ble);
    let b = st.battery();
    let eq = st.values.get(&p::ORD_EQ).copied();
    format!(
        "{{\"ok\":true,\"connected\":{},\"charging\":[{},{},{}],\"left\":{},\"right\":{},\"case\":{},\"single\":{},\"anc\":{},\"game\":{},\"eq\":{},\"eq_name\":{},\"firmware\":{},\"error\":{}}}",
        st.connected,
        b.charging[0],
        b.charging[1],
        b.charging[2],
        opt(b.left),
        opt(b.right),
        opt(b.case),
        opt(b.single),
        opt(st.values.get(&p::ORD_ANC).copied()),
        opt(st.values.get(&p::ORD_GAME).copied()),
        opt(eq),
        eq.map(|e| js(p::eq_name(e))).unwrap_or("null".into()),
        st.firmware.as_deref().map(js).unwrap_or("null".into()),
        s.last_error.as_deref().map(js).unwrap_or("null".into()),
    )
}

fn start_bridge(sh: Arc<Mutex<Shared>>, tx: Sender<Cmd>, ctx: egui::Context) {
    let tx = Mutex::new(tx);
    let h: crate::bridge::Handler = Arc::new(move |line: &str| {
        let mut it = line.split_whitespace();
        let cmd = it.next().unwrap_or("").to_lowercase();
        let arg = it.collect::<Vec<_>>().join(" ");
        let set = |attr: u8, value: u8, ordinal: u8| {
            let _ = tx.lock().unwrap().send(Cmd::Set { attr, value, ordinal });
            ctx.request_repaint();
            "{\"ok\":true}".to_string()
        };
        let bad = || "{\"ok\":false,\"error\":\"comando inválido\"}".to_string();
        match cmd.as_str() {
            "" | "state" => state_json(&sh),
            "anc" => match arg.parse::<u8>().ok().and_then(Anc::from_value).or_else(|| Anc::parse(&arg)) {
                Some(a) => set(p::ATTR_ANC, a as u8, p::ORD_ANC),
                None => bad(),
            },
            "game" => match arg.as_str() {
                "1" | "on" => set(p::ATTR_GAME, 1, p::ORD_GAME),
                "0" | "off" => set(p::ATTR_GAME, 0, p::ORD_GAME),
                _ => bad(),
            },
            "eq" if arg.to_lowercase().starts_with("personalizado") || arg.to_lowercase() == "custom" => {
                let g = sys::config_get("eq_custom").and_then(|v| p::parse_gains(&v)).unwrap_or([0; 10]);
                let _ = tx.lock().unwrap().send(Cmd::CustomEq(g));
                ctx.request_repaint();
                "{\"ok\":true}".to_string()
            }
            "eq" => match p::eq_parse(&arg) {
                Some((w, _)) => set(p::ATTR_EQ, w, p::ORD_EQ),
                None => bad(),
            },
            _ => bad(),
        }
    });
    crate::bridge::start(h);
}

// ───────── ícone da bandeja (desenhado em código) ─────────
fn tray_icon_rgba(level: u8) -> tray_icon::Icon {
    // fones desenhados em assets/tray32.rgba + ponto de status no meio (cor = bateria do lado mais fraco)
    let n = 32usize;
    let mut px = include_bytes!("../assets/tray32.rgba").to_vec();
    if level == 0 {
        for a in px.iter_mut().skip(3).step_by(4) {
            *a /= 2; // desconectado: ícone apagado
        }
    } else {
        let col = match level {
            1 => [0x6C, 0xCB, 0x5F],
            2 => [0xFC, 0xE1, 0x00],
            _ => [0xFF, 0x99, 0xA4],
        };
        for y in 0..n {
            for x in 0..n {
                let (dx, dy) = (x as f32 - 15.5, y as f32 - 24.5);
                let d = (dx * dx + dy * dy).sqrt();
                let i = (y * n + x) * 4;
                if d < 4.2 {
                    px[i..i + 4].copy_from_slice(&[col[0], col[1], col[2], 255]);
                } else if d < 4.9 {
                    px[i + 3] = (px[i + 3] as f32 * (d - 4.2) / 0.7) as u8;
                }
            }
        }
    }
    tray_icon::Icon::from_rgba(px, n as u32, n as u32).expect("ícone")
}

fn battery_level(b: &p::Battery) -> u8 {
    let min = [b.left, b.right, b.single].iter().flatten().copied().min();
    match min {
        None => 0,
        Some(v) if v > 35 => 1,
        Some(v) if v > 15 => 2,
        Some(_) => 3,
    }
}

fn pct_color(v: Option<u8>) -> Color32 {
    match v {
        None => DIM,
        Some(v) if v > 35 => ACCENT,
        Some(v) if v > 15 => YELLOW,
        Some(_) => RED,
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, start_hidden: bool) -> App {
        let ctx = cc.egui_ctx.clone();
        style(&ctx);
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (sh2, c2) = (shared.clone(), ctx.clone());
        std::thread::spawn(move || worker(rx, sh2, c2));
        start_bridge(shared.clone(), tx.clone(), ctx.clone());

        let (etx, events) = mpsc::channel::<UiEvent>();

        // atalho do painel próprio
        let mut hotkey_label = String::new();
        let hk_mgr = GlobalHotKeyManager::new().ok();
        if let Some(m) = &hk_mgr {
            // Win+G fica para a Game Bar (onde está o widget); o painel próprio usa Ctrl+Alt+G
            let ctrl_alt_g = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyG);
            if m.register(ctrl_alt_g).is_ok() {
                hotkey_label = "Ctrl+Alt+G".into();
            }
        }
        {
            let (etx, c) = (etx.clone(), ctx.clone());
            GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
                if e.state == HotKeyState::Pressed {
                    let _ = etx.send(UiEvent::TogglePanel);
                    c.request_repaint();
                }
            }));
        }

        // bandeja (não existe na prévia de layout)
        let (tray, auto) = if std::env::var("HAYLOU_DEMO").is_ok() {
            (None, None)
        } else {
            let menu = Menu::new();
            let open = MenuItem::new("Abrir painel", true, None);
            let auto = CheckMenuItem::new("Iniciar com o Windows", true, sys::autostart_enabled(), None);
            let quit = MenuItem::new("Sair", true, None);
            let _ = menu.append(&open);
            let _ = menu.append(&auto);
            let _ = menu.append(&PredefinedMenuItem::separator());
            let _ = menu.append(&quit);
            let (open_id, auto_id, quit_id) = (open.id().clone(), auto.id().clone(), quit.id().clone());
            {
                let (etx, c) = (etx.clone(), ctx.clone());
                MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                    let ev = if e.id == open_id {
                        UiEvent::ShowPanel
                    } else if e.id == auto_id {
                        UiEvent::Autostart
                    } else if e.id == quit_id {
                        UiEvent::Quit
                    } else {
                        return;
                    };
                    let _ = etx.send(ev);
                    c.request_repaint();
                })));
            }
            {
                let (etx, c) = (etx.clone(), ctx.clone());
                TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        let _ = etx.send(UiEvent::TogglePanel);
                        c.request_repaint();
                    }
                }));
            }
            let tray = TrayIconBuilder::new()
                .with_icon(tray_icon_rgba(0))
                .with_tooltip("Haylou N55 · procurando o fone…")
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .build()
                .ok();
            (tray, Some(auto))
        };

        let ble = start_ble(shared.clone(), ctx.clone());
        App {
            tx,
            shared,
            events,
            mode: if start_hidden { Mode::Hidden } else { Mode::Panel },
            applied: None,
            popup_until: Instant::now(),
            pending: None,
            rejected: None,
            alert: None,
            battery_warned: 0,
            more_open: false,
            eq_win: false,
            eq_pos: egui::pos2(100.0, 100.0),
            profiles: eq::load(),
            eq_active: eq::active(),
            eq_edit: None,
            touch_win: false,
            touch_pos: egui::pos2(100.0, 100.0),
            touch_side: 0,
            gestures: sys::config_get("gestures").and_then(|v| p::parse_gestures(&v)).unwrap_or(p::GESTURE_DEFAULTS),
            touch_sent: None,
            was_focused: false,
            shown_at: Instant::now(),
            hotkey_label,
            _hotkeys: hk_mgr,
            _ble: ble,
            tray,
            tray_tip: String::new(),
            tray_level: 0,
            autostart_item: auto,
            logo: Some(ctx.load_texture(
                "logo",
                egui::ColorImage::from_rgba_unmultiplied([32, 32], include_bytes!("../assets/tray32.rgba")),
                egui::TextureOptions::LINEAR,
            )),
        }
    }

    /// Manda o comando e já mostra a escolha (`shown` = valor que o fone vai reportar) até ele confirmar.
    fn set(&mut self, attr: u8, value: u8, ordinal: u8, shown: u8) {
        self.pending = Some((ordinal, shown, Instant::now()));
        self.tx.send(Cmd::Set { attr, value, ordinal }).ok();
    }

    fn apply_mode(&mut self, ctx: &egui::Context) {
        if self.applied == Some(self.mode) {
            return;
        }
        self.applied = Some(self.mode);
        let ppp = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0);
        let wa = sys::work_area(); // pixels físicos
        let (l, t, r, b) = (wa.0 as f32 / ppp, wa.1 as f32 / ppp, wa.2 as f32 / ppp, wa.3 as f32 / ppp);
        let _ = (l, t);
        match self.mode {
            Mode::Hidden => ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false)),
            Mode::Popup => {
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(POPUP));
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(r - POPUP.x - 12.0, b - POPUP.y - 12.0)));
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            }
            Mode::Panel => {
                let size = self.panel_size();
                // janela normal: não fica por cima de tudo nem some ao clicar fora
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(r - size.x - 24.0, (t + 80.0).min(b - size.y - 12.0).max(t))));
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        self.shown_at = Instant::now();
        self.was_focused = false;
    }

    /// Mostra o popup por alguns segundos com um aviso (atalho, bateria).
    fn flash(&mut self, text: String, color: Color32, secs: u64) {
        self.alert = Some((text, color));
        if self.mode != Mode::Panel {
            self.mode = Mode::Popup;
            self.popup_until = Instant::now() + Duration::from_secs(secs);
        }
    }

    /// Aviso de bateria baixa: uma vez em 20% e outra em 10%; volta a avisar depois de carregar.
    fn check_battery(&mut self, st: &device::State) {
        let b = st.battery();
        let min = [b.left, b.right, b.single].iter().flatten().copied().filter(|&v| v > 0).min();
        let Some(min) = min else { return };
        let charging = b.charging[0] || b.charging[1];
        if min > 25 || charging {
            self.battery_warned = 0;
        } else if min <= 10 && self.battery_warned != 10 {
            self.battery_warned = 10;
            self.flash(format!("Bateria muito baixa: {min}%"), RED, 8);
        } else if min <= 20 && self.battery_warned == 0 {
            self.battery_warned = 20;
            self.flash(format!("Bateria baixa: {min}%"), YELLOW, 8);
        }
    }

    fn update_tray(&mut self, st: &device::State, connected: bool) {
        let b = st.battery();
        let tip = if connected {
            format!("Haylou N55 · {} · {}", b.summary(), st.anc().map(|a| a.name()).unwrap_or("?"))
        } else {
            "Haylou N55 · desconectado".to_string()
        };
        let level = if connected { battery_level(&b) } else { 0 };
        if let Some(t) = &self.tray {
            if tip != self.tray_tip {
                let _ = t.set_tooltip(Some(&tip));
                self.tray_tip = tip;
            }
            if level != self.tray_level {
                let _ = t.set_icon(Some(tray_icon_rgba(level)));
                self.tray_level = level;
            }
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Ok(m) = std::env::var("HAYLOU_DEMO") {
            // prévia de layout sem fone: HAYLOU_DEMO=popup|panel
            if self.applied.is_none() {
                self.mode = if m == "popup" { Mode::Popup } else { Mode::Panel };
                if m == "more" {
                    self.more_open = true;
                }
                if m.starts_with("eq") {
                    self.eq_win = true;
                    self.eq_pos = egui::pos2(1920.0 - 340.0 * 2.0 - 40.0, 80.0);
                    self.eq_active = Some("Jogos".into());
                }
                if m == "toques" {
                    self.touch_win = true;
                    self.touch_pos = egui::pos2(1920.0 - 340.0 * 2.0 - 40.0, 80.0);
                }
                if m == "eqedit" {
                    self.eq_edit = Some(EqEdit { idx: Some(1), name: "Jogos".into(), gains: [-4, -3, -2, -1, 0, 1, 3, 5, 4, 2] });
                }
                if m == "popup" {
                    self.alert = Some(("Bateria baixa: 18%".into(), YELLOW));
                }
                self.popup_until = Instant::now() + Duration::from_secs(60);
            }
        }
        let events: Vec<UiEvent> = self.events.try_iter().collect();
        for ev in events {
            match ev {
                UiEvent::TogglePanel => {
                    self.mode = if self.mode == Mode::Panel { Mode::Hidden } else { Mode::Panel };
                }
                UiEvent::ShowPanel => self.mode = Mode::Panel,
                UiEvent::Autostart => {
                    let on = !sys::autostart_enabled();
                    sys::set_autostart(on);
                    if let Some(i) = &self.autostart_item {
                        i.set_checked(sys::autostart_enabled());
                    }
                }
                UiEvent::Quit => {
                    self.tray = None;
                    std::process::exit(0);
                }
            }
        }
        let (dev, popup_req) = {
            let mut s = self.shared.lock().unwrap();
            let r = s.popup_request;
            s.popup_request = false;
            (s.device.clone(), r)
        };
        if popup_req && self.mode == Mode::Hidden {
            self.mode = Mode::Popup;
            self.popup_until = Instant::now() + Duration::from_secs(6);
        }
        let ble = self.shared.lock().unwrap().ble.clone();
        let st = with_ble(dev.as_ref().map(|d| d.state()).unwrap_or_default(), &ble);
        self.update_tray(&st, st.connected);
        if st.connected {
            self.check_battery(&st);
        }

        let hovered = ctx.input(|i| i.pointer.has_pointer());
        if self.mode == Mode::Popup && !hovered && Instant::now() > self.popup_until {
            self.mode = Mode::Hidden;
            self.alert = None;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.mode = Mode::Hidden;
        }
        self.apply_mode(ctx);
        if self.mode == Mode::Popup {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else {
            ctx.request_repaint_after(Duration::from_secs(2));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let dev = self.shared.lock().unwrap().device.clone();
        let ble = self.shared.lock().unwrap().ble.clone();
        let st = demo_state().unwrap_or_else(|| with_ble(dev.as_ref().map(|d| d.state()).unwrap_or_default(), &ble));
        let err = self.shared.lock().unwrap().last_error.clone();
        let frame = egui::Frame::new()
            .fill(BG)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin { left: 14, right: 6, top: 4, bottom: 12 });
        frame.show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            match self.mode {
                Mode::Popup => self.popup_ui(ui, &st),
                _ => self.panel_ui(ui, &st, err),
            }
        });
        if self.eq_win && self.mode == Mode::Panel {
            let ctx = ui.ctx().clone();
            self.eq_window(&ctx, &st);
        }
        if self.touch_win && self.mode == Mode::Panel {
            let ctx = ui.ctx().clone();
            self.touch_window(&ctx);
        }
    }
}

fn demo_state() -> Option<device::State> {
    std::env::var("HAYLOU_DEMO").ok()?;
    let mut st = device::State { connected: true, ..Default::default() };
    st.fastpair = Some(p::Battery { single: None, left: Some(80), right: Some(76), case: Some(30), charging: [false, true, false] });
    st.values.insert(p::ORD_ANC, 2);
    st.values.insert(p::ORD_GAME, 1);
    let eq = if std::env::var("HAYLOU_DEMO").is_ok_and(|m| m.starts_with("eq")) { p::EQ_CUSTOM_READ } else { 0 };
    st.values.insert(p::ORD_EQ, eq);
    st.values.insert(p::ORD_WEAR, 1);
    st.values.insert(p::ORD_AUTOPLAY, 1);
    st.values.insert(p::ORD_WIND, 0);
    st.hop_firmware = Some("10.10.36".into());
    Some(st)
}

// ───────── visual (Segoe UI + ícones do Windows, como a Game Bar) ─────────
fn load_font(names: &[&str]) -> Option<Vec<u8>> {
    let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Fonts");
    names.iter().find_map(|n| std::fs::read(dir.join(n)).ok())
}

fn style(ctx: &egui::Context) {
    use egui::{FontData, FontDefinitions, FontFamily};
    let mut fonts = FontDefinitions::default();
    let mut add = |key: &str, files: &[&str], family: FontFamily, first: bool| {
        if let Some(bytes) = load_font(files) {
            fonts.font_data.insert(key.into(), Arc::new(FontData::from_owned(bytes)));
            let list = fonts.families.entry(family).or_default();
            if first { list.insert(0, key.into()) } else { list.push(key.into()) }
        }
    };
    add("segoe", &["segoeui.ttf", "SegUIVar.ttf"], FontFamily::Proportional, true);
    add("icons", &["SegoeIcons.ttf", "segmdl2.ttf"], FontFamily::Proportional, false);
    add("segoe-sb", &["seguisb.ttf", "segoeui.ttf"], FontFamily::Name("sb".into()), true);
    add("icons", &["SegoeIcons.ttf", "segmdl2.ttf"], FontFamily::Name("icons".into()), true);
    // as famílias nomeadas precisam existir mesmo sem as fontes (Linux/teste)
    for fam in ["sb", "icons"] {
        let def = fonts.families[&FontFamily::Proportional].clone();
        let list = fonts.families.entry(FontFamily::Name(fam.into())).or_default();
        for f in def {
            if !list.contains(&f) {
                list.push(f);
            }
        }
    }
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = Color32::from_rgb(0x2B, 0x2B, 0x2B);
    v.window_stroke = Stroke::new(1.0, CARD_LINE);
    v.window_corner_radius = CornerRadius::same(6);
    v.menu_corner_radius = CornerRadius::same(6);
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = Stroke::new(1.0, ON_ACCENT);
    let w = &mut v.widgets;
    for (st, fill) in [(&mut w.inactive, CARD), (&mut w.hovered, CARD_HOVER), (&mut w.active, CARD_HOVER), (&mut w.open, CARD_HOVER)] {
        st.bg_fill = fill;
        st.weak_bg_fill = fill;
        st.bg_stroke = Stroke::new(1.0, CARD_LINE);
        st.corner_radius = CornerRadius::same(4);
        st.fg_stroke = Stroke::new(1.0, TEXT);
        st.expansion = 0.0;
    }
    w.noninteractive.bg_stroke = Stroke::new(1.0, SEP);
    w.noninteractive.fg_stroke = Stroke::new(1.0, DIM);
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(10.0, 6.0);
        s.spacing.interact_size.y = 32.0;
    });
}

fn sb(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).size(size).family(egui::FontFamily::Name("sb".into()))
}

/// Botão de ícone da barra de título (pin, fechar), com fundo só no hover.
fn title_button(ui: &mut egui::Ui, glyph: &str, size: f32, color: Color32, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(32.0, 30.0), egui::Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 4.0, CARD_HOVER);
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        glyph,
        egui::FontId::new(size, egui::FontFamily::Name("icons".into())),
        color,
    );
    resp.on_hover_text(tip).clicked()
}

fn separator(ui: &mut egui::Ui) {
    ui.add_space(2.0);
    let w = ui.available_width() - 8.0;
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 0.0, SEP);
    ui.add_space(2.0);
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(4.0);
    ui.label(sb(title, 14.0));
}

fn battery_block(ui: &mut egui::Ui, label: &str, v: Option<u8>, chg: bool, big: f32, w: f32) {
    ui.vertical(|ui| {
        ui.set_width(w);
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(label).color(DIM).size(12.0));
        let txt = v.map(|x| format!("{x}%")).unwrap_or("—".into());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(sb(txt, big).color(if v.is_some() { TEXT } else { DIM }));
            if chg {
                // raio da fonte de ícones do Windows = carregando
                ui.label(RichText::new(IC_CHARGING).size(big * 0.5).family(egui::FontFamily::Name("icons".into())).color(ACCENT))
                    .on_hover_text("Carregando");
            }
        });
        ui.add_space(4.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w - 12.0, 3.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 1.5, TRACK);
        if let Some(x) = v {
            let mut r = rect;
            r.set_width(rect.width() * x as f32 / 100.0);
            ui.painter().rect_filled(r, 1.5, pct_color(v));
        }
    });
}

fn battery_row(ui: &mut egui::Ui, b: &p::Battery, big: f32) {
    let full = ui.available_width() - 8.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if b.left.is_some() || b.right.is_some() || b.case.is_some() {
            let w = full / 3.0;
            battery_block(ui, "Esquerdo", b.left, b.charging[0], big, w);
            battery_block(ui, "Direito", b.right, b.charging[1], big, w);
            battery_block(ui, "Estojo", b.case, b.charging[2], big, w);
        } else {
            // só o nível geral (o canal Fast Pair ainda não respondeu)
            battery_block(ui, "Fones", b.single, false, big, full / 3.0);
        }
    });
}

/// Botão-ladrilho (como os botões do widget Capturar). Ligado = cor de destaque.
fn tile(ui: &mut egui::Ui, text: &str, on: bool, w: f32, h: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::click());
    let (fill, stroke, fg) = if on {
        (ACCENT, Stroke::NONE, ON_ACCENT)
    } else if resp.hovered() {
        (CARD_HOVER, Stroke::new(1.0, CARD_LINE), TEXT)
    } else {
        (CARD, Stroke::new(1.0, CARD_LINE), TEXT)
    };
    ui.painter().rect(rect, 4.0, fill, stroke, egui::StrokeKind::Inside);
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(13.0), fg);
    resp.clicked()
}

/// As 10 barras (31 Hz .. 16 kHz, -12 a +12). Devolve true ao soltar uma barra (hora de enviar).
fn gain_sliders(ui: &mut egui::Ui, gains: &mut [i8; 10], enabled: bool) -> bool {
    let col = (ui.available_width() - 8.0) / 10.0;
    let mut send = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.spacing_mut().slider_width = 120.0;
        for i in 0..10 {
            ui.allocate_ui_with_layout(Vec2::new(col, 168.0), egui::Layout::top_down(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("{:+}", gains[i]).replace("+0", "0")).size(11.0));
                let mut v = gains[i] as i32;
                let r = ui.add_enabled(
                    enabled,
                    egui::Slider::new(&mut v, p::EQ_MIN as i32..=p::EQ_MAX as i32).vertical().show_value(false).step_by(1.0),
                );
                if v as i8 != gains[i] {
                    gains[i] = v as i8;
                    if !r.dragged() {
                        send = true;
                    }
                }
                if r.drag_stopped() {
                    send = true;
                }
                ui.label(RichText::new(p::EQ_BAND_LABELS[i]).color(DIM).size(10.0));
            });
        }
    });
    send
}

/// Desenho simples de um fone (cabeça redonda + haste), espelhado para o lado direito.
fn earbud(painter: &egui::Painter, c: egui::Pos2, right: bool) {
    let dir = if right { 1.0 } else { -1.0 };
    let head = c + Vec2::new(-10.0 * dir, -12.0);
    let stem = egui::Rect::from_center_size(c + Vec2::new(4.0 * dir, 14.0), Vec2::new(14.0, 46.0));
    painter.rect_filled(stem, 7.0, Color32::from_gray(0xE6));
    painter.circle_filled(head, 22.0, Color32::from_gray(0xF2));
    painter.circle_filled(head + Vec2::new(-9.0 * dir, -2.0), 9.0, Color32::from_gray(0x55));
    // área de toque na haste
    painter.circle_stroke(stem.center() + Vec2::new(0.0, -10.0), 9.0, Stroke::new(1.5, ACCENT));
    painter.text(
        c + Vec2::new(40.0 * dir, -4.0),
        if right { egui::Align2::LEFT_CENTER } else { egui::Align2::RIGHT_CENTER },
        "toque aqui",
        egui::FontId::proportional(11.0),
        ACCENT,
    );
}

/// Linha clicável com seta, como "Gerenciar todos os dispositivos  >".
fn row_link(ui: &mut egui::Ui, text: &str) -> bool {
    let w = ui.available_width() - 8.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 40.0), egui::Sense::click());
    ui.painter().rect_filled(rect, 4.0, if resp.hovered() { CARD_HOVER } else { CARD });
    ui.painter().text(rect.left_center() + Vec2::new(12.0, 0.0), egui::Align2::LEFT_CENTER, text, egui::FontId::proportional(14.0), TEXT);
    ui.painter().text(
        rect.right_center() - Vec2::new(14.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        IC_CHEVRON,
        egui::FontId::new(12.0, egui::FontFamily::Name("icons".into())),
        TEXT,
    );
    resp.clicked()
}

/// Interruptor no estilo do Windows 11.
fn toggle(ui: &mut egui::Ui, on: bool) -> bool {
    let size = Vec2::new(40.0, 20.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let t = ui.ctx().animate_bool_responsive(resp.id, on);
    let r = rect.height() / 2.0;
    if on {
        ui.painter().rect_filled(rect, r, ACCENT);
    } else {
        ui.painter().rect(rect, r, Color32::TRANSPARENT, Stroke::new(1.0, DIM), egui::StrokeKind::Inside);
    }
    let x = egui::lerp((rect.left() + r)..=(rect.right() - r), t);
    let knob = if resp.hovered() { 7.0 } else { 6.0 };
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), knob, if on { ON_ACCENT } else { DIM });
    resp.clicked()
}

impl App {
    fn option_row(&mut self, ui: &mut egui::Ui, st: &device::State, title: &str, sub: &str, attr: u8, ord: u8) {
        if st.unsupported.contains(&ord) {
            return;
        }
        let Some(&v) = st.values.get(&ord) else { return };
        let on = v == 1;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(title).size(14.0));
                ui.label(RichText::new(sub).color(DIM).size(12.0));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(10.0);
                if toggle(ui, on) {
                    self.set(attr, (!on) as u8, ord, (!on) as u8);
                }
            });
        });
        if let Some((r, t)) = self.rejected {
            if r == ord && t.elapsed() < Duration::from_secs(6) {
                ui.label(RichText::new("O fone não aceitou essa mudança").color(YELLOW).size(11.0));
            }
        }
    }

    fn panel_size(&self) -> Vec2 {
        if self.more_open { PANEL_MORE } else { PANEL }
    }

    fn send_gains(&mut self, g: [i8; 10]) {
        sys::config_set("eq_custom", &p::gains_string(&g));
        self.pending = Some((p::ORD_EQ, p::EQ_CUSTOM_READ, Instant::now()));
        self.tx.send(Cmd::CustomEq(g)).ok();
    }

    fn apply_profile(&mut self, i: usize) {
        let pr = self.profiles[i].clone();
        eq::set_active(&pr.name);
        self.eq_active = Some(pr.name);
        self.send_gains(pr.gains);
    }

    fn send_gesture(&mut self, gtype: usize, left: u8, right: u8) {
        self.gestures[gtype] = (left, right);
        sys::config_set("gestures", &p::gestures_string(&self.gestures));
        self.touch_sent = Some(Instant::now());
        self.tx.send(Cmd::Gesture { gtype: gtype as u8, left, right }).ok();
    }

    /// Janela "Toques dos fones", ao lado do painel (opção B: abas Esquerdo/Direito).
    fn touch_window(&mut self, ctx: &egui::Context) {
        let builder = egui::ViewportBuilder::default()
            .with_title("Toques dos fones")
            .with_inner_size(TOUCH_WIN)
            .with_position(self.touch_pos)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_taskbar(false);
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("toques"), builder, |ui, _class| {
            if ui.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                self.touch_win = false;
            }
            let frame = egui::Frame::new()
                .fill(BG)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin { left: 14, right: 6, top: 4, bottom: 12 });
            frame.show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                self.touch_ui(ui);
            });
        });
    }

    fn touch_ui(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        let (rect, drag) = ui.allocate_exact_size(Vec2::new(w, 34.0), egui::Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
        bar.label(RichText::new("Toques dos fones").size(14.0));
        bar.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if title_button(ui, IC_CLOSE, 10.0, TEXT, "Fechar") {
                self.touch_win = false;
            }
        });

        // abas Esquerdo / Direito
        ui.add_space(4.0);
        let tw = (ui.available_width() - 8.0 - 6.0) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (i, name) in ["Esquerdo", "Direito"].iter().enumerate() {
                if tile(ui, name, self.touch_side == i, tw, 34.0) {
                    self.touch_side = i;
                }
            }
        });

        // desenho do fone do lado escolhido
        ui.add_space(6.0);
        let full = ui.available_width() - 8.0;
        let (r, _) = ui.allocate_exact_size(Vec2::new(full, 92.0), egui::Sense::hover());
        ui.painter().rect_filled(r, 4.0, CARD);
        earbud(ui.painter(), r.center(), self.touch_side == 1);
        ui.painter().text(
            r.left_bottom() + Vec2::new(10.0, -8.0),
            egui::Align2::LEFT_BOTTOM,
            if self.touch_side == 0 { "Fone esquerdo" } else { "Fone direito" },
            egui::FontId::proportional(11.0),
            DIM,
        );

        ui.add_space(6.0);
        let side = self.touch_side;
        let mut change: Option<(usize, u8)> = None;
        for t in 0..4 {
            let cur = if side == 0 { self.gestures[t].0 } else { self.gestures[t].1 };
            ui.horizontal(|ui| {
                ui.set_height(40.0);
                ui.label(RichText::new(p::GESTURE_TYPES[t]).size(14.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(8.0);
                    egui::ComboBox::from_id_salt(("toque", t, side))
                        .width(150.0)
                        .height(320.0)
                        .selected_text(p::gesture_fun_name(cur))
                        .show_ui(ui, |ui| {
                            for (code, name) in p::GESTURE_FUNS {
                                if ui.selectable_label(cur == code, name).clicked() && cur != code {
                                    change = Some((t, code));
                                }
                            }
                        });
                });
            });
            if t < 3 {
                separator(ui);
            }
        }
        if let Some((t, code)) = change {
            let (mut l, mut r) = self.gestures[t];
            if side == 0 { l = code } else { r = code }
            self.send_gesture(t, l, r);
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.horizontal(|ui| {
                let link = ui.add(egui::Label::new(RichText::new("Restaurar padrão").color(ACCENT).size(13.0)).sense(egui::Sense::click()));
                if link.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if link.clicked() {
                    for (t, (l, r)) in p::GESTURE_DEFAULTS.iter().enumerate() {
                        self.send_gesture(t, *l, *r);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(10.0);
                    if self.touch_sent.is_some_and(|t| t.elapsed() < Duration::from_secs(4)) {
                        ui.label(RichText::new("Enviado ao fone").color(DIM).size(12.0));
                        ui.ctx().request_repaint_after(Duration::from_millis(500));
                    }
                });
            });
            separator(ui);
        });
    }

    /// Janela própria do equalizador, ao lado do painel.
    fn eq_window(&mut self, ctx: &egui::Context, st: &device::State) {
        let builder = egui::ViewportBuilder::default()
            .with_title("Equalizador")
            .with_inner_size(EQ_WIN)
            .with_position(self.eq_pos)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_taskbar(false);
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("eq"), builder, |ui, _class| {
            if ui.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                self.eq_win = false;
                self.eq_edit = None;
            }
            let frame = egui::Frame::new()
                .fill(BG)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin { left: 14, right: 6, top: 4, bottom: 12 });
            frame.show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                self.eq_ui(ui, st);
            });
        });
    }

    fn eq_ui(&mut self, ui: &mut egui::Ui, st: &device::State) {
        // barra de título própria
        let w = ui.available_width();
        let (rect, drag) = ui.allocate_exact_size(Vec2::new(w, 34.0), egui::Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
        bar.label(RichText::new("Equalizador").size(14.0));
        bar.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if title_button(ui, IC_CLOSE, 10.0, TEXT, "Fechar") {
                self.eq_win = false;
                self.eq_edit = None;
            }
        });

        let cur_eq = st.values.get(&p::ORD_EQ).copied();
        let custom = cur_eq == Some(p::EQ_CUSTOM_READ);
        let cols = 3.0;
        let tw = (ui.available_width() - 8.0 - 6.0 * (cols - 1.0)) / cols;

        section(ui, "Do fone");
        let mut pick: Option<(u8, u8)> = None;
        egui::Grid::new("eq_presets").num_columns(3).spacing([6.0, 6.0]).show(ui, |ui| {
            for (i, (name, wv, r)) in p::EQ_PRESETS.iter().enumerate() {
                if tile(ui, name, cur_eq == Some(*r), tw, 40.0) {
                    pick = Some((*wv, *r));
                }
                if i % 3 == 2 {
                    ui.end_row();
                }
            }
        });
        if let Some((wv, r)) = pick {
            self.eq_edit = None;
            self.set(p::ATTR_EQ, wv, p::ORD_EQ, r);
        }

        ui.add_space(4.0);
        section(ui, "Meus perfis");
        let mut apply: Option<usize> = None;
        let mut new = false;
        let editing = self.eq_edit.is_some();
        egui::Grid::new("eq_mine").num_columns(3).spacing([6.0, 6.0]).show(ui, |ui| {
            let n = self.profiles.len();
            for i in 0..=n {
                if i < n {
                    let on = custom && self.eq_active.as_deref() == Some(self.profiles[i].name.as_str());
                    if tile(ui, &self.profiles[i].name, on, tw, 40.0) && !editing {
                        apply = Some(i);
                    }
                } else if tile(ui, "+", false, tw, 40.0) && !editing {
                    new = true;
                }
                if i % 3 == 2 {
                    ui.end_row();
                }
            }
        });
        if let Some(i) = apply {
            self.apply_profile(i);
        }
        if new {
            let base = self.active_index().map(|i| self.profiles[i].gains).unwrap_or([0; 10]);
            self.eq_edit = Some(EqEdit { idx: None, name: eq::new_name(&self.profiles), gains: base });
        }

        ui.add_space(8.0);
        separator(ui);
        if let Some(mut ed) = self.eq_edit.take() {
            ui.label(RichText::new(if ed.idx.is_some() { "Editar perfil" } else { "Novo perfil" }).color(DIM).size(12.0));
            ui.add(egui::TextEdit::singleline(&mut ed.name).desired_width(ui.available_width() - 8.0).char_limit(20));
            ui.add_space(4.0);
            if gain_sliders(ui, &mut ed.gains, true) {
                self.send_gains(ed.gains); // ouve na hora
            }
            let mut done = false;
            ui.horizontal(|ui| {
                if let Some(i) = ed.idx {
                    if ui.button(RichText::new("Excluir").color(RED)).clicked() {
                        self.profiles.remove(i);
                        eq::save(&self.profiles);
                        done = true;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(8.0);
                    if ui.add(egui::Button::new(RichText::new("Salvar").color(ON_ACCENT)).fill(ACCENT)).clicked() {
                        let mut name = eq::clean_name(&ed.name);
                        let clash = self.profiles.iter().enumerate().any(|(j, x)| x.name == name && Some(j) != ed.idx);
                        if clash {
                            name = format!("{name} 2");
                        }
                        let pr = eq::Profile { name: name.clone(), gains: ed.gains };
                        match ed.idx {
                            Some(i) => self.profiles[i] = pr,
                            None => self.profiles.push(pr),
                        }
                        eq::save(&self.profiles);
                        eq::set_active(&name);
                        self.eq_active = Some(name);
                        self.send_gains(ed.gains);
                        done = true;
                    }
                    if ui.button("Cancelar").clicked() {
                        // volta o som para o perfil ativo
                        if let Some(i) = self.active_index() {
                            self.apply_profile(i);
                        }
                        done = true;
                    }
                    if ui.button("Zerar").clicked() {
                        ed.gains = [0; 10];
                        self.send_gains(ed.gains);
                    }
                });
            });
            if !done {
                self.eq_edit = Some(ed);
            }
        } else if let (true, Some(i)) = (custom, self.active_index()) {
            let mut g = self.profiles[i].gains;
            ui.horizontal(|ui| {
                ui.label(sb(self.profiles[i].name.clone(), 14.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(8.0);
                    if ui.button("Editar").clicked() {
                        self.eq_edit = Some(EqEdit { idx: Some(i), name: self.profiles[i].name.clone(), gains: self.profiles[i].gains });
                    }
                });
            });
            gain_sliders(ui, &mut g, false);
        } else if custom {
            ui.label(RichText::new("O fone está com um EQ personalizado feito no celular. Escolha ou crie um perfil aqui.").color(DIM).size(12.0));
        } else {
            ui.label(RichText::new("Os padrões do fone têm a curva definida pelo próprio fone. Para ajustar barra por barra, crie um perfil com o +.").color(DIM).size(12.0));
        }
    }

    fn active_index(&self) -> Option<usize> {
        let a = self.eq_active.as_deref()?;
        self.profiles.iter().position(|x| x.name == a)
    }

    /// "Mais opções": recursos que o fone informa, automações do PC e "sobre".
    fn more_ui(&mut self, ui: &mut egui::Ui, st: &device::State) {
        let w = ui.available_width() - 8.0;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), egui::Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rect, 4.0, CARD_HOVER);
        }
        ui.painter().text(rect.left_center() + Vec2::new(2.0, 0.0), egui::Align2::LEFT_CENTER, "Mais opções",
            egui::FontId::new(14.0, egui::FontFamily::Name("sb".into())), TEXT);
        ui.painter().text(rect.right_center() - Vec2::new(10.0, 0.0), egui::Align2::RIGHT_CENTER,
            if self.more_open { "\u{E70E}" } else { "\u{E70D}" },
            egui::FontId::new(12.0, egui::FontFamily::Name("icons".into())), TEXT);
        if resp.clicked() {
            self.more_open = !self.more_open;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(self.panel_size()));
        }
        if !self.more_open {
            return;
        }
        self.option_row(ui, st, "Detecção de uso", "Pausa ao tirar o fone do ouvido", p::ATTR_WEAR, p::ORD_WEAR);
        // Reprodução automática: o fone informa (ordinal 0x0A), mas recusou o attr 0x06;
        // volta quando o comando certo for descoberto pela gravação do celular.
        ui.add_space(4.0);
        let name = st.name.clone().unwrap_or_else(|| "HAYLOU Flowbuds N55".into());
        let fw = st.hop_firmware.clone().or(st.firmware.clone()).unwrap_or_else(|| "—".into());
        ui.label(RichText::new(format!("{name}  ·  firmware {fw}")).color(DIM).size(11.0));
    }

    /// Barra de título: logo + nome, e à direita pin/fechar. Arrastável.
    /// Barra de título: logo + nome; à direita minimizar/fechar. Arrastável.
    /// A área de arrasto é criada ANTES dos botões, para os botões ficarem por cima e receberem o clique.
    fn title_bar(&mut self, ui: &mut egui::Ui, title: &str, panel: bool) {
        let w = ui.available_width();
        let (rect, drag) = ui.allocate_exact_size(Vec2::new(w, 34.0), egui::Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
        if let Some(t) = &self.logo {
            inner.add(egui::Image::new(t).fit_to_exact_size(Vec2::splat(16.0)));
        }
        inner.label(RichText::new(title).size(14.0));
        inner.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if title_button(ui, IC_CLOSE, 10.0, TEXT, if panel { "Fechar (continua na bandeja)" } else { "Fechar" }) {
                self.mode = Mode::Hidden;
            }
            if panel && title_button(ui, IC_MIN, 10.0, TEXT, "Minimizar para a bandeja") {
                self.mode = Mode::Hidden;
            }
        });
    }

    fn popup_ui(&mut self, ui: &mut egui::Ui, st: &device::State) {
        self.title_bar(ui, "Haylou Flowbuds N55", false);
        ui.add_space(4.0);
        battery_row(ui, &st.battery(), 28.0);
        ui.add_space(6.0);
        let anc = st.anc().map(|a| a.name()).unwrap_or("—");
        let eq = st.values.get(&p::ORD_EQ).map(|v| p::eq_name(*v)).unwrap_or("—");
        if let Some((text, color)) = &self.alert {
            ui.label(sb(text.clone(), 14.0).color(*color));
        } else {
            ui.label(RichText::new(format!("Conectado  ·  Ruído: {anc}  ·  EQ: {eq}")).color(DIM).size(12.0));
        }
        ui.add_space(4.0);
        if row_link(ui, "Abrir painel") {
            self.mode = Mode::Panel;
        }
    }

    fn panel_ui(&mut self, ui: &mut egui::Ui, st: &device::State, err: Option<String>) {
        let mut st2 = st.clone();
        if let Some((ord, v, t)) = self.pending {
            if t.elapsed() < Duration::from_secs(4) && st.values.get(&ord) != Some(&v) {
                st2.values.insert(ord, v);
                ui.ctx().request_repaint_after(Duration::from_millis(200));
            } else {
                if st.values.get(&ord) != Some(&v) {
                    self.rejected = Some((ord, Instant::now()));
                }
                self.pending = None;
            }
        }
        let st = &st2;
        self.title_bar(ui, "Haylou N55", true);

        if !st.connected {
            ui.add_space(24.0);
            ui.label(sb("Procurando o fone…", 16.0));
            ui.label(RichText::new("Tire os fones do estojo. O painel atualiza sozinho quando conectar.").color(DIM).size(12.0));
            if let Some(e) = err {
                ui.add_space(8.0);
                ui.label(RichText::new(e).color(DIM).size(11.0));
            }
            return;
        }

        ui.add_space(4.0);
        battery_row(ui, &st.battery(), 22.0);
        ui.add_space(6.0);
        separator(ui);

        section(ui, "Controle de ruído");
        let cur = st.anc();
        let w = (ui.available_width() - 8.0 - 6.0) / 2.0;
        egui::Grid::new("anc").num_columns(2).spacing([6.0, 6.0]).show(ui, |ui| {
            for (i, a) in Anc::ALL.iter().enumerate() {
                if tile(ui, a.name(), cur == Some(*a), w, 40.0) {
                    self.set(p::ATTR_ANC, *a as u8, p::ORD_ANC, *a as u8);
                }
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        ui.add_space(6.0);
        separator(ui);

        let game = st.values.get(&p::ORD_GAME) == Some(&1);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(sb("Modo jogo", 14.0));
                ui.label(RichText::new("Menos atraso no áudio").color(DIM).size(12.0));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(10.0);
                ui.label(RichText::new(if game { "Ligado" } else { "Desligado" }).size(13.0));
                if toggle(ui, game) {
                    self.set(p::ATTR_GAME, (!game) as u8, p::ORD_GAME, (!game) as u8);
                }
            });
        });
        ui.add_space(4.0);
        separator(ui);

        section(ui, "Equalizador");
        let cur_eq = st.values.get(&p::ORD_EQ).copied();
        let label = cur_eq.map(|v| p::eq_name(v)).unwrap_or("—");
        let label = if cur_eq == Some(p::EQ_CUSTOM_READ) {
            self.eq_active.clone().filter(|_| self.active_index().is_some()).unwrap_or_else(|| "Personalizado".into())
        } else {
            label.to_string()
        };
        let r = ui.ctx().input(|i| i.viewport().outer_rect).unwrap_or(egui::Rect::from_min_size(egui::pos2(600.0, 80.0), PANEL));
        let side_pos = egui::pos2((r.left() - EQ_WIN.x - 8.0).max(0.0), r.top());
        if row_link(ui, &label) {
            self.eq_win = !self.eq_win;
            if self.eq_win {
                self.touch_win = false;
                self.eq_pos = side_pos;
            }
        }
        ui.add_space(6.0);
        separator(ui);

        if row_link(ui, "Toques dos fones") {
            self.touch_win = !self.touch_win;
            if self.touch_win {
                self.eq_win = false;
                self.eq_edit = None;
                self.touch_pos = side_pos;
            }
        }
        ui.add_space(6.0);
        separator(ui);
        self.more_ui(ui, st);

        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            let hk = if self.hotkey_label.is_empty() { "Ícone da bandeja".to_string() } else { self.hotkey_label.clone() };
            ui.label(RichText::new(format!("{hk} abre e fecha  ·  o app continua na bandeja")).color(DIM).size(11.0));
        });
    }
}

pub fn run(start_hidden: bool) -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Haylou N55")
            .with_icon(egui::IconData { rgba: include_bytes!("../assets/logo64.rgba").to_vec(), width: 64, height: 64 })
            .with_inner_size(PANEL)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_taskbar(false)
            .with_always_on_top()
            .with_visible(!start_hidden),
        ..Default::default()
    };
    eframe::run_native("Haylou N55", opts, Box::new(move |cc| Ok(Box::new(App::new(cc, start_hidden)))))
}
