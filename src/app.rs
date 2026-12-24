//! App residente: ícone na bandeja, popup ao conectar e painel estilo Game Bar.
//! Uma única janela sem borda que muda de papel: escondida, popup ou painel.
//! O desenho dos fones, do som de fora e da curva fica em stage.rs.
use crate::device::{self, Device};
use crate::protocol::{self as p, Anc};
use crate::{eq, stage, sys};
use eframe::egui::{self, Align2, Color32, CornerRadius, Rect, RichText, Sense, Stroke, StrokeKind, UiBuilder, Vec2, pos2, vec2};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const POPUP: Vec2 = Vec2::new(360.0, 214.0);
const PANEL: Vec2 = Vec2::new(720.0, 540.0);
/// alturas do painel: barra de título, palco dos fones e rodapé (o resto são os controles)
const TITLE_H: f32 = 36.0;
const STAGE_H: f32 = 300.0;
const FOOT_H: f32 = 36.0;
// cinzas do tema escuro do Windows 11; o azul (stage::OUT) só aparece como "som de fora"
const BG: Color32 = Color32::from_rgb(0x1F, 0x1F, 0x1F);
const BORDER: Color32 = Color32::from_rgb(0x4A, 0x4A, 0x4A);
const CARD: Color32 = Color32::from_rgb(0x2E, 0x2E, 0x2E);
const CARD_HOVER: Color32 = Color32::from_rgb(0x3A, 0x3A, 0x3A);
const CARD_LINE: Color32 = Color32::from_rgb(0x4A, 0x4A, 0x4A);
const TEXT: Color32 = Color32::WHITE;
const DIM: Color32 = Color32::from_rgb(0xB8, 0xB8, 0xB8);
const ON_WHITE: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);
const YELLOW: Color32 = Color32::from_rgb(0xFF, 0xD4, 0x3B);
const RED: Color32 = Color32::from_rgb(0xFF, 0x9D, 0x94);
/// Modos de ruído, do mais fechado ao mais aberto para o som de fora.
const NOISE: [(Anc, &str); 4] = [
    (Anc::On, "Corta o som de fora"),
    (Anc::Adaptive, "Ajusta o corte sozinho"),
    (Anc::Off, "Sem controle de ruído"),
    (Anc::Transparency, "Abre para o som de fora"),
];
// glifos da fonte de ícones do Windows (Segoe Fluent Icons / MDL2), os mesmos da Game Bar
const IC_MIN: &str = "\u{E921}";
const IC_CLOSE: &str = "\u{E8BB}";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Hidden,
    Popup,
    Panel,
}

/// O que aparece embaixo dos fones no painel.
#[derive(Clone, Copy, PartialEq)]
enum View {
    Home,
    Eq,
    Touch,
    More,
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
    /// o app foi aberto de novo (atalho do Menu Iniciar): mostrar o painel
    show_panel: bool,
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
    /// EQ que o fone usava antes, para o Cancelar voltar o som
    before: Option<u8>,
    /// já mandou alguma mudança para o fone
    sent: bool,
}

/// Escolha de EQ: preset do fone (escrito, lido) ou perfil do PC.
enum Pick {
    Preset(u8, u8),
    Profile(usize),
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
    view: View,
    animate: bool,
    profiles: Vec<eq::Profile>,
    eq_active: Option<String>,
    eq_edit: Option<EqEdit>,
    /// perfil excluído há pouco (posição, perfil, quando), para o Desfazer
    deleted: Option<(usize, eq::Profile, Instant)>,
    saved: Option<Instant>,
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
            "abrir" => {
                sh.lock().unwrap().show_panel = true;
                ctx.request_repaint();
                "{\"ok\":true}".to_string()
            }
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
            view: View::Home,
            animate: sys::animations_enabled(),
            profiles: eq::load(),
            eq_active: eq::active(),
            eq_edit: None,
            deleted: None,
            saved: None,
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
                let size = PANEL;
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
                self.view = match m.as_str() {
                    "more" => View::More,
                    "toques" => View::Touch,
                    "eq" | "eqedit" => View::Eq,
                    _ => View::Home,
                };
                if m.starts_with("eq") {
                    self.eq_active = Some("Jogos".into());
                }
                if m == "eqedit" {
                    self.eq_edit = Some(EqEdit { idx: Some(0), name: "Jogos".into(), gains: [-4, -3, 10, -1, 0, 1, 3, 5, 4, 2], before: None, sent: false });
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
        if std::mem::take(&mut self.shared.lock().unwrap().show_panel) {
            self.mode = Mode::Panel;
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus); // já aberto atrás de outra janela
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
        // Esc volta um passo: fecha a lista aberta (o egui cuida), cancela a edição, volta ao início, esconde
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !egui::Popup::is_any_open(ctx) {
            if self.mode == Mode::Panel && self.eq_edit.is_some() {
                self.cancel_edit();
            } else if self.mode == Mode::Panel && self.view != View::Home {
                self.view = View::Home;
            } else {
                self.mode = Mode::Hidden;
            }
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
        match self.mode {
            Mode::Popup => self.popup_ui(ui, &st),
            _ => self.panel_ui(ui, &st, err),
        }
    }
}

fn demo_state() -> Option<device::State> {
    std::env::var("HAYLOU_DEMO").ok()?;
    let mut st = device::State { connected: !std::env::var("HAYLOU_DEMO").is_ok_and(|m| m == "busca"), ..Default::default() };
    st.fastpair = Some(p::Battery { single: None, left: Some(18), right: Some(76), case: None, charging: [false, true, false] });
    let anc = std::env::var("HAYLOU_ANC").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    st.values.insert(p::ORD_ANC, anc);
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
    v.selection.bg_fill = Color32::from_rgb(0x55, 0x55, 0x55);
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.text_edit_bg_color = Some(stage::BG);
    let w = &mut v.widgets;
    for (st, fill) in [(&mut w.inactive, CARD), (&mut w.hovered, CARD_HOVER), (&mut w.active, CARD_HOVER), (&mut w.open, CARD_HOVER)] {
        st.bg_fill = fill;
        st.weak_bg_fill = fill;
        st.bg_stroke = Stroke::new(1.0, CARD_LINE);
        st.corner_radius = CornerRadius::same(4);
        st.fg_stroke = Stroke::new(1.0, TEXT);
        st.expansion = 0.0;
    }
    w.noninteractive.bg_stroke = Stroke::new(1.0, CARD_LINE);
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

/// Texto numa posição fixa, sem quebrar linha.
fn label_at(p: &egui::Painter, pos: egui::Pos2, align: Align2, text: &str, size: f32, color: Color32) {
    p.text(pos, align, text, egui::FontId::proportional(size), color);
}

fn focus_ring(ui: &egui::Ui, r: Rect, resp: &egui::Response) {
    if resp.has_focus() {
        ui.painter().rect_stroke(r.expand(1.0), 5.0, Stroke::new(2.0, TEXT), StrokeKind::Outside);
    }
}

/// Botão retangular. Ligado = branco (o azul é só do som de fora).
fn button(ui: &mut egui::Ui, text: &str, on: bool, size: Vec2) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let (fill, line, fg) = if on {
        (Color32::WHITE, Color32::WHITE, ON_WHITE)
    } else if resp.hovered() {
        (CARD_HOVER, CARD_LINE, TEXT)
    } else {
        (CARD, CARD_LINE, if text == "Excluir" { RED } else { TEXT })
    };
    ui.painter().rect(rect, 4.0, fill, Stroke::new(1.0, line), StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, egui::FontId::proportional(13.0), fg);
    focus_ring(ui, rect, &resp);
    resp.clicked()
}

/// Largura de um botão para caber o texto.
fn text_w(ui: &egui::Ui, text: &str) -> f32 {
    ui.painter().layout_no_wrap(text.into(), egui::FontId::proportional(13.0), TEXT).size().x + 24.0
}

fn text_button(ui: &mut egui::Ui, text: &str, on: bool) -> bool {
    let w = text_w(ui, text);
    button(ui, text, on, vec2(w, 32.0))
}

/// Modo de ruído: nome e o que ele faz. Ligado = azul, a cor do som de fora.
fn noise_tile(ui: &mut egui::Ui, name: &str, desc: &str, on: bool, size: Vec2) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if on { stage::OUT } else if resp.hovered() { CARD_HOVER } else { CARD };
    ui.painter().rect(rect, 4.0, fill, Stroke::new(1.0, if on { TEXT } else { CARD_LINE }), StrokeKind::Inside);
    let x = rect.left() + 10.0;
    ui.painter().text(pos2(x, rect.center().y - 9.0), Align2::LEFT_CENTER, name, stage::semibold(14.0), TEXT);
    label_at(ui.painter(), pos2(x, rect.center().y + 10.0), Align2::LEFT_CENTER, desc, 12.0, TEXT);
    focus_ring(ui, rect, &resp);
    resp.clicked()
}

/// Lista de opções dentro de `rect`, com o layout dado.
fn put<R>(ui: &mut egui::Ui, rect: Rect, layout: egui::Layout, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(layout), add).inner
}

/// Interruptor no estilo do Windows 11.
fn toggle(ui: &mut egui::Ui, on: bool) -> bool {
    let size = Vec2::new(40.0, 20.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let t = ui.ctx().animate_bool_responsive(resp.id, on);
    let r = rect.height() / 2.0;
    if on {
        ui.painter().rect_filled(rect, r, Color32::WHITE);
    } else {
        ui.painter().rect(rect, r, Color32::TRANSPARENT, Stroke::new(1.0, DIM), egui::StrokeKind::Inside);
    }
    let x = egui::lerp((rect.left() + r)..=(rect.right() - r), t);
    let knob = if resp.hovered() { 7.0 } else { 6.0 };
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), knob, if on { ON_WHITE } else { DIM });
    focus_ring(ui, rect, &resp);
    resp.clicked()
}

/// Título, explicação e interruptor à direita. true = clicou.
fn switch_row(ui: &mut egui::Ui, title: &str, sub: &str, on: bool) -> bool {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(RichText::new(title).size(14.0));
            ui.label(RichText::new(sub).color(DIM).size(12.0));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| toggle(ui, on)).inner
    })
    .inner
}

impl App {
    fn option_row(&mut self, ui: &mut egui::Ui, st: &device::State, title: &str, sub: &str, attr: u8, ord: u8) {
        if st.unsupported.contains(&ord) {
            return;
        }
        let Some(&v) = st.values.get(&ord) else { return };
        let on = v == 1;
        if switch_row(ui, title, sub, on) {
            self.set(attr, (!on) as u8, ord, (!on) as u8);
        }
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

    fn pick_eq(&mut self, pick: Pick) {
        self.deleted = None;
        match pick {
            Pick::Preset(w, r) => self.set(p::ATTR_EQ, w, p::ORD_EQ, r),
            Pick::Profile(i) => self.apply_profile(i),
        }
    }

    /// Nome do EQ em uso: o perfil do PC quando é ele que está no fone.
    fn eq_label(&self, st: &device::State) -> String {
        match st.values.get(&p::ORD_EQ) {
            Some(&p::EQ_CUSTOM_READ) => self.active_index().map(|i| self.profiles[i].name.clone()).unwrap_or("Personalizado".into()),
            Some(&v) => p::eq_name(v).into(),
            None => "—".into(),
        }
    }

    fn start_edit(&mut self, i: usize) {
        let pr = &self.profiles[i];
        self.eq_edit = Some(EqEdit { idx: Some(i), name: pr.name.clone(), gains: pr.gains, before: Some(p::EQ_CUSTOM_READ), sent: false });
    }

    /// Descarta a edição e, se o fone já recebeu alguma mudança, volta o som de antes.
    fn cancel_edit(&mut self) {
        let Some(ed) = self.eq_edit.take() else { return };
        if !ed.sent {
            return;
        }
        if let Some((_, w, r)) = p::EQ_PRESETS.iter().find(|x| Some(x.2) == ed.before) {
            self.set(p::ATTR_EQ, *w, p::ORD_EQ, *r);
        } else if let Some(i) = self.active_index() {
            self.apply_profile(i);
        }
    }

    fn save_edit(&mut self) {
        let Some(ed) = self.eq_edit.take() else { return };
        let name = eq::free_name(&self.profiles, &eq::clean_name(&ed.name), ed.idx);
        let pr = eq::Profile { name, gains: ed.gains };
        let i = match ed.idx {
            Some(i) => {
                self.profiles[i] = pr;
                i
            }
            None => {
                self.profiles.push(pr);
                self.profiles.len() - 1
            }
        };
        eq::save(&self.profiles);
        self.apply_profile(i);
        self.saved = Some(Instant::now());
    }

    fn delete_profile(&mut self, i: usize) {
        self.eq_edit = None;
        let pr = self.profiles.remove(i);
        eq::save(&self.profiles);
        self.deleted = Some((i, pr, Instant::now()));
        self.saved = None;
        let (_, w, r) = p::EQ_PRESETS[0];
        self.set(p::ATTR_EQ, w, p::ORD_EQ, r);
    }

    fn undo_delete(&mut self) {
        let Some((i, mut pr, _)) = self.deleted.take() else { return };
        pr.name = eq::free_name(&self.profiles, &pr.name, None);
        let i = i.min(self.profiles.len());
        self.profiles.insert(i, pr);
        eq::save(&self.profiles);
        self.apply_profile(i);
    }

    fn active_index(&self) -> Option<usize> {
        let a = self.eq_active.as_deref()?;
        self.profiles.iter().position(|x| x.name == a)
    }

    /// Barra de título: logo + nome; à direita minimizar/fechar. Arrastável.
    /// A área de arrasto é criada ANTES dos botões, para os botões ficarem por cima e receberem o clique.
    fn title_bar(&mut self, ui: &mut egui::Ui, title: &str, panel: bool) {
        let w = ui.available_width();
        let (rect, drag) = ui.allocate_exact_size(Vec2::new(w, TITLE_H), egui::Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
        inner.add_space(12.0);
        if let Some(t) = &self.logo {
            inner.add(egui::Image::new(t).fit_to_exact_size(Vec2::splat(16.0)));
        }
        inner.label(RichText::new(title).size(14.0));
        inner.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(6.0);
            if title_button(ui, IC_CLOSE, 10.0, TEXT, if panel { "Fechar (continua na bandeja)" } else { "Fechar" }) {
                self.mode = Mode::Hidden;
            }
            if panel && title_button(ui, IC_MIN, 10.0, TEXT, "Minimizar para a bandeja") {
                self.mode = Mode::Hidden;
            }
        });
    }

    fn popup_ui(&mut self, ui: &mut egui::Ui, st: &device::State) {
        // entra subindo de trás da barra de tarefas (a janela já está no lugar; o que anda é o conteúdo)
        let mut rect = ui.max_rect();
        if self.animate {
            let t = self.shown_at.elapsed().as_secs_f32() / 0.32;
            if t < 1.0 {
                rect = rect.translate(vec2(0.0, rect.height() * (1.0 - stage::ease_out(t))));
                ui.ctx().request_repaint();
            }
        }
        ui.painter().rect(rect, 8.0, BG, Stroke::new(1.0, BORDER), StrokeKind::Inside);
        let top = Rect::from_min_size(rect.min, vec2(rect.width(), TITLE_H));
        put(ui, top, egui::Layout::top_down(egui::Align::Min), |ui| self.title_bar(ui, "Haylou Flowbuds N55", false));

        let sr = Rect::from_min_size(rect.min + vec2(1.0, TITLE_H), vec2(rect.width() - 2.0, 92.0));
        let anc = st.values.get(&p::ORD_ANC).copied().filter(|_| st.connected);
        let edge = stage::doors(ui, sr, "popup", anc, true, self.animate);
        let b = st.battery();
        let pt = ui.painter_at(sr);
        let split = b.left.is_some() || b.right.is_some() || b.case.is_some();
        let single = b.single.filter(|_| !split);
        for right in [false, true] {
            let w = stage::bud_rect(sr.min, 75.0).width();
            let x = if right { sr.right() - 40.0 - w } else { sr.left() + 40.0 };
            let v = if right { b.right } else { b.left };
            let bg = if edge > 60.0 { stage::OUT } else { stage::BG };
            stage::bud(&pt, stage::bud_rect(pos2(x, sr.top() + 8.0), 75.0), right, single.or(v).unwrap_or(0) as f32, bg, false);
            if single.is_none() {
                let (x, n) = if right { (x - 5.0, "Direito") } else { (x + w + 5.0, "Esquerdo") };
                let ax = if right { egui::Align::Max } else { egui::Align::Min };
                stage::percent(&pt, pos2(x, sr.top() + 14.0), Align2([ax, egui::Align::Min]), v, b.charging[right as usize], 22.0);
                label_at(&pt, pos2(x, sr.top() + 42.0), Align2([ax, egui::Align::Min]), n, 12.0, TEXT);
            }
        }
        let low = match single {
            Some(v) => format!("Fones {v}%"),
            None => format!("Estojo {}", b.case.map(|v| format!("{v}%")).unwrap_or("—".into())),
        };
        label_at(&pt, pos2(sr.center().x, sr.bottom() - 3.0), Align2::CENTER_BOTTOM, &low, 12.0, TEXT);

        let x = rect.left() + 12.0;
        let y = sr.bottom() + 19.0;
        if let Some((text, color)) = &self.alert {
            ui.painter().text(pos2(x, y), Align2::LEFT_CENTER, text, stage::semibold(16.0), *color);
        } else {
            let anc = st.anc().map(|a| a.name()).unwrap_or("—");
            let text = format!("Conectado. Ruído: {anc}. EQ: {}", self.eq_label(st));
            label_at(ui.painter(), pos2(x, y), Align2::LEFT_CENTER, &text, 13.0, TEXT);
        }
        let br = Rect::from_min_max(pos2(x, rect.bottom() - 46.0), rect.max - vec2(12.0, 10.0));
        if put(ui, br, egui::Layout::top_down(egui::Align::Min), |ui| button(ui, "Abrir painel", false, br.size())) {
            self.mode = Mode::Panel;
        }
    }

    fn panel_ui(&mut self, ui: &mut egui::Ui, st: &device::State, err: Option<String>) {
        let mut st2 = st.clone();
        if let Some((ord, v, t)) = self.pending {
            // o EQ vai como arquivo e demora mais para o fone confirmar
            let wait = if ord == p::ORD_EQ { 8 } else { 4 };
            if t.elapsed() < Duration::from_secs(wait) && st.values.get(&ord) != Some(&v) {
                st2.values.insert(ord, v);
                ui.ctx().request_repaint_after(Duration::from_millis(200));
            } else {
                if st.connected && st.values.get(&ord) != Some(&v) {
                    self.rejected = Some((ord, Instant::now()));
                }
                self.pending = None;
            }
        }
        let st = &st2;
        let full = ui.max_rect();
        ui.painter().rect(full, 8.0, BG, Stroke::new(1.0, BORDER), StrokeKind::Inside);
        let down = egui::Layout::top_down(egui::Align::Min);
        put(ui, Rect::from_min_size(full.min, vec2(full.width(), TITLE_H)), down, |ui| self.title_bar(ui, "Haylou N55", true));

        let stage_r = Rect::from_min_size(full.min + vec2(0.0, TITLE_H), vec2(full.width(), STAGE_H));
        self.stage_ui(ui, stage_r, st);
        ui.painter().rect_stroke(full, 8.0, Stroke::new(1.0, BORDER), StrokeKind::Inside);

        let zone = Rect::from_min_max(pos2(full.left() + 16.0, stage_r.bottom() + 12.0), pos2(full.right() - 16.0, full.bottom() - FOOT_H));
        put(ui, zone, down, |ui| {
            if !st.connected {
                search_ui(ui, err);
                return;
            }
            match self.view {
                View::Home => self.home_ui(ui, st),
                View::Eq => self.eq_ui(ui, st),
                View::Touch => self.touch_ui(ui),
                View::More => self.more_ui(ui, st),
            }
        });
        if st.connected {
            let foot = Rect::from_min_max(pos2(zone.left(), full.bottom() - FOOT_H), pos2(zone.right(), full.bottom() - 4.0));
            put(ui, foot, egui::Layout::left_to_right(egui::Align::Center), |ui| self.foot_ui(ui, st));
        }
    }

    /// Os dois fones, o som de fora, a bateria e a curva do equalizador.
    fn stage_ui(&mut self, ui: &mut egui::Ui, r: Rect, st: &device::State) {
        let anc = st.values.get(&p::ORD_ANC).copied().filter(|_| st.connected);
        let edge = stage::doors(ui, r, "painel", anc, false, self.animate);
        let out = ui.ctx().animate_bool_with_time(egui::Id::unique("fora-do-estojo"), st.connected, if self.animate { 0.42 } else { 0.0 });
        let out = stage::ease_out(out);
        let pt = ui.painter_at(r);
        let b = st.battery();
        let split = b.left.is_some() || b.right.is_some() || b.case.is_some();
        let single = b.single.filter(|_| !split);

        for right in [false, true] {
            let side = right as usize;
            let w = stage::bud_rect(r.min, 150.0).width();
            let x = if right { r.width() - 96.0 - w } else { 96.0 };
            let into = 166.0 * (1.0 - out) * if right { -1.0 } else { 1.0 };
            let br = stage::bud_rect(r.min + vec2(x + into, 83.0 + 12.0 * (1.0 - out)), 150.0);
            let v = if right { b.right } else { b.left };
            let level = if st.connected { single.or(v).unwrap_or(0) as f32 } else { 100.0 };
            let bg = if edge > 150.0 { stage::OUT } else { stage::BG };
            stage::bud(&pt, br, right, level, bg, st.connected && self.view == View::Touch && self.touch_side == side);
            if !st.connected {
                continue;
            }
            let name = if right { "Direito" } else { "Esquerdo" };
            let resp = ui.interact(br, ui.scope_id().with(("fone", side)), Sense::click());
            focus_ring(ui, br, &resp);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("Toques do fone {}", name.to_lowercase())).clicked()
                && self.eq_edit.is_none()
            {
                self.view = View::Touch;
                self.touch_side = side;
            }
            if single.is_none() {
                let cx = if right { r.right() - 133.0 } else { r.left() + 133.0 };
                stage::percent(&pt, pos2(cx, r.top() + 255.0), Align2::CENTER_CENTER, v, b.charging[side], 27.0);
                label_at(&pt, pos2(cx, r.top() + 282.0), Align2::CENTER_CENTER, name, 13.0, TEXT);
            }
        }
        if !st.connected || single.is_none() {
            stage::case(&pt, r, out);
        }
        if !st.connected {
            return;
        }

        if anc.is_some() {
            let g = pt.layout_no_wrap("som de fora".into(), egui::FontId::proportional(13.0), TEXT);
            let at = pos2(r.left() + 18.0 - g.size().y / 2.0, r.center().y + g.size().x / 2.0);
            pt.add(egui::epaint::TextShape::new(at, g, TEXT).with_angle(-std::f32::consts::FRAC_PI_2));
        }
        if let Some(v) = single {
            let at = r.min + vec2(r.width() / 2.0, 264.0);
            label_at(&pt, at - vec2(4.0, 0.0), Align2::RIGHT_CENTER, "Fones", 13.0, TEXT);
            stage::percent(&pt, at + vec2(4.0, 0.0), Align2::LEFT_CENTER, Some(v), false, 15.0);
        } else {
            let at = r.min + vec2(348.0, 264.0);
            label_at(&pt, at, Align2::LEFT_CENTER, "Estojo", 13.0, TEXT);
            stage::percent(&pt, at + vec2(48.0, 0.0), Align2::LEFT_CENTER, b.case, b.charging[2], 15.0);
        }

        // equalizador: a linha de um fone ao outro
        let custom = st.values.get(&p::ORD_EQ) == Some(&p::EQ_CUSTOM_READ);
        let active = self.active_index().filter(|_| custom);
        let gains = self.eq_edit.as_ref().map(|e| e.gains).or(active.map(|i| self.profiles[i].gains));
        let mid = Rect::from_min_size(r.min + vec2(200.0, 54.0), vec2(320.0, 170.0));
        if self.view == View::Home {
            let resp = ui.interact(mid, ui.scope_id().with("abrir-eq"), Sense::click());
            if resp.hovered() {
                pt.rect_filled(mid, 6.0, TEXT.gamma_multiply(0.09));
            }
            focus_ring(ui, mid, &resp);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Abrir equalizador").clicked() {
                self.view = View::Eq;
            }
            let bar = Rect::from_min_size(r.min + vec2(200.0, 10.0), vec2(320.0, 36.0));
            put(ui, bar, egui::Layout::left_to_right(egui::Align::Center), |ui| self.eq_combo(ui, st));
        } else {
            let name = self.eq_edit.as_ref().map(|e| e.name.clone()).unwrap_or_else(|| self.eq_label(st));
            pt.text(r.min + vec2(r.width() / 2.0, 24.0), Align2::CENTER_CENTER, name, stage::semibold(20.0), TEXT);
        }
        let editable = self.view == View::Eq && gains.is_some();
        if let (true, Some(g)) = (editable, gains) {
            self.bands_ui(ui, r, g, active);
        }
        // redesenha com o ganho que acabou de mudar
        let gains = self.eq_edit.as_ref().map(|e| e.gains).or(gains);
        stage::curve(&pt, r, gains.as_ref(), editable);
        if gains.is_none() && st.values.contains_key(&p::ORD_EQ) {
            let t = if custom { "Curva feita no celular" } else { "Curva definida pelo próprio fone" };
            label_at(&pt, r.min + vec2(r.width() / 2.0, 186.0), Align2::CENTER_CENTER, t, 13.0, TEXT);
        }
    }

    /// As 10 faixas entre os fones: arrastar, clicar ou usar as setas. Manda para o fone ao soltar.
    fn bands_ui(&mut self, ui: &mut egui::Ui, r: Rect, gains: [i8; 10], active: Option<usize>) {
        let filter = egui::EventFilter { vertical_arrows: true, ..Default::default() };
        for i in 0..10 {
            let band = Rect::from_min_size(r.min + vec2(stage::band_x(i) - stage::BAND_W / 2.0, 40.0), vec2(stage::BAND_W, 184.0));
            let id = ui.scope_id().with(("faixa", i));
            let resp = ui.interact(band, id, Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeVertical);
            let mut g = gains[i];
            let mut send = false;
            if resp.is_pointer_button_down_on() {
                if let Some(at) = resp.interact_pointer_pos() {
                    g = stage::gain_at(at.y - r.top());
                }
            }
            if resp.drag_stopped() || resp.clicked_by(egui::PointerButton::Primary) {
                send = true;
            }
            if resp.has_focus() {
                ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
                let step = ui.input(|k| k.num_presses(egui::Key::ArrowUp) as i32 - k.num_presses(egui::Key::ArrowDown) as i32);
                if step != 0 {
                    g = (g as i32 + step).clamp(p::EQ_MIN as i32, p::EQ_MAX as i32) as i8;
                    send = true;
                }
            }
            if g != gains[i] {
                if self.eq_edit.is_none() {
                    let Some(a) = active else { continue };
                    self.start_edit(a);
                }
                if let Some(ed) = &mut self.eq_edit {
                    ed.gains[i] = g;
                }
            }
            if let (true, Some(ed)) = (send, &mut self.eq_edit) {
                ed.sent = true;
                let all = ed.gains;
                self.send_gains(all);
            }
            if resp.hovered() || resp.has_focus() || resp.dragged() {
                ui.painter().rect_filled(band, 4.0, TEXT.gamma_multiply(0.11));
            }
            focus_ring(ui, band, &resp);
            let txt = if g > 0 { format!("+{g}") } else { g.to_string() };
            label_at(ui.painter(), band.center_top(), Align2::CENTER_TOP, &txt, 12.0, TEXT);
            label_at(ui.painter(), band.center_bottom(), Align2::CENTER_BOTTOM, p::EQ_BAND_LABELS[i], 12.0, TEXT);
        }
    }

    /// Lista com os EQs do fone e os perfis do PC, e o botão Ajustar.
    fn eq_combo(&mut self, ui: &mut egui::Ui, st: &device::State) {
        let cur = st.values.get(&p::ORD_EQ).copied();
        let label = self.eq_label(st);
        let mut pick = None;
        ui.label(RichText::new("Equalizador").size(13.0));
        egui::ComboBox::from_id_salt("eq").width(150.0).height(330.0).selected_text(sb(label.clone(), 14.0)).show_ui(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.spacing_mut().interact_size.y = 24.0;
            ui.spacing_mut().button_padding.y = 2.0;
            ui.label(RichText::new("Do fone").color(DIM).size(12.0));
            for (name, w, r) in p::EQ_PRESETS {
                if ui.selectable_label(cur == Some(r), name).clicked() {
                    pick = Some(Pick::Preset(w, r));
                }
            }
            if !self.profiles.is_empty() {
                ui.label(RichText::new("Meus perfis").color(DIM).size(12.0));
            }
            for (i, pr) in self.profiles.iter().enumerate() {
                if ui.selectable_label(cur == Some(p::EQ_CUSTOM_READ) && label == pr.name, &pr.name).clicked() {
                    pick = Some(Pick::Profile(i));
                }
            }
        });
        if let Some(x) = pick {
            self.pick_eq(x);
        }
        if text_button(ui, "Ajustar", false) {
            self.view = View::Eq;
        }
    }

    fn home_ui(&mut self, ui: &mut egui::Ui, st: &device::State) {
        let cur = st.anc();
        let w = (ui.available_width() - 18.0) / 4.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (a, desc) in NOISE {
                if noise_tile(ui, a.name(), desc, cur == Some(a), vec2(w, 60.0)) {
                    self.set(p::ATTR_ANC, a as u8, p::ORD_ANC, a as u8);
                }
            }
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let half = (ui.available_width() - 28.0) / 2.0;
            let game = st.values.get(&p::ORD_GAME) == Some(&1);
            let clicked = ui.allocate_ui(vec2(half, 44.0), |ui| switch_row(ui, "Modo jogo", "Menos atraso no áudio", game)).inner;
            if clicked {
                self.set(p::ATTR_GAME, (!game) as u8, p::ORD_GAME, (!game) as u8);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if text_button(ui, "Mais opções", false) {
                    self.view = View::More;
                }
                if text_button(ui, "Toques dos fones", false) {
                    self.view = View::Touch;
                }
            });
        });
    }

    fn eq_ui(&mut self, ui: &mut egui::Ui, st: &device::State) {
        if let Some(mut ed) = self.eq_edit.take() {
            ui.label(RichText::new(if ed.idx.is_some() { "Editar perfil" } else { "Novo perfil" }).size(13.0));
            let (mut zero, mut del, mut cancel, mut save) = (false, false, false, false);
            ui.horizontal(|ui| {
                let labels: &[&str] = if ed.idx.is_some() { &["Zerar", "Excluir", "Cancelar", "Salvar"] } else { &["Zerar", "Cancelar", "Salvar"] };
                let w = ui.available_width() - 20.0 - labels.iter().map(|l| text_w(ui, l) + 8.0).sum::<f32>();
                let te = ui.add(egui::TextEdit::singleline(&mut ed.name).desired_width(w).margin(vec2(8.0, 7.0)).char_limit(20));
                save = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                zero = text_button(ui, "Zerar", false);
                del = ed.idx.is_some() && text_button(ui, "Excluir", false);
                cancel = text_button(ui, "Cancelar", false);
                save |= text_button(ui, "Salvar", true);
            });
            ui.label(RichText::new("Arraste os pontos entre os fones. Você ouve a mudança ao soltar.").color(DIM).size(13.0));
            let idx = ed.idx;
            if zero {
                ed.gains = [0; 10];
                ed.sent = true;
                self.send_gains(ed.gains);
            }
            self.eq_edit = Some(ed);
            if cancel {
                self.cancel_edit();
            } else if save {
                self.save_edit();
            } else if let (true, Some(i)) = (del, idx) {
                self.delete_profile(i);
            }
            return;
        }
        let cur = st.values.get(&p::ORD_EQ).copied();
        let custom = cur == Some(p::EQ_CUSTOM_READ);
        let active = self.active_index().filter(|_| custom);
        let mut pick = None;
        let mut new = false;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            const LEFT: f32 = 92.0;
            let grid = |ui: &mut egui::Ui, title: &str, cols: usize, names: Vec<(&str, bool)>| {
                let mut hit = None;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    let (r, _) = ui.allocate_exact_size(vec2(LEFT - 6.0, 32.0), Sense::hover());
                    label_at(ui.painter(), r.left_center(), Align2::LEFT_CENTER, title, 13.0, TEXT);
                    let w = (ui.available_width() - 8.0 - 6.0 * (cols - 1) as f32) / cols as f32;
                    ui.vertical(|ui| {
                        for (row, chunk) in names.chunks(cols).enumerate() {
                            ui.horizontal(|ui| {
                                for (c, (n, on)) in chunk.iter().enumerate() {
                                    if button(ui, n, *on, vec2(w, 32.0)) {
                                        hit = Some(row * cols + c);
                                    }
                                }
                            });
                        }
                    });
                });
                hit
            };
            let presets = p::EQ_PRESETS.iter().map(|x| (x.0, cur == Some(x.2))).collect();
            if let Some(i) = grid(ui, "Do fone", 6, presets) {
                pick = Some(Pick::Preset(p::EQ_PRESETS[i].1, p::EQ_PRESETS[i].2));
            }
            let mut mine: Vec<(&str, bool)> = self.profiles.iter().enumerate().map(|(i, x)| (x.name.as_str(), active == Some(i))).collect();
            mine.push(("Novo perfil", false));
            if let Some(i) = grid(ui, "Meus perfis", 3, mine) {
                if i < self.profiles.len() { pick = Some(Pick::Profile(i)) } else { new = true }
            }
        });
        if let Some(x) = pick {
            self.pick_eq(x);
        }
        if new {
            self.deleted = None;
            let gains = active.map(|i| self.profiles[i].gains).unwrap_or([0; 10]);
            self.eq_edit = Some(EqEdit { idx: None, name: eq::new_name(&self.profiles), gains, before: cur, sent: false });
        }
    }

    fn touch_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (i, name) in ["Esquerdo", "Direito"].iter().enumerate() {
                if text_button(ui, name, self.touch_side == i) {
                    self.touch_side = i;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if text_button(ui, "Restaurar padrão", false) {
                    for (t, (l, r)) in p::GESTURE_DEFAULTS.iter().enumerate() {
                        self.send_gesture(t, *l, *r);
                    }
                }
            });
        });
        let side = self.touch_side;
        let mut change: Option<(usize, u8)> = None;
        let half = (ui.available_width() - 28.0) / 2.0;
        for row in 0..2 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 28.0;
                for t in [row * 2, row * 2 + 1] {
                    let cur = if side == 0 { self.gestures[t].0 } else { self.gestures[t].1 };
                    ui.allocate_ui_with_layout(vec2(half, 34.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_width(half);
                        ui.label(RichText::new(p::GESTURE_TYPES[t]).size(14.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::ComboBox::from_id_salt(("toque", t, side)).width(176.0).height(320.0).selected_text(p::gesture_fun_name(cur)).show_ui(ui, |ui| {
                                for (code, name) in p::GESTURE_FUNS {
                                    if ui.selectable_label(cur == code, name).clicked() && cur != code {
                                        change = Some((t, code));
                                    }
                                }
                            });
                        });
                    });
                }
            });
        }
        if let Some((t, code)) = change {
            let (mut l, mut r) = self.gestures[t];
            if side == 0 { l = code } else { r = code }
            self.send_gesture(t, l, r);
        }
    }

    /// "Mais opções": recursos que o fone informa e "sobre".
    fn more_ui(&mut self, ui: &mut egui::Ui, st: &device::State) {
        // Reprodução automática: o fone informa (ordinal 0x0A), mas recusou o attr 0x06;
        // volta quando o comando certo for descoberto pela gravação do celular.
        self.option_row(ui, st, "Detecção de uso", "Pausa ao tirar o fone do ouvido", p::ATTR_WEAR, p::ORD_WEAR);
        ui.add_space(6.0);
        let name = st.name.clone().unwrap_or_else(|| "HAYLOU Flowbuds N55".into());
        let fw = st.hop_firmware.clone().or(st.firmware.clone()).unwrap_or_else(|| "—".into());
        ui.label(RichText::new(format!("{name}, firmware {fw}")).color(DIM).size(13.0));
        let hk = if self.hotkey_label.is_empty() { "O ícone da bandeja" } else { &self.hotkey_label };
        ui.label(RichText::new(format!("{hk} abre e fecha. O app continua na bandeja.")).color(DIM).size(13.0));
    }

    /// Rodapé: Voltar à esquerda, aviso do momento à direita.
    fn foot_ui(&mut self, ui: &mut egui::Ui, st: &device::State) {
        ui.spacing_mut().item_spacing.x = 6.0;
        if self.view != View::Home && self.eq_edit.is_none() {
            if text_button(ui, "Voltar", false) {
                self.view = View::Home;
            }
            let active = self.active_index().filter(|_| st.values.get(&p::ORD_EQ) == Some(&p::EQ_CUSTOM_READ));
            if let (View::Eq, Some(i)) = (self.view, active) {
                if text_button(ui, "Editar perfil", false) {
                    self.start_edit(i);
                }
            }
        }
        let recent = |t: Instant, s: u64| t.elapsed() < Duration::from_secs(s);
        let mut undo = false;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (text, color) = if self.rejected.is_some_and(|(_, t)| recent(t, 6)) {
                ("O fone não aceitou essa mudança", YELLOW)
            } else if self.deleted.as_ref().is_some_and(|d| recent(d.2, 8)) {
                undo = text_button(ui, "Desfazer", false);
                ("Perfil excluído", DIM)
            } else if self.saved.is_some_and(|t| recent(t, 4)) {
                ("Perfil salvo", DIM)
            } else if self.touch_sent.is_some_and(|t| recent(t, 4)) {
                ("Enviado ao fone", DIM)
            } else {
                return;
            };
            ui.label(RichText::new(text).color(color).size(13.0));
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        });
        if undo {
            self.undo_delete();
        }
    }
}

/// Painel sem o fone: o que fazer, e o aviso original guardado.
fn search_ui(ui: &mut egui::Ui, err: Option<String>) {
    let unpaired = err.as_deref().is_some_and(|e| e.contains("pareado"));
    ui.label(sb("Procurando o fone…", 22.0));
    ui.label(RichText::new(if unpaired {
        "O Windows ainda não conhece este N55. Pareie o fone nas configurações de Bluetooth e volte aqui."
    } else {
        "Tire os fones do estojo. O painel atualiza sozinho quando conectar."
    }).size(14.0));
    if unpaired && text_button(ui, "Abrir Bluetooth do Windows", true) {
        sys::open_bluetooth_settings();
    }
    if let Some(e) = err {
        egui::CollapsingHeader::new(RichText::new("Ver o aviso original").color(DIM).size(13.0)).id_salt("aviso").show(ui, |ui| {
            ui.label(RichText::new(e).color(DIM).size(12.0));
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
