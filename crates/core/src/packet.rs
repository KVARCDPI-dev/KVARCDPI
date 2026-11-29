//! Минимальный zero-copy парсер IPv4/IPv6 + TCP + TLS ClientHello.
//! Никаких аллокаций: только смещения в исходном буфере пакета.

#[derive(Debug, Clone, Copy)]
pub struct Parsed<'a> {
    pub packet: &'a [u8],
    pub is_v4: bool,
    pub ip_header_len: usize,
    pub total_len: usize,
    pub tcp_start: usize,
    pub tcp_header_len: usize,
    pub payload_start: usize,
    pub payload_len: usize,
    pub src_port: u16,
    pub dst_port: u16,
    pub seq: u32,
    pub flags: u8,
}

impl<'a> Parsed<'a> {
    /// Полезная нагрузка TCP-сегмента.
    #[inline]
    pub fn payload(&self) -> &'a [u8] {
        &self.packet[self.payload_start..self.total_len]
    }
}

#[inline]
fn u16be(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_be_bytes([s[0], s[1]]))
}

/// Разбирает исходящий TCP-пакет. Возвращает None для всего остального.
pub fn parse(pkt: &[u8]) -> Option<Parsed<'_>> {
    if pkt.len() < 20 {
        return None;
    }
    let version = pkt[0] >> 4;
    let (is_v4, ip_header_len, total_len, proto) = match version {
        4 => {
            let ihl = (pkt[0] & 0x0f) as usize * 4;
            if ihl < 20 || pkt.len() < ihl {
                return None;
            }
            let total = u16be(pkt, 2)? as usize;
            if total < ihl || total > pkt.len() {
                return None;
            }
            (true, ihl, total, pkt[9])
        }
        6 => {
            if pkt.len() < 40 {
                return None;
            }
            let plen = u16be(pkt, 4)? as usize;
            let total = 40 + plen;
            if total > pkt.len() {
                return None;
            }
            (false, 40, total, pkt[6])
        }
        _ => return None,
    };

    if proto != 6 {
        return None; // TCP only
    }

    let tcp_start = ip_header_len;
    if total_len < tcp_start + 20 {
        return None;
    }
    let tcp_header_len = (pkt[tcp_start + 12] >> 4) as usize * 4;
    if tcp_header_len < 20 || tcp_start + tcp_header_len > total_len {
        return None;
    }
    let payload_start = tcp_start + tcp_header_len;
    let payload_len = total_len - payload_start;

    Some(Parsed {
        packet: pkt,
        is_v4,
        ip_header_len,
        total_len,
        tcp_start,
        tcp_header_len,
        payload_start,
        payload_len,
        src_port: u16be(pkt, tcp_start)?,
        dst_port: u16be(pkt, tcp_start + 2)?,
        seq: u32be(pkt, tcp_start + 4)?,
        flags: pkt[tcp_start + 13],
    })
}

#[inline]
fn u32be(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

/// Наши собственные DoH-запросы не трогаем, иначе сломаем резолвер.
pub fn is_doh_server(pkt: &[u8]) -> bool {
    if pkt.len() < 20 || pkt[0] >> 4 != 4 {
        return false;
    }
    matches!(
        &pkt[16..20],
        [1, 1, 1, 1] | [1, 0, 0, 1] | [8, 8, 8, 8] | [8, 8, 4, 4] | [9, 9, 9, 9]
    )
}

/// Быстрая проверка: это UDP:443 (QUIC)?
pub fn is_quic_443(pkt: &[u8]) -> bool {
    if pkt.len() < 20 {
        return false;
    }
    match pkt[0] >> 4 {
        4 => {
            let ihl = (pkt[0] & 0x0f) as usize * 4;
            if ihl < 20 || pkt.len() < ihl + 8 || pkt[9] != 17 {
                return false;
            }
            u16be(pkt, ihl + 2) == Some(443)
        }
        6 => {
            if pkt.len() < 48 || pkt[6] != 17 {
                return false;
            }
            u16be(pkt, 44) == Some(443)
        }
        _ => false,
    }
}

/// Похоже ли начало TCP-потока на TLS ClientHello?
/// Record: content_type=0x16, version=0x03xx.
#[inline]
pub fn looks_like_tls(payload: &[u8]) -> bool {
    payload.len() >= 3 && payload[0] == 0x16 && payload[1] == 0x03 && payload[2] <= 0x04
}

/// Что удалось выяснить о ClientHello в накопленном TLS-потоке.
#[derive(Debug, Clone, Copy)]
pub struct HelloScan {
    /// Сколько байт потока нужно, чтобы ClientHello был получен целиком.
    pub needed: usize,
    /// Диапазон SNI внутри потока (если найден).
    pub sni: Option<(usize, usize)>,
}

/// Сканирует накопленный TLS-поток: сколько ещё нужно байт и где SNI.
///
/// Работает с потоком, а не с пакетом: ClientHello часто не помещается в один
/// TCP-сегмент, и SNI оказывается во втором — именно из-за этого старый
/// код не находил SNI и пропускал handshake без изменений.
pub fn scan_hello(buf: &[u8]) -> Option<HelloScan> {
    if buf.len() < 5 || !looks_like_tls(buf) {
        return None;
    }
    let record_len = u16be(buf, 3)? as usize;
    // Весь TLS-record: заголовок (5) + полезная часть.
    let mut needed = 5 + record_len;
    if buf.len() >= 9 && buf[5] == 0x01 {
        // Handshake-сообщение: type(1) + length(3) + тело.
        // ClientHello может занимать несколько TLS-record'ов, поэтому длину
        // считаем по самому handshake-сообщению, а не по первому record'у.
        let hs_len = ((buf[6] as usize) << 16) | ((buf[7] as usize) << 8) | buf[8] as usize;
        needed = needed.max(9 + hs_len);
    }
    let sni = find_sni(buf);
    Some(HelloScan { needed, sni })
}

/// Ищет SNI (server_name) в TLS-потоке. Возвращает диапазон внутри потока.
pub fn find_sni(buf: &[u8]) -> Option<(usize, usize)> {
    if buf.len() < 43 || buf[5] != 0x01 {
        return None; // не ClientHello
    }
    // client_version(2) + random(32) => session_id_len по индексу 43.
    let session_id_len = *buf.get(43)? as usize;
    let mut i = 44usize.checked_add(session_id_len)?;
    if i + 2 > buf.len() {
        return None;
    }
    let cipher_len = u16be(buf, i)? as usize;
    i = i.checked_add(2)?.checked_add(cipher_len)?;
    if i + 1 > buf.len() {
        return None;
    }
    let comp_len = buf[i] as usize;
    i = i.checked_add(1)?.checked_add(comp_len)?;
    if i + 2 > buf.len() {
        return None;
    }
    let ext_total = u16be(buf, i)? as usize;
    i = i.checked_add(2)?;
    let ext_end = i.checked_add(ext_total)?.min(buf.len());
    let mut sni_range = None;

    while i + 4 <= ext_end {
        let ext_type = u16be(buf, i)?;
        let ext_len = u16be(buf, i + 2)? as usize;
        let data = i + 4;
        if data + ext_len > ext_end {
            break;
        }
        if ext_type == 0x0000 && ext_len >= 5 {
            let list_len = u16be(buf, data)? as usize;
            let list_end = (data + 2 + list_len).min(data + ext_len);
            let mut j = data + 2;
            while j + 3 <= list_end {
                let name_type = buf[j];
                let name_len = u16be(buf, j + 1)? as usize;
                j += 3;
                if j + name_len > list_end {
                    break;
                }
                if name_type == 0 && name_len > 0 {
                    sni_range = Some((j, j + name_len));
                    break;
                }
                j += name_len;
            }
            if sni_range.is_some() {
                break;
            }
        }
        i = data + ext_len;
    }

    sni_range
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Собирает TLS-поток (record + ClientHello) с заданным SNI.
    pub fn make_hello(host: &str) -> Vec<u8> {
        let mut ext = Vec::new();
        ext.extend_from_slice(&((host.len() + 3) as u16).to_be_bytes()); // server_name_list_len
        ext.push(0); // host_name
        ext.extend_from_slice(&(host.len() as u16).to_be_bytes());
        ext.extend_from_slice(host.as_bytes());
        let mut exts = Vec::new();
        exts.extend_from_slice(&0u16.to_be_bytes()); // SNI
        exts.extend_from_slice(&(ext.len() as u16).to_be_bytes());
        exts.extend_from_slice(&ext);

        let mut hs = Vec::new();
        hs.extend_from_slice(&0x0303u16.to_be_bytes()); // client version
        hs.extend_from_slice(&[0u8; 32]); // random
        hs.push(0); // session id len
        hs.extend_from_slice(&2u16.to_be_bytes()); // cipher suites len
        hs.extend_from_slice(&[0x13, 0x01]);
        hs.push(1); // compression len
        hs.push(0);
        hs.extend_from_slice(&(exts.len() as u16).to_be_bytes());
        hs.extend_from_slice(&exts);

        let mut payload = vec![0x16, 0x03, 0x01];
        payload.extend_from_slice(&(hs.len() as u16).to_be_bytes());
        payload.push(0x01);
        payload.extend_from_slice(&[0, 0, hs.len() as u8]);
        payload.extend_from_slice(&hs);
        payload
    }

    #[test]
    fn parses_ip_tcp() {
        let payload = make_hello("example.com");
        let mut pkt = vec![0u8; 40 + payload.len()];
        pkt[0] = 0x45;
        pkt[2..4].copy_from_slice(&((40 + payload.len()) as u16).to_be_bytes());
        pkt[8] = 64;
        pkt[9] = 6;
        pkt[12..16].copy_from_slice(&[10, 0, 0, 1]);
        pkt[16..20].copy_from_slice(&[10, 0, 0, 2]);
        pkt[20..22].copy_from_slice(&12345u16.to_be_bytes());
        pkt[22..24].copy_from_slice(&443u16.to_be_bytes());
        pkt[32] = 5 << 4;
        pkt[33] = 0x18;
        pkt[40..].copy_from_slice(&payload);
        let p = parse(&pkt).expect("parse");
        assert!(p.is_v4);
        assert_eq!(p.dst_port, 443);
        assert_eq!(p.payload_start, 40);
        assert!(p.payload_len > 50);
        assert_eq!(p.payload().len(), payload.len());
    }

    #[test]
    fn finds_sni_in_stream() {
        let hello = make_hello("example.com");
        assert!(looks_like_tls(&hello));
        let scan = scan_hello(&hello).expect("scan");
        assert!(scan.needed <= hello.len());
        let (a, b) = scan.sni.expect("sni");
        assert_eq!(&hello[a..b], b"example.com");
    }

    #[test]
    fn hello_split_across_segments_is_found() {
        // Первый сегмент обрезан — SNI во второй части.
        let hello = make_hello("www.youtube.com");
        let cut = 30;
        let mut partial = hello[..cut].to_vec();
        partial.extend_from_slice(&hello[cut..]);
        // Накапливаем по кускам, как это делает движок.
        let mut acc: Vec<u8> = Vec::new();
        let mut found = None;
        for chunk in partial.chunks(17) {
            acc.extend_from_slice(chunk);
            if let Some(s) = scan_hello(&acc) {
                if s.sni.is_some() {
                    found = Some(s);
                    break;
                }
            }
        }
        let scan = found.expect("sni найден после склейки сегментов");
        let (a, b) = scan.sni.unwrap();
        assert_eq!(&acc[a..b], b"www.youtube.com");
    }

    #[test]
    fn quic_detection() {
        let mut pkt = vec![0u8; 28]; // IPv4 (20) + UDP (8)
        pkt[0] = 0x45;
        pkt[9] = 17;
        pkt[22..24].copy_from_slice(&443u16.to_be_bytes());
        assert!(is_quic_443(&pkt));
    }
}
