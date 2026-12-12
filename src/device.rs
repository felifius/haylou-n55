//! Conexão com o N55: HOP no RFCOMM 11, bateria E/D/estojo pelo Fast Pair (RFCOMM 10).
use crate::protocol::{self as p, Battery};
use crate::rfcomm::{self, Socket};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Default, Debug, Clone)]
pub struct State {
    pub connected: bool,
    pub hop_battery: Option<u8>,
    pub fastpair: Option<Battery>,
    pub firmware: Option<String>,
    pub values: BTreeMap<u8, u8>,
    pub unsupported: BTreeSet<u8>,
    pub runinfo_count: u64,
    pub name: Option<String>,
    pub hop_firmware: Option<String>,
}

impl State {
    pub fn battery(&self) -> Battery {
        let mut b = self.fastpair.clone().unwrap_or_default();
        if b.left.is_none() && b.right.is_none() {
            b.single = self.hop_battery;
        }
        b
    }
    pub fn anc(&self) -> Option<p::Anc> {
        self.values.get(&p::ORD_ANC).copied().and_then(p::Anc::from_value)
    }
}

type Shared = Arc<(Mutex<State>, Condvar)>;
pub type OnChange = Arc<dyn Fn() + Send + Sync>;

pub struct Device {
    #[allow(dead_code)]
    pub mac: u64,
    sock: Arc<Socket>,
    shared: Shared,
    sn: AtomicU8,
    stop: Arc<std::sync::atomic::AtomicBool>,
    fp_sock: Arc<Mutex<Option<Arc<Socket>>>>,
}

/// Registro simples em %APPDATA%\haylou-n55\log.txt (ajuda a diagnosticar no PC do usuário).
pub fn log(msg: &str) {
    use std::io::Write;
    let path = config_path().with_file_name("log.txt");
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    if std::fs::metadata(&path).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "{t} {msg}");
    }
}

/// Canal Fast Pair (10) aberto em segundo plano: o fone manda a bateria E/D/estojo
/// ao conectar e sempre que ela muda. Se cair, reconecta.
fn fastpair_loop(mac: u64, shared: Shared, on_change: Option<OnChange>, stop: Arc<std::sync::atomic::AtomicBool>, slot: Arc<Mutex<Option<Arc<Socket>>>>, mut first: Option<Arc<Socket>>) {
    let alive = || !stop.load(Ordering::Relaxed) && shared.0.lock().unwrap().connected;
    let mut attempt = 0u32;
    while alive() {
        attempt += 1;
        let opened = match first.take() {
            Some(s) => Ok(s),
            None => Socket::connect(mac, p::FASTPAIR_CHANNEL).map(Arc::new),
        };
        let sock = match opened {
            Ok(s) => s,
            Err(e) => {
                log(&format!("fastpair: connect falhou (tentativa {attempt}): {e}"));
                for _ in 0..(if attempt < 4 { 5 } else { 30 }) {
                    if !alive() { return; }
                    std::thread::sleep(Duration::from_secs(1));
                }
                continue;
            }
        };
        log("fastpair: canal 10 aberto");
        let _ = sock.set_read_timeout(Some(Duration::from_millis(1000)));
        let hello = |s: &Socket| {
            for m in p::FASTPAIR_HELLO {
                if let Err(e) = s.send_all(m) {
                    log(&format!("fastpair: envio falhou: {e}"));
                }
            }
        };
        hello(&sock);
        let mut last_hello = Instant::now();
        *slot.lock().unwrap() = Some(sock.clone());
        let mut data: Vec<u8> = vec![];
        let mut buf = [0u8; 512];
        while alive() {
            match sock.recv(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    log(&format!("fastpair rx: {}", p::hex(&buf[..n])));
                    data.extend_from_slice(&buf[..n]);
                    let mut i = 0;
                    let mut changed = false;
                    while i + 4 <= data.len() {
                        let len = ((data[i + 2] as usize) << 8) | data[i + 3] as usize;
                        if i + 4 + len > data.len() { break; }
                        let (g, c, v) = (data[i], data[i + 1], &data[i + 4..i + 4 + len]);
                        if g == 0x03 && c == 0x03 {
                            shared.0.lock().unwrap().fastpair = Some(p::fastpair_battery(v));
                            changed = true;
                        } else if g == 0x03 && c == 0x09 {
                            shared.0.lock().unwrap().firmware = Some(String::from_utf8_lossy(v).into_owned());
                            changed = true;
                        }
                        i += 4 + len;
                    }
                    data.drain(..i);
                    if data.len() > 4096 { data.clear(); }
                    if changed {
                        if let Some(f) = &on_change { f(); }
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::TimedOut || e.kind() == io::ErrorKind::WouldBlock => {
                    // sem bateria ainda: pede de novo de vez em quando
                    let none = shared.0.lock().unwrap().fastpair.is_none();
                    if last_hello.elapsed() > Duration::from_secs(if none { 20 } else { 120 }) {
                        hello(&sock);
                        last_hello = Instant::now();
                    }
                    continue;
                }
                Err(e) => { log(&format!("fastpair: leitura caiu: {e}")); break; }
            }
        }
        sock.shutdown();
        *slot.lock().unwrap() = None;
        attempt = 0;
        std::thread::sleep(Duration::from_secs(3));
    }
}

/// Lê o que o fone manda no canal Fast Pair logo ao conectar.
pub fn read_fastpair(mac: u64) -> io::Result<p::FastPairInfo> {
    let s = Socket::connect(mac, p::FASTPAIR_CHANNEL)?;
    s.set_read_timeout(Some(Duration::from_millis(300)))?;
    let mut data = vec![];
    let mut buf = [0u8; 512];
    let end = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < end {
        match s.recv(&mut buf) {
            Ok(0) => break,
            Ok(n) => data.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == io::ErrorKind::TimedOut => continue,
            Err(_) => break,
        }
    }
    s.shutdown();
    Ok(p::fastpair_info(&data))
}

impl Device {
    pub fn connect(mac: u64, on_change: Option<OnChange>) -> io::Result<Device> {
        let shared: Shared = Arc::new((Mutex::new(State::default()), Condvar::new()));
        // O canal Fast Pair (10) precisa abrir ANTES do 11: na v1.1 foi assim que a bateria E/D apareceu.
        let fp_first = match Socket::connect(mac, p::FASTPAIR_CHANNEL) {
            Ok(s) => {
                log("fastpair: canal 10 aberto antes do 11");
                Some(Arc::new(s))
            }
            Err(e) => {
                log(&format!("fastpair: canal 10 falhou antes do 11: {e}"));
                None
            }
        };
        let sock = Arc::new(Socket::connect(mac, p::HOP_CHANNEL)?);
        log("hop: canal 11 aberto");
        shared.0.lock().unwrap().connected = true;
        let (s2, sh2, oc2) = (sock.clone(), shared.clone(), on_change.clone());
        std::thread::spawn(move || reader(s2, sh2, oc2));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let fp_sock = Arc::new(Mutex::new(None));
        let (sh3, st3, fs3) = (shared.clone(), stop.clone(), fp_sock.clone());
        std::thread::spawn(move || fastpair_loop(mac, sh3, on_change, st3, fs3, fp_first));
        Ok(Device { mac, sock, shared, sn: AtomicU8::new(0), stop, fp_sock })
    }

    fn next_sn(&self) -> u8 {
        let v = self.sn.load(Ordering::Relaxed) % 0xFF + 1;
        self.sn.store(v, Ordering::Relaxed);
        v
    }

    pub fn state(&self) -> State {
        self.shared.0.lock().unwrap().clone()
    }

    pub fn is_connected(&self) -> bool {
        self.shared.0.lock().unwrap().connected
    }

    /// Nome e versão do firmware (info bits 0 e 1).
    pub fn request_about(&self) -> io::Result<()> {
        self.sock.send_all(&p::build_get_info_bit(0, self.next_sn()))?;
        self.sock.send_all(&p::build_get_info_bit(1, self.next_sn()))
    }

    pub fn refresh(&self) -> io::Result<()> {
        self.sock.send_all(&p::build_get_battery(self.next_sn()))?;
        self.sock.send_all(&p::build_get_tws_battery(self.next_sn()))?;
        self.sock.send_all(&p::build_get_runinfo(self.next_sn()))
    }

    /// EQ personalizado: 10 ganhos de -12 a +12 dB (31 Hz .. 16 kHz). O fone passa para "Personalizado".
    pub fn set_custom_eq(&self, gains: &[i8; 10]) -> io::Result<()> {
        log(&format!("EQ personalizado: {}", p::gains_string(gains)));
        self.sock.send_all(&p::build_custom_eq(gains, self.next_sn()))
    }

    /// Diagnóstico: manda o texto do EQ como está (veja protocol::eq_raw_text).
    pub fn send_eq_text(&self, text: &str) -> io::Result<()> {
        log(&format!("EQ texto: {text:?}"));
        self.sock.send_all(&p::build_eq_text(text, self.next_sn()))
    }

    /// Toques: tipo 0..3 (único, duplo, triplo, longo) e a função de cada lado (protocol::GESTURE_FUNS).
    pub fn set_gesture(&self, gtype: u8, left: u8, right: u8) -> io::Result<()> {
        log(&format!("Toque {gtype}: E={left} D={right}"));
        self.sock.send_all(&p::build_gesture(gtype, left, right, self.next_sn()))
    }

    pub fn set(&self, attr: u8, value: u8) -> io::Result<()> {
        self.sock.send_all(&p::build_set(attr, value, self.next_sn()))
    }

    /// Pede o estado e espera a resposta do run-info.
    pub fn refresh_wait(&self, timeout: Duration) -> io::Result<bool> {
        let before = self.shared.0.lock().unwrap().runinfo_count;
        self.refresh()?;
        let (m, cv) = &*self.shared;
        let g = m.lock().unwrap();
        let (g, _) = cv.wait_timeout_while(g, timeout, |s| s.runinfo_count == before && s.connected).unwrap();
        Ok(g.runinfo_count != before)
    }

    /// Envia e confirma relendo o ordinal. Devolve o valor que o fone reporta depois.
    pub fn set_confirm(&self, attr: u8, value: u8, ordinal: u8) -> io::Result<Option<u8>> {
        self.set(attr, value)?;
        std::thread::sleep(Duration::from_millis(500));
        self.refresh_wait(Duration::from_secs(3))?;
        Ok(self.state().values.get(&ordinal).copied())
    }

    pub fn close(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(s) = self.fp_sock.lock().unwrap().take() {
            s.shutdown();
        }
        self.sock.shutdown();
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.close();
    }
}

fn reader(sock: Arc<Socket>, shared: Shared, on_change: Option<OnChange>) {
    let mut buf = vec![];
    let mut chunk = [0u8; 1024];
    loop {
        let n = match sock.recv(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        buf.extend_from_slice(&chunk[..n]);
        // processa só até o último footer completo
        let Some(end) = buf.windows(3).rposition(|w| w == p::FOOTER) else { continue };
        let done: Vec<u8> = buf.drain(..end + 3).collect();
        {
            let (m, cv) = &*shared;
            let mut st = m.lock().unwrap();
            for fr in p::split_frames(&done) {
                if let Some(f) = p::parse_frame(fr) {
                    let u = p::interpret(&f);
                    if let Some(b) = u.battery_single {
                        st.hop_battery = Some(b);
                    }
                    if u.name.is_some() {
                        st.name = u.name.clone();
                    }
                    if u.firmware.is_some() {
                        st.hop_firmware = u.firmware.clone();
                    }
                    if let Some(b) = u.tws {
                        st.fastpair = Some(b); // mesma estrutura: esquerdo/direito/estojo
                    }
                    for (k, v) in u.values {
                        st.values.insert(k, v);
                        st.unsupported.remove(&k);
                    }
                    for k in u.unsupported {
                        st.values.remove(&k);
                        st.unsupported.insert(k);
                    }
                    if u.is_runinfo {
                        st.runinfo_count += 1;
                    }
                }
            }
            cv.notify_all();
        }
        if let Some(f) = &on_change {
            f();
        }
    }
    let (m, cv) = &*shared;
    m.lock().unwrap().connected = false;
    cv.notify_all();
    if let Some(f) = &on_change {
        f();
    }
}

// ───────── endereço do fone ─────────
fn config_path() -> std::path::PathBuf {
    let base = std::env::var_os("APPDATA").map(Into::into).unwrap_or_else(std::env::temp_dir);
    std::path::PathBuf::from(base).join("haylou-n55").join("mac.txt")
}

pub fn save_mac(mac: u64) {
    let p = config_path();
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    let _ = std::fs::write(p, rfcomm::fmt_mac(mac));
}

#[cfg(windows)]
pub fn find_windows_mac() -> Option<u64> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "Get-PnpDevice -Class Bluetooth | Where-Object FriendlyName -like '*N55*' | ForEach-Object { $_.InstanceId }",
        ])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .ok()?;
    extract_mac(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(not(windows))]
pub fn find_windows_mac() -> Option<u64> {
    None
}

/// Tira o endereço de um InstanceId tipo BTHENUM\DEV_DCB7DB80314E\...
pub fn extract_mac(text: &str) -> Option<u64> {
    let up = text.to_uppercase();
    let i = up.find("DEV_")?;
    rfcomm::parse_mac(up.get(i + 4..i + 16)?)
}

/// Endereço: argumento > salvo > descoberto no Windows.
pub fn resolve_mac(arg: Option<&str>) -> Result<u64, String> {
    let mac = match arg {
        Some(a) => rfcomm::parse_mac(a).ok_or("endereço inválido (use 12 dígitos hex)")?,
        None => std::fs::read_to_string(config_path())
            .ok()
            .and_then(|s| rfcomm::parse_mac(&s))
            .or_else(find_windows_mac)
            .ok_or("Não achei o N55 pareado no Windows. Pareie o fone ou use --mac DCB7DB80314E")?,
    };
    save_mac(mac);
    Ok(mac)
}

#[cfg(test)]
mod tests {
    #[test]
    fn instance_id() {
        let t = "BTHENUM\\DEV_DCB7DB80314E\\A&3FE2FA2&1&BLUETOOTHDEVICE_DCB7DB80314E\r\n";
        assert_eq!(super::extract_mac(t), Some(0xDCB7DB80314E));
    }
}
