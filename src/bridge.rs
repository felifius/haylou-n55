//! Ponte local para o widget da Game Bar falar com o app.
//! Protocolo de texto: o cliente manda uma linha e recebe uma linha de JSON.
//!   state            → estado atual
//!   abrir            → mostra o painel
//!   anc <0|1|2|4>    → muda o modo de ruído
//!   game <0|1>       → modo jogo
//!   eq <nome>        → preset de EQ (padrão, pop, grave, rock, suave, clássico)
//! Dois transportes com o mesmo protocolo: named pipe \\.\pipe\HaylouN55
//! (com ACL que libera apps de pacote/AppContainer) e TCP 127.0.0.1:47555.
use std::io::{BufRead, BufReader, Write};
use std::sync::Arc;

pub const PIPE_NAME: &str = r"\\.\pipe\HaylouN55";
pub const TCP_ADDR: &str = "127.0.0.1:47555";

pub type Handler = Arc<dyn Fn(&str) -> String + Send + Sync>;

/// Manda um comando para o app que já está aberto.
pub fn send(cmd: &str) -> std::io::Result<()> {
    let addr = TCP_ADDR.parse().expect("endereço");
    let mut s = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(2))?;
    s.set_read_timeout(Some(std::time::Duration::from_secs(2)))?;
    writeln!(s, "{cmd}")?;
    BufReader::new(s).read_line(&mut String::new())?;
    Ok(())
}

pub fn start(h: Handler) {
    let h2 = h.clone();
    std::thread::spawn(move || tcp_loop(h2));
    #[cfg(windows)]
    std::thread::spawn(move || pipe_loop(h));
    #[cfg(not(windows))]
    let _ = h;
}

fn tcp_loop(h: Handler) {
    let Ok(l) = std::net::TcpListener::bind(TCP_ADDR) else { return };
    for s in l.incoming().flatten() {
        let h = h.clone();
        std::thread::spawn(move || {
            let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(5)));
            let mut r = BufReader::new(match s.try_clone() { Ok(c) => c, Err(_) => return });
            let mut w = s;
            let mut line = String::new();
            // várias linhas na mesma conexão
            while r.read_line(&mut line).map(|n| n > 0).unwrap_or(false) {
                let out = h(line.trim());
                if w.write_all(out.as_bytes()).and_then(|_| w.write_all(b"\n")).is_err() {
                    break;
                }
                line.clear();
            }
        });
    }
}

#[cfg(windows)]
fn pipe_loop(h: Handler) {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, LocalFree, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    use windows_sys::Win32::Storage::FileSystem::{FlushFileBuffers, ReadFile, WriteFile, PIPE_ACCESS_DUPLEX};
    use windows_sys::Win32::System::Pipes::*;

    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    // Todos (WD) + todos os apps de pacote (AC), integridade baixa liberada (LW).
    let sddl = wide("D:(A;;GA;;;WD)(A;;GA;;;AC)(A;;GA;;;S-1-15-2-2)S:(ML;;NW;;;LW)");
    let mut sd = std::ptr::null_mut();
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut()) == 0 {
            return;
        }
    }
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd,
        bInheritHandle: 0,
    };
    let name = wide(PIPE_NAME);
    loop {
        let hp = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                PIPE_UNLIMITED_INSTANCES,
                4096,
                4096,
                0,
                &sa,
            )
        };
        if hp == INVALID_HANDLE_VALUE {
            std::thread::sleep(std::time::Duration::from_secs(2));
            continue;
        }
        let ok = unsafe { ConnectNamedPipe(hp, std::ptr::null_mut()) } != 0 || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
        if !ok {
            unsafe { CloseHandle(hp) };
            continue;
        }
        let h = h.clone();
        let hp_us = hp as usize;
        std::thread::spawn(move || {
            let hp = hp_us as windows_sys::Win32::Foundation::HANDLE;
            let mut buf = Vec::new();
            let mut chunk = [0u8; 512];
            loop {
                let mut n = 0u32;
                let r = unsafe { ReadFile(hp, chunk.as_mut_ptr(), chunk.len() as u32, &mut n, std::ptr::null_mut()) };
                if r == 0 || n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n as usize]);
                let mut quit = false;
                while let Some(i) = buf.iter().position(|&b| b == b'\n') {
                    let line: Vec<u8> = buf.drain(..=i).collect();
                    let out = h(String::from_utf8_lossy(&line).trim()) + "\n";
                    let mut w = 0u32;
                    if unsafe { WriteFile(hp, out.as_ptr(), out.len() as u32, &mut w, std::ptr::null_mut()) } == 0 {
                        quit = true;
                        break;
                    }
                    unsafe { FlushFileBuffers(hp) };
                }
                if quit {
                    break;
                }
            }
            unsafe {
                DisconnectNamedPipe(hp);
                CloseHandle(hp);
            }
        });
    }
    #[allow(unreachable_code)]
    unsafe {
        LocalFree(sd as _);
    }
}

/// Escapa texto para JSON.
pub fn js(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            c if (c as u32) < 0x20 => o += &format!("\\u{:04x}", c as u32),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

pub fn opt(v: Option<u8>) -> String {
    v.map(|x| x.to_string()).unwrap_or("null".into())
}
