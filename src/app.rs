//! App residente: ícone na bandeja, popup ao conectar e painel estilo Game Bar.
//! Uma única janela sem borda que muda de papel: escondida, popup ou painel.
use crate::device::{self, Device};
use crate::protocol::{self as p, Anc};
use crate::sys;
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const POPUP: Vec2 = Vec2::new(380.0, 236.0);
const PANEL: Vec2 = Vec2::new(340.0, 400.0);
const BG: Color32 = Color32::from_rgb(0x24, 0x25, 0x29);
const LINE: Color32 = Color32::from_rgb(0x3A, 0x3C, 0x42);
const DIM: Color32 = Color32::from_rgb(0xA7, 0xAB, 0xB3);
const ACCENT: Color32 = Color32::from_rgb(0x60, 0xA5, 0xFA);
const ON_ACCENT: Color32 = Color32::from_rgb(0x0B, 0x12, 0x20);
const GREEN: Color32 = Color32::from_rgb(0x4A, 0xDE, 0x80);
const YELLOW: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);
const RED: Color32 = Color32::from_rgb(0xF8, 0x71, 0x71);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Hidden,
    Popup,
    Panel,
}

enum Cmd {
    Set { attr: u8, value: u8, ordinal: u8 },
}

#[derive(Default)]
struct Shared {
    device: Option<Arc<Device>>,
    popup_request: bool,
    last_error: Option<String>,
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
    pinned: bool,
    was_focused: bool,
    shown_at: Instant,
    hotkey_label: String,
    _hotkeys: Option<GlobalHotKeyManager>,
    tray: Option<TrayIcon>,
    tray_tip: String,
    tray_level: u8,
    autostart_item: Option<CheckMenuItem>,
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
                            let _ = d.refresh_wait(Duration::from_secs(3));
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
            next_try = Instant::now() + Duration::from_secs(8);
            ctx.request_repaint();
        }
        match rx.recv_timeout(Duration::from_secs(if connected { 30 } else { 4 })) {
            Ok(Cmd::Set { attr, value, ordinal }) => {
                if let Some(d) = sh.lock().unwrap().device.clone() {
                    let _ = d.set_confirm(attr, value, ordinal);
                }
                ctx.request_repaint();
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
    let st = s.device.as_ref().map(|d| d.state()).unwrap_or_default();
    let b = st.battery();
    let eq = st.values.get(&p::ORD_EQ).copied();
    format!(
        "{{\"ok\":true,\"connected\":{},\"left\":{},\"right\":{},\"case\":{},\"single\":{},\"anc\":{},\"game\":{},\"eq\":{},\"eq_name\":{},\"firmware\":{},\"error\":{}}}",
        st.connected,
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
    let n = 32usize;
    let mut px = vec![0u8; n * n * 4];
    let col = match level {
        0 => [0xA7, 0xAB, 0xB3],
        1 => [0x4A, 0xDE, 0x80],
        2 => [0xFB, 0xBF, 0x24],
        _ => [0xF8, 0x71, 0x71],
    };
    let mut put = |x: usize, y: usize, c: [u8; 3]| {
        if x < n && y < n {
            let i = (y * n + x) * 4;
            px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    };
    let white = [0xF3, 0xF3, 0xF3];
    // arco do fone
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (x as f32 - 15.5, y as f32 - 16.0);
            let d = (dx * dx + dy * dy).sqrt();
            if (10.5..13.0).contains(&d) && dy < 2.0 {
                put(x, y, white);
            }
        }
    }
    // conchas
    for y in 15..28 {
        for x in 2..9 {
            put(x, y, white);
        }
        for x in 23..30 {
            put(x, y, white);
        }
    }
    // ponto de status (bateria do lado mais fraco)
    for y in 19..32 {
        for x in 19..32 {
            let (dx, dy) = (x as f32 - 25.0, y as f32 - 25.5);
            let d = (dx * dx + dy * dy).sqrt();
            if d < 6.5 {
                put(x, y, if d < 5.0 { col } else { [0x1C, 0x1D, 0x20] });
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
        Some(v) if v > 35 => GREEN,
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

        // bandeja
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

        App {
            tx,
            shared,
            events,
            mode: if start_hidden { Mode::Hidden } else { Mode::Panel },
            applied: None,
            popup_until: Instant::now(),
            pinned: false,
            was_focused: false,
            shown_at: Instant::now(),
            hotkey_label,
            _hotkeys: hk_mgr,
            tray,
            tray_tip: String::new(),
            tray_level: 0,
            autostart_item: Some(auto),
        }
    }

    fn set(&self, attr: u8, value: u8, ordinal: u8) {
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
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(POPUP));
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(r - POPUP.x - 12.0, b - POPUP.y - 12.0)));
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            }
            Mode::Panel => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(PANEL));
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(r - PANEL.x - 24.0, t + 80.0)));
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        self.shown_at = Instant::now();
        self.was_focused = false;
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
        while let Ok(ev) = self.events.try_recv() {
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
        let st = dev.as_ref().map(|d| d.state()).unwrap_or_default();
        self.update_tray(&st, st.connected);

        let hovered = ctx.input(|i| i.pointer.has_pointer());
        if self.mode == Mode::Popup && !hovered && Instant::now() > self.popup_until {
            self.mode = Mode::Hidden;
        }
        if self.mode == Mode::Panel && !self.pinned {
            let focused = ctx.input(|i| i.viewport().focused).unwrap_or(false);
            if focused {
                self.was_focused = true;
            } else if self.was_focused && self.shown_at.elapsed() > Duration::from_millis(400) {
                self.mode = Mode::Hidden; // clicou fora: fecha, como a Game Bar
            }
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
        let st = dev.as_ref().map(|d| d.state()).unwrap_or_default();
        let err = self.shared.lock().unwrap().last_error.clone();
        let frame = egui::Frame::new()
            .fill(BG)
            .stroke(Stroke::new(1.0, LINE))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(16);
        frame.show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            match self.mode {
                Mode::Popup => self.popup_ui(ui, &st),
                _ => self.panel_ui(ui, &st, err),
            }
        });
    }
}

fn style(ctx: &egui::Context) {
    ctx.set_visuals(egui::Visuals::dark());
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 10.0);
        s.spacing.button_padding = Vec2::new(10.0, 6.0);
    });
}

fn battery_block(ui: &mut egui::Ui, label: &str, v: Option<u8>, big: f32) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).color(DIM).size(12.0));
        let txt = v.map(|x| format!("{x}%")).unwrap_or("—".into());
        ui.label(RichText::new(txt).size(big).strong().color(if v.is_some() { Color32::WHITE } else { DIM }));
        let (rect, _) = ui.allocate_exact_size(Vec2::new(86.0, 4.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 2.0, LINE);
        if let Some(x) = v {
            let mut r = rect;
            r.set_width(rect.width() * x as f32 / 100.0);
            ui.painter().rect_filled(r, 2.0, pct_color(v));
        }
    });
}

fn pill(ui: &mut egui::Ui, text: &str, on: bool, w: f32, h: f32) -> bool {
    let b = egui::Button::new(RichText::new(text).size(12.5).strong().color(if on { ON_ACCENT } else { Color32::WHITE }))
        .fill(if on { ACCENT } else { Color32::from_rgb(0x30, 0x32, 0x37) })
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(w, h));
    ui.add(b).clicked()
}

impl App {
    fn popup_ui(&mut self, ui: &mut egui::Ui, st: &device::State) {
        let b = st.battery();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Haylou Flowbuds N55").size(15.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new("✕").color(DIM)).frame(false)).clicked() {
                    self.mode = Mode::Hidden;
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let (l, r) = if b.left.is_some() || b.right.is_some() { (b.left, b.right) } else { (b.single, None) };
            battery_block(ui, "Esquerdo", l, 26.0);
            ui.add_space(14.0);
            battery_block(ui, "Direito", r, 26.0);
            ui.add_space(14.0);
            battery_block(ui, "Estojo", b.case, 26.0);
        });
        ui.add_space(6.0);
        let anc = st.anc().map(|a| a.name()).unwrap_or("?");
        let eq = st.values.get(&p::ORD_EQ).map(|v| p::eq_name(*v)).unwrap_or("?");
        ui.label(RichText::new(format!("Conectado · {anc} · EQ {eq}")).color(DIM).size(12.0));
        if pill(ui, "Abrir painel", false, ui.available_width(), 34.0) {
            self.mode = Mode::Panel;
        }
    }

    fn panel_ui(&mut self, ui: &mut egui::Ui, st: &device::State, err: Option<String>) {
        // cabeçalho arrastável
        let head = ui.horizontal(|ui| {
            ui.label(RichText::new("Haylou N55").size(15.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let pin_txt = if self.pinned { "Fixado" } else { "Fixar" };
                if ui
                    .add(egui::Button::new(RichText::new(pin_txt).size(12.0).color(if self.pinned { ACCENT } else { DIM })).frame(false))
                    .on_hover_text("Deixa o painel na tela mesmo clicando fora")
                    .clicked()
                {
                    self.pinned = !self.pinned;
                    let lvl = if self.pinned { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::AlwaysOnTop };
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::WindowLevel(lvl));
                }
            });
        });
        let drag = ui.interact(head.response.rect, egui::Id::new("drag"), egui::Sense::drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        if !st.connected {
            ui.add_space(20.0);
            ui.label(RichText::new("Procurando o fone…").size(16.0));
            ui.label(RichText::new("Tire os fones do estojo. O painel atualiza sozinho quando conectar.").color(DIM));
            if let Some(e) = err {
                ui.label(RichText::new(e).color(DIM).size(11.0));
            }
            return;
        }

        let b = st.battery();
        ui.horizontal(|ui| {
            let (l, r) = if b.left.is_some() || b.right.is_some() { (b.left, b.right) } else { (b.single, None) };
            battery_block(ui, "Esquerdo", l, 20.0);
            ui.add_space(8.0);
            battery_block(ui, "Direito", r, 20.0);
            ui.add_space(8.0);
            battery_block(ui, "Estojo", b.case, 20.0);
        });
        ui.separator();

        ui.label(RichText::new("Controle de ruído").color(DIM).size(12.0));
        let cur = st.anc();
        let w = (ui.available_width() - 8.0) / 2.0;
        egui::Grid::new("anc").num_columns(2).spacing([8.0, 8.0]).show(ui, |ui| {
            for (i, a) in Anc::ALL.iter().enumerate() {
                if pill(ui, a.name(), cur == Some(*a), w, 38.0) {
                    self.set(p::ATTR_ANC, *a as u8, p::ORD_ANC);
                }
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });

        let game = st.values.get(&p::ORD_GAME) == Some(&1);
        ui.horizontal(|ui| {
            ui.label("Game Mode");
            ui.label(RichText::new(if game { "baixa latência" } else { "" }).color(DIM).size(11.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if pill(ui, if game { "Ligado" } else { "Desligado" }, game, 96.0, 30.0) {
                    self.set(p::ATTR_GAME, (!game) as u8, p::ORD_GAME);
                }
            });
        });

        ui.label(RichText::new("Equalizador").color(DIM).size(12.0));
        let cur_eq = st.values.get(&p::ORD_EQ).copied();
        ui.horizontal_wrapped(|ui| {
            for (name, wv, r) in p::EQ_PRESETS {
                if pill(ui, name, cur_eq == Some(r), 0.0, 28.0) {
                    self.set(p::ATTR_EQ, wv, p::ORD_EQ);
                }
            }
        });
        if cur_eq == Some(p::EQ_CUSTOM_READ) {
            ui.label(RichText::new("Personalizado (definido no app do celular)").color(DIM).size(11.0));
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            let hk = if self.hotkey_label.is_empty() { "ícone na bandeja".to_string() } else { self.hotkey_label.clone() };
            ui.label(RichText::new(format!("{hk} abre e fecha · Esc fecha")).color(DIM).size(11.0));
        });
    }
}

pub fn run(start_hidden: bool) -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Haylou N55")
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
