//! Накопление TLS-потока по TCP-сегментам и нарезка ClientHello.
//!
//! Для стратегий, работающих с TLS ClientHello, сегменты потока сначала
//! накапливаются: SNI может находиться за границей первого TCP-сегмента.
//!
//! Накопление учитывает особенности реального TCP:
//! - сегмент может прийти повторно (ретрансмит) — такие данные не дублируются;
//! - сегмент может прийти с перекрытием уже накопленного — лишний хвост обрезается;
//! - сегменты могут прийти не по порядку — они складываются в «запас» и
//!   дособираются, когда появится недостающий кусок.

use crate::config::{Config, Strategy};
use crate::packet::{looks_like_tls, scan_hello, HelloScan};

/// Больше этого объёма не накапливаем — считаем поток «не-TLS» и шлём как есть.
pub const MAX_HELLO: usize = 16 * 1024;

/// Накопитель TCP-потока: шапки первого сегмента + собранная полезная нагрузка.
#[derive(Debug, Clone)]
pub struct HelloAccum {
    /// IP- и TCP-заголовки первого сегмента (без полезной нагрузки).
    pub headers: Vec<u8>,
    pub ip_header_len: usize,
    pub is_v6: bool,
    pub payload: Vec<u8>,
    pub seq_base: u32,
    pub ip_id: u16,
    pub scan: Option<HelloScan>,
    /// Отрезки, пришедшие не по порядку: (seq, данные).
    stash: Vec<(u32, Vec<u8>)>,
}

/// Сравнение seq как 32-битного счётчика (переполнение не должно ломать порядок).
#[inline]
fn seq_lt(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) < 0
}

#[inline]
fn seq_le(a: u32, b: u32) -> bool {
    !seq_lt(b, a)
}

impl HelloAccum {
    pub fn new(headers: &[u8], ip_header_len: usize, is_v6: bool, seq: u32, ip_id: u16) -> Self {
        Self {
            headers: headers.to_vec(),
            ip_header_len,
            is_v6,
            payload: Vec::new(),
            seq_base: seq,
            ip_id,
            scan: None,
            stash: Vec::new(),
        }
    }

    /// Seq, на котором заканчивается уже накопленный поток.
    #[inline]
    pub fn end_seq(&self) -> u32 {
        self.seq_base.wrapping_add(self.payload.len() as u32)
    }

    /// Добавляет очередной сегмент. Возвращает true, когда ClientHello собран
    /// целиком (или поток признан «не-TLS») и пора отправлять.
    pub fn push(&mut self, payload: &[u8], seq: u32) -> bool {
        if payload.is_empty() {
            return false;
        }
        // seq_base задаётся в new() и не должен меняться: иначе первый же
        // сегмент, пришедший не по порядку, сдвинет начало потока и
        // настоящий первый сегмент будет потерян.
        let have_end = self.end_seq();

        // Перекрытие: отбрасываем уже накопленное начало, берём только хвост.
        let chunk: &[u8] = if seq_lt(seq, have_end) {
            let skip = have_end.wrapping_sub(seq) as usize;
            if skip >= payload.len() {
                return self.check_complete();
            }
            &payload[skip..]
        } else if seq_lt(have_end, seq) {
            // Пришёл не по порядку — ждём недостающий кусок.
            self.stash.push((seq, payload.to_vec()));
            return false;
        } else {
            payload
        };

        self.payload.extend_from_slice(chunk);
        self.drain_stash();

        if self.payload.len() > MAX_HELLO {
            return true;
        }
        self.check_complete()
    }

    /// Дособирает отложенные не по порядку куски.
    fn drain_stash(&mut self) {
        loop {
            let have_end = self.end_seq();
            let mut used: Option<usize> = None;
            for (i, (seq, data)) in self.stash.iter().enumerate() {
                if *seq == have_end {
                    used = Some(i);
                    break;
                }
                // Уже покрыто накопленным (включая точное совпадение) — не нужен.
                if seq_le(seq.wrapping_add(data.len() as u32), have_end) {
                    used = Some(i);
                    break;
                }
            }
            let Some(i) = used else { return };
            let (seq, data) = self.stash.remove(i);
            let have_end = self.end_seq();
            if seq_lt(seq, have_end) {
                let skip = have_end.wrapping_sub(seq) as usize;
                if skip < data.len() {
                    self.payload.extend_from_slice(&data[skip..]);
                }
            } else {
                self.payload.extend_from_slice(&data);
            }
            if self.payload.len() > MAX_HELLO {
                return;
            }
        }
    }

    /// Пересчитывает скан и проверяет, собрали ли мы ClientHello целиком.
    fn check_complete(&mut self) -> bool {
        if self.scan.is_none() || self.scan.map(|s| s.sni.is_none()).unwrap_or(false) {
            self.scan = scan_hello(&self.payload);
        }
        let Some(scan) = self.scan else {
            // Не похоже на TLS — отдаём как есть.
            return true;
        };
        self.payload.len() >= scan.needed
    }

    /// Готово ли накопление (нужно ли отправлять собранный поток).
    pub fn is_complete(&self) -> bool {
        match self.scan {
            Some(s) => self.payload.len() >= s.needed,
            None => !self.payload.is_empty(),
        }
    }

    /// Подставной сегмент: копия «головы» ClientHello со случайным SNI и
    /// намеренно битой контрольной суммой TCP.
    ///
    /// Сервер такой пакет молча отбросит (плохая сумма — сегмент не попадёт
    /// в приложение), а DPI, который суммы не проверяет, примет его за
    /// настоящий ClientHello: имя в нём случайное, домен он не увидит.
    pub fn fake_head(&self, cfg: &Config) -> Option<Vec<u8>> {
        let sni = self.scan.and_then(|s| s.sni)?;
        let ranges = split_ranges(self.payload.len(), Some(sni), cfg);
        let (start, end) = *ranges.last()?; // «голова» потока
        if end <= start {
            return None;
        }
        let mut seg = build_segment(
            self.ip_header_len,
            &self.headers,
            self.is_v6,
            &self.payload[start..end],
            self.seq_base.wrapping_add(start as u32),
            self.ip_id,
        );

        // Заменяем SNI случайными буквами той же длины.
        let s = sni.0.max(start) - start;
        let e = sni.1.min(end) - start;
        if e > s {
            let base = self.headers.len();
            let mut state = self.seq_base ^ (sni.0 as u32) ^ 0x9E37_79B9;
            for i in s..e {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let letter = b"abcdefghijklmnopqrstuvwxyz"[(state as usize) % 26];
                seg[base + i] = letter;
            }
        }

        // Битая контрольная сумма TCP: сервер отбросит пакет молча,
        // не ответит и не пришлёт RST.
        let tcp = self.ip_header_len;
        if tcp + 18 <= seg.len() {
            seg[tcp + 16] ^= 0xFF;
            seg[tcp + 17] ^= 0xFF;
        }
        Some(seg)
    }

    /// Режет поток на сегменты по стратегии конфига.
    pub fn segments(&self, cfg: &Config) -> Vec<Vec<u8>> {
        if self.payload.is_empty() {
            return Vec::new();
        }
        let sni = self.scan.and_then(|s| s.sni);
        let ranges = split_ranges(self.payload.len(), sni, cfg);
        let mut out = Vec::with_capacity(ranges.len());
        for (i, (start, end)) in ranges.iter().enumerate() {
            let seq = self.seq_base.wrapping_add(*start as u32);
            // Свой IP ID: если оставить исходный, сегмент столкнётся по ID
            // с настоящими пакетами клиента, и часть DPI перепутает поток.
            let ip_id = random_ip_id(self.seq_base, self.ip_id, i as u32);
            out.push(build_segment(
                self.ip_header_len,
                &self.headers,
                self.is_v6,
                &self.payload[*start..*end],
                seq,
                ip_id,
            ));
        }
        out
    }
}

/// Свой IP ID для вставленного сегмента: не должен совпадать с ID пакетов,
/// которые клиент отправит следом.
pub fn random_ip_id(seq: u32, seed: u16, idx: u32) -> u16 {
    let mut state = seq ^ ((seed as u32) << 16) ^ idx.wrapping_mul(0x9E37_79B9);
    state ^= state << 13;
    state ^= state >> 17;
    state ^= state << 5;
    (state as u16) ^ 0x8000
}

/// Границы сегментов в накопленном потоке. Порядок — порядок отправки.
///
/// SNI разрезается пополам, а сегменты отправляются задом наперёд: DPI не видит
/// имя целиком ни в одном отдельном пакете.
pub fn split_ranges(
    len: usize,
    sni: Option<(usize, usize)>,
    cfg: &Config,
) -> Vec<(usize, usize)> {
    if len == 0 {
        return Vec::new();
    }
    let mut bounds: Vec<usize> = Vec::new();
    match cfg.strategy {
        Strategy::Off => {
            bounds.extend_from_slice(&[0, len]);
        }
        Strategy::Frag => {
            let chunk = cfg.frag_size.clamp(4, 512);
            let mut off = 0usize;
            while off < len {
                bounds.push(off);
                off = (off + chunk).min(len);
            }
            bounds.push(len);
            // Граница обязана попасть внутрь SNI, иначе смысла нет.
            if let Some((s, e)) = sni {
                if e > s + 1 && !bounds.iter().any(|b| *b > s && *b < e) {
                    bounds.push(s + (e - s) / 2);
                    bounds.sort_unstable();
                }
            }
        }
        Strategy::Split2 => {
            let mid = match sni {
                Some((s, e)) if e > s + 1 => s + (e - s) / 2,
                _ => len / 2,
            };
            bounds.extend_from_slice(&[0, mid, len]);
        }
    }
    bounds.retain(|b| *b <= len);
    bounds.sort_unstable();
    bounds.dedup();

    let mut ranges: Vec<(usize, usize)> = bounds
        .windows(2)
        .map(|w| (w[0], w[1]))
        .filter(|(a, b)| b > a)
        .collect();
    ranges.reverse(); // отправляем с хвоста
    ranges
}

/// Собирает TCP-сегмент из шаблонных заголовков и куска полезной нагрузки.
pub fn build_segment(
    ip_header_len: usize,
    headers: &[u8],
    is_v6: bool,
    chunk: &[u8],
    seq: u32,
    ip_id: u16,
) -> Vec<u8> {
    let total = headers.len() + chunk.len();
    let mut out = vec![0u8; total];
    out[..headers.len()].copy_from_slice(headers);
    if is_v6 {
        let plen = (total - 40) as u16;
        out[4..6].copy_from_slice(&plen.to_be_bytes());
    } else {
        out[2..4].copy_from_slice(&(total as u16).to_be_bytes());
        out[4..6].copy_from_slice(&ip_id.to_be_bytes());
    }
    let tcp = ip_header_len;
    out[tcp + 4..tcp + 8].copy_from_slice(&seq.to_be_bytes());
    // Контрольную сумму TCP пересчитает WinDivertHelperCalcChecksums.
    out[tcp + 16..tcp + 18].copy_from_slice(&[0, 0]);
    out[headers.len()..].copy_from_slice(chunk);
    out
}

/// Похоже ли начало потока на TLS (иначе резать нечего).
#[inline]
pub fn starts_with_tls(payload: &[u8]) -> bool {
    looks_like_tls(payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn cfg(strategy: Strategy, frag_size: usize) -> Config {
        Config {
            strategy,
            frag_size,
            ..Config::default()
        }
    }

    fn headers40() -> Vec<u8> {
        let mut headers = vec![0u8; 40];
        headers[0] = 0x45;
        headers[2..4].copy_from_slice(&(40u16).to_be_bytes());
        headers[9] = 6;
        headers[32] = 5 << 4;
        headers
    }

    #[test]
    fn split2_breaks_sni_in_half() {
        let len = 200;
        let sni = Some((100, 110));
        let ranges = split_ranges(len, sni, &cfg(Strategy::Split2, 16));
        assert_eq!(ranges.len(), 2);
        // Первым уходит хвост — там вторая половина SNI.
        assert_eq!(ranges[0].0, 105);
        assert_eq!(ranges[1], (0, 105));
    }

    #[test]
    fn frag_always_breaks_inside_sni() {
        let len = 300;
        // SNI попадает ровно на границу чанка — добавляем ещё разрез.
        let sni = Some((64, 80));
        let ranges = split_ranges(len, sni, &cfg(Strategy::Frag, 16));
        let mut boundaries: Vec<usize> = ranges.iter().map(|(a, _)| *a).collect();
        boundaries.extend(ranges.iter().map(|(_, b)| *b));
        assert!(boundaries.iter().any(|b| *b > 64 && *b < 80));
        // Все сегменты — куски исходного потока, без потерь.
        let mut covered = 0usize;
        for (a, b) in &ranges {
            assert!(b > a);
            covered += b - a;
        }
        assert_eq!(covered, len);
    }

    #[test]
    fn segments_cover_payload_and_keep_seq() {
        let payload: Vec<u8> = (0..100u16).map(|x| x as u8).collect();
        let headers = headers40();
        let mut acc = HelloAccum::new(&headers, 20, false, 1000, 7);
        acc.payload = payload.clone();
        let segs = acc.segments(&cfg(Strategy::Split2, 16));
        assert_eq!(segs.len(), 2);
        let mut seqs: Vec<u32> = segs
            .iter()
            .map(|s| u32::from_be_bytes([s[24], s[25], s[26], s[27]]))
            .collect();
        seqs.sort_unstable();
        assert_eq!(seqs[0], 1000);
        let total: usize = segs.iter().map(|s| s.len() - 40).sum();
        assert_eq!(total, payload.len());
    }

    /// Ретрансмит первого сегмента не должен удваивать данные в накопителе.
    #[test]
    fn retransmit_is_not_duplicated() {
        let hello = crate::packet::tests::make_hello("www.youtube.com");
        let cut = hello.len() / 2;
        let mut acc = HelloAccum::new(&headers40(), 20, false, 5000, 3);
        assert!(!acc.push(&hello[..cut], 5000));
        // Тот же сегмент приходит ещё раз.
        assert!(!acc.push(&hello[..cut], 5000));
        assert_eq!(acc.payload.len(), cut);
        // И хвост.
        let done = acc.push(&hello[cut..], 5000 + cut as u32);
        assert_eq!(acc.payload, hello);
        assert!(done);
    }

    /// Сегмент, пришедший не по порядку, дособирается позже.
    #[test]
    fn out_of_order_is_assembled() {
        let hello = crate::packet::tests::make_hello("example.com");
        let cut = 60;
        let mut acc = HelloAccum::new(&headers40(), 20, false, 700, 1);
        // Сначала приходит хвост.
        assert!(!acc.push(&hello[cut..], 700 + cut as u32));
        assert_eq!(acc.payload.len(), 0);
        // Потом начало — и поток собирается целиком.
        let done = acc.push(&hello[..cut], 700);
        assert_eq!(acc.payload, hello);
        assert!(done);
    }

    /// Перекрытие: второй сегмент начинается раньше конца первого.
    #[test]
    fn overlap_is_trimmed() {
        let hello = crate::packet::tests::make_hello("example.com");
        let first_end = 40;
        let mut acc = HelloAccum::new(&headers40(), 20, false, 100, 1);
        assert!(!acc.push(&hello[..first_end], 100));
        // Перекрытие на 20 байт: 20..60.
        acc.push(&hello[20..60], 100 + 20);
        assert_eq!(acc.payload, hello[..60]);
    }
}
