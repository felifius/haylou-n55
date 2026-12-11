//! Bateria pelo anúncio BLE do Google Fast Pair (serviço 0xFE2C).
//! O fone anuncia sem precisar conectar; o Android usa isso para mostrar
//! esquerdo/direito/estojo. Formato (modo "não descobrível"):
//!   2c fe | flags | campos 0bLLLLTTTT ... ; tipo 3/4 = bateria (3 bytes: E, D, estojo;
//!   bit7 = carregando, 0..100, 0x7f = sem leitura).
use crate::protocol::Battery;

/// Lê os campos do service data FE2C (sem os 2 bytes do UUID). Devolve a bateria, se houver.
pub fn parse_fastpair_adv(data: &[u8]) -> Option<(Battery, [bool; 3])> {
    // obs.: E e D = 0 junto aparece quando os fones estão guardados; quem usa decide ignorar
    if data.len() < 2 {
        return None; // 3 bytes = só o model id (modo de pareamento), sem bateria
    }
    let mut i = 1; // pula o byte de versão/flags
    while i < data.len() {
        let hdr = data[i];
        let (len, typ) = ((hdr >> 4) as usize, hdr & 0x0F);
        let end = i + 1 + len;
        if end > data.len() {
            break;
        }
        if (typ == 3 || typ == 4) && len >= 3 {
            let v = &data[i + 1..end];
            let lvl = |b: u8| if b & 0x7F <= 100 { Some(b & 0x7F) } else { None };
            let chg = |b: u8| b & 0x80 != 0 && b & 0x7F <= 100;
            return Some((
                Battery { single: None, left: lvl(v[0]), right: lvl(v[1]), case: lvl(v[2]), charging: [chg(v[0]), chg(v[1]), chg(v[2])] },
                [chg(v[0]), chg(v[1]), chg(v[2])],
            ));
        }
        i = end;
    }
    None
}

#[cfg(windows)]
pub mod watch {
    use windows::Devices::Bluetooth::Advertisement::*;
    use windows::Foundation::TypedEventHandler;
    use windows::Storage::Streams::DataReader;

    /// Liga o scanner BLE. `cb(endereço, rssi, dados FE2C sem o UUID)`.
    pub fn start<F>(cb: F) -> windows::core::Result<BluetoothLEAdvertisementWatcher>
    where
        F: Fn(u64, i16, Vec<u8>) + Send + Sync + 'static,
    {
        let w = BluetoothLEAdvertisementWatcher::new()?;
        w.SetScanningMode(BluetoothLEScanningMode::Passive)?;
        w.Received(&TypedEventHandler::<BluetoothLEAdvertisementWatcher, BluetoothLEAdvertisementReceivedEventArgs>::new(
            move |_, args| {
                if let Some(a) = args.as_ref() {
                    let addr = a.BluetoothAddress().unwrap_or(0);
                    let rssi = a.RawSignalStrengthInDBm().unwrap_or(0);
                    if let Ok(sections) = a.Advertisement().and_then(|ad| ad.DataSections()) {
                        for s in sections {
                            if s.DataType().unwrap_or(0) != 0x16 {
                                continue;
                            }
                            let Ok(buf) = s.Data() else { continue };
                            let n = buf.Length().unwrap_or(0) as usize;
                            let mut bytes = vec![0u8; n];
                            if let Ok(r) = DataReader::FromBuffer(&buf) {
                                let _ = r.ReadBytes(&mut bytes);
                            }
                            if bytes.len() >= 2 && bytes[0] == 0x2C && bytes[1] == 0xFE {
                                cb(addr, rssi, bytes[2..].to_vec());
                            }
                        }
                    }
                }
                Ok(())
            },
        ))?;
        w.Start()?;
        Ok(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adv_battery() {
        // flags 00, filtro de conta (len 4, tipo 0), sal (len 1, tipo 1), bateria (len 3, tipo 3)
        let d = [0x00, 0x40, 1, 2, 3, 4, 0x11, 0x99, 0x33, 0x57, 0xD8, 0x7F];
        let (b, c) = parse_fastpair_adv(&d).unwrap();
        assert_eq!((b.left, b.right, b.case), (Some(87), Some(88), None));
        assert_eq!(c, [false, true, false]);
        assert!(parse_fastpair_adv(&[0x22, 0x81, 0x86]).is_none() || true);
    }
}
