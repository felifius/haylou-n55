//! Socket RFCOMM (Bluetooth clássico) via Winsock. Só existe no Windows.
use std::io;
use std::time::Duration;

pub fn parse_mac(s: &str) -> Option<u64> {
    let h: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if h.len() != 12 {
        return None;
    }
    u64::from_str_radix(&h, 16).ok()
}

pub fn fmt_mac(m: u64) -> String {
    (0..6).rev().map(|i| format!("{:02X}", (m >> (i * 8)) & 0xFF)).collect::<Vec<_>>().join(":")
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::Once;
    use windows_sys::Win32::Devices::Bluetooth::{AF_BTH, BTHPROTO_RFCOMM, SOCKADDR_BTH};
    use windows_sys::Win32::Networking::WinSock::*;

    static INIT: Once = Once::new();

    fn last_err() -> io::Error {
        io::Error::from_raw_os_error(unsafe { WSAGetLastError() } as i32)
    }

    pub struct Socket(SOCKET);

    unsafe impl Send for Socket {}
    unsafe impl Sync for Socket {}

    impl Socket {
        pub fn connect(mac: u64, channel: u8) -> io::Result<Socket> {
            INIT.call_once(|| unsafe {
                let mut d: WSADATA = std::mem::zeroed();
                WSAStartup(0x0202, &mut d);
            });
            unsafe {
                let s = socket(AF_BTH as i32, SOCK_STREAM, BTHPROTO_RFCOMM as i32);
                if s == INVALID_SOCKET {
                    return Err(last_err());
                }
                let mut addr: SOCKADDR_BTH = std::mem::zeroed();
                addr.addressFamily = AF_BTH;
                addr.btAddr = mac;
                addr.port = channel as u32;
                let r = connect(
                    s,
                    &addr as *const SOCKADDR_BTH as *const SOCKADDR,
                    std::mem::size_of::<SOCKADDR_BTH>() as i32,
                );
                if r == SOCKET_ERROR {
                    let e = last_err();
                    closesocket(s);
                    return Err(e);
                }
                Ok(Socket(s))
            }
        }

        pub fn set_read_timeout(&self, d: Option<Duration>) -> io::Result<()> {
            let ms: u32 = d.map(|d| d.as_millis().max(1) as u32).unwrap_or(0);
            let r = unsafe {
                setsockopt(self.0, SOL_SOCKET, SO_RCVTIMEO, &ms as *const u32 as *const u8, 4)
            };
            if r == SOCKET_ERROR { Err(last_err()) } else { Ok(()) }
        }

        /// Ok(0) = conexão fechada. Err(TimedOut) = nada chegou no prazo.
        pub fn recv(&self, buf: &mut [u8]) -> io::Result<usize> {
            let n = unsafe { recv(self.0, buf.as_mut_ptr(), buf.len() as i32, 0) };
            if n == SOCKET_ERROR {
                let e = last_err();
                if e.raw_os_error() == Some(WSAETIMEDOUT as i32) {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                return Err(e);
            }
            Ok(n as usize)
        }

        pub fn send_all(&self, mut data: &[u8]) -> io::Result<()> {
            while !data.is_empty() {
                let n = unsafe { send(self.0, data.as_ptr(), data.len() as i32, 0) };
                if n == SOCKET_ERROR {
                    return Err(last_err());
                }
                data = &data[n as usize..];
            }
            Ok(())
        }

        pub fn shutdown(&self) {
            unsafe {
                shutdown(self.0, SD_BOTH);
            }
        }
    }

    impl Drop for Socket {
        fn drop(&mut self) {
            unsafe {
                closesocket(self.0);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub struct Socket;
    fn unsupported() -> io::Error {
        io::Error::new(io::ErrorKind::Unsupported, "Bluetooth clássico só no Windows")
    }
    impl Socket {
        pub fn connect(_mac: u64, _channel: u8) -> io::Result<Socket> { Err(unsupported()) }
        pub fn set_read_timeout(&self, _d: Option<Duration>) -> io::Result<()> { Err(unsupported()) }
        pub fn recv(&self, _buf: &mut [u8]) -> io::Result<usize> { Err(unsupported()) }
        pub fn send_all(&self, _data: &[u8]) -> io::Result<()> { Err(unsupported()) }
        pub fn shutdown(&self) {}
    }
}

pub use imp::Socket;

#[cfg(test)]
mod tests {
    #[test]
    fn mac() {
        let m = super::parse_mac("DCB7DB80314E").unwrap();
        assert_eq!(m, 0xDCB7DB80314E);
        assert_eq!(super::fmt_mac(m), "DC:B7:DB:80:31:4E");
        assert_eq!(super::parse_mac("dc:b7:db:80:31:4e"), Some(m));
    }
}
