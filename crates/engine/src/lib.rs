//! WinDivert-бэкенд: перехват DNS, склейка TLS-потока и нарезка ClientHello.
//!
//! Как это работает:
//! 1. DNS-запросы перехватываются и отвечаются через DoH (1.1.1.1 по HTTPS),
//!    потому что обычный DNS у провайдера отдаёт NXDOMAIN на заблокированные
//!    домены. Есть резерв: обычный UDP-сервер, затем исходный запрос.
//! 2. Исходящие TCP-сегменты на 443 склеиваются в поток, пока не собран
//!    целиком ClientHello. SNI внутри ClientHello разрезается пополам,
//!    сегменты отправляются задом наперёд — DPI не видит имя целиком.
//! 3. QUIC (UDP/443) отбрасывается, чтобы браузер сразу ушёл на TCP.

use std::{
    ffi::{c_void, CString},
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{channel, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use kvarcdpi_core::{
    config::{Config, Strategy},
    dns::parse_query,
    flow::HelloAccum,
    packet::{is_doh_server, is_quic_443, looks_like_tls, parse, Parsed},
};
use windivert_sys::{
    address::WINDIVERT_ADDRESS, ChecksumFlags, WinDivertClose, WinDivertFlags,
    WinDivertHelperCalcChecksums, WinDivertLayer, WinDivertOpen, WinDivertParam, WinDivertRecv,
    WinDivertSend, WinDivertSetParam, WinDivertShutdown, WinDivertShutdownMode,
};

mod dns_resolver;
mod flow;
mod log;
mod selftest;

pub use log::set_enabled as set_debug;
pub use selftest::{run_selftest, run_url_check, TestReport, UrlCheckReport};

const MAX_PACKET: usize = 65535;
const DNS_WORKERS: usize = 4;
const FLOW_CAP: usize = 20000;
/// Сколько ждём добора ClientHello, прежде чем отправить поток как есть.
const FLOW_MAX_AGE: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub packets: u64,
    pub modified: u64,
    pub dropped: u64,
    pub errors: u64,
    pub dns_ok: u64,
    pub dns_cached: u64,
    pub dns_fallback: u64,
    pub dns_fail: u64,
    pub quic_dropped: u64,
    pub flows: u64,
    pub retransmits: u64,
}

/// Обёртка над хендлом WinDivert: потокобезопасная отправка.
pub struct DivertHandle {
    raw: *mut c_void,
    lock: Mutex<()>,
}

unsafe impl Send for DivertHandle {}
unsafe impl Sync for DivertHandle {}

impl DivertHandle {
    fn new(raw: *mut c_void) -> Self {
        Self {
            raw,
            lock: Mutex::new(()),
        }
    }

    pub fn send(&self, pkt: &[u8], addr: &WINDIVERT_ADDRESS) -> bool {
        let _guard = match self.lock.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        unsafe {
            WinDivertSend(
                self.raw,
                pkt.as_ptr() as *const c_void,
                pkt.len() as u32,
                ptr::null_mut(),
                addr,
            ) != 0
        }
    }

    /// Отправка с пересчётом контрольных сумм (мы меняли длину/seq).
    pub fn send_modified(&self, pkt: &mut [u8], addr: &mut WINDIVERT_ADDRESS) -> bool {
        unsafe {
            WinDivertHelperCalcChecksums(
                pkt.as_mut_ptr() as *mut c_void,
                pkt.len() as u32,
                addr,
                ChecksumFlags::new(),
            );
        }
        self.send(pkt, addr)
    }
}

const HOSTS_BEGIN: &str = "# >>> KVARCDPI: OFF >>>";
const HOSTS_END: &str = "# <<< KVARCDPI: OFF <<<";
const OLD_HOSTS_BEGIN: &str = "# >>> dpi-bypass: OFF >>>";
const OLD_HOSTS_END: &str = "# <<< dpi-bypass: OFF <<<";

/// Удаляет только симметричный блок, созданный прежними версиями программы.
/// При неполных маркерах исходный hosts-файл остаётся нетронутым.
fn strip_marked_block(text: &str, begin: &str, end: &str) -> Option<String> {
    let mut remaining = text;
    let mut cleaned = String::with_capacity(text.len());
    let mut changed = false;
    while let Some(pos) = remaining.find(begin) {
        let after_begin = pos + begin.len();
        let end_rel = remaining[after_begin..].find(end)?;
        let full_end = after_begin + end_rel + end.len();
        cleaned.push_str(&remaining[..pos]);
        remaining = &remaining[full_end..];
        if let Some(rest) = remaining.strip_prefix("\x0d\x0a") {
            remaining = rest;
        } else if let Some(rest) = remaining.strip_prefix("\x0a") {
            remaining = rest;
        }
        changed = true;
    }
    if changed {
        cleaned.push_str(remaining);
        Some(cleaned)
    } else {
        None
    }
}

fn remove_legacy_hosts_block() {
    let path = r"C:\Windows\System32\drivers\etc\hosts";
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let mut cleaned = text.clone();
    let mut changed = false;
    for (begin, end) in [
        (HOSTS_BEGIN, HOSTS_END),
        (OLD_HOSTS_BEGIN, OLD_HOSTS_END),
    ] {
        if let Some(next) = strip_marked_block(&cleaned, begin, end) {
            cleaned = next;
            changed = true;
        }
    }
    if changed {
        let _ = std::fs::write(path, cleaned);
    }
}
/// Рвём соединения, которые были установлены, пока движок был включён.
/// Иначе браузер продолжает пользоваться уже открытыми TCP-потоками, и
/// выключение никак не проявляется — создаёт ощущение, что движок не выключается.
fn reset_bypassed_connections(handle: &DivertHandle, flows: &Arc<Mutex<flow::Table>>) {
    let entries = match flows.lock() {
        Ok(mut table) => table.take_all(),
        Err(poisoned) => poisoned.into_inner().take_all(),
    };
    log::log(&format!("shutdown: reset flows={}", entries.len()));
    let mut sent = 0usize;
    for entry in entries {
        // Рст серверу и клиенту: оба конца должны закрыть соединение.
        for inbound in [false, true] {
            if let Some((mut pkt, mut addr)) = build_rst(&entry, inbound) {
                if handle.send_modified(&mut pkt, &mut addr) {
                    sent += 1;
                }
            }
        }
    }
    log::log(&format!("shutdown: RST sent={}", sent));
}

/// Собирает TCP RST из заголовков первого сегмента ClientHello.
fn build_rst(entry: &flow::Entry, inbound: bool) -> Option<(Vec<u8>, WINDIVERT_ADDRESS)> {
    let mut pkt = entry.acc.headers.clone();
    let ip_hlen = entry.acc.ip_header_len;
    let is_v6 = entry.acc.is_v6;
    let need = ip_hlen + 20;
    if pkt.len() < need {
        return None;
    }

    let tcp = ip_hlen;
    if inbound {
        if is_v6 {
            for i in 0..16 {
                pkt.swap(8 + i, 24 + i);
            }
        } else {
            for i in 0..4 {
                pkt.swap(12 + i, 16 + i);
            }
        }
        pkt.swap(tcp, tcp + 2);
        pkt.swap(tcp + 1, tcp + 3);
    }

    // Seq: исходящему RST — следующий байт клиентского потока, входящему —
    //Acknowledgment из исходного ClientHello (номер следующего байта сервера).
    let seq = if inbound {
        u32::from_be_bytes([pkt[tcp + 8], pkt[tcp + 9], pkt[tcp + 10], pkt[tcp + 11]])
    } else {
        entry.acc.end_seq()
    };
    pkt[tcp + 4..tcp + 8].copy_from_slice(&seq.to_be_bytes());
    pkt[tcp + 13] = 0x14; // RST | ACK

    let total = pkt.len();
    if is_v6 {
        pkt[4..6].copy_from_slice(&((total - 40) as u16).to_be_bytes());
        pkt[7] = 64;
    } else {
        pkt[2..4].copy_from_slice(&(total as u16).to_be_bytes());
        pkt[8] = 64;
    }

    let mut addr = entry.addr;
    addr.set_outbound(!inbound);
    addr.set_impostor(true);
    Some((pkt, addr))
}

/// Проверка прав администратора: WinDivert без них не откроется.
pub fn is_admin() -> bool {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut size = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elevation as *mut _ as *mut std::ffi::c_void,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

/// Пакет, который нужно отправить позже (с задержкой между сегментами).
struct Pending {
    at: Instant,
    pkt: Vec<u8>,
    addr: WINDIVERT_ADDRESS,
}

/// Отправляет сегменты, при необходимости с паузой между ними.
///
/// Дополнительная пауза — экспериментальная настройка: она может изменить
/// поведение некоторых простых анализаторов, но не мешает полноценной сборке TCP.
fn send_segments(
    handle: &Arc<DivertHandle>,
    pending: &Arc<Mutex<Vec<Pending>>>,
    segs: Vec<Vec<u8>>,
    addr: &WINDIVERT_ADDRESS,
    delay_ms: u64,
    stats: &Arc<Mutex<Stats>>,
) {
    if segs.is_empty() {
        return;
    }
    if delay_ms == 0 {
        let mut addr = *addr;
        for mut seg in segs {
            if handle.send_modified(&mut seg, &mut addr) {
                if let Ok(mut s) = stats.lock() {
                    s.modified += 1;
                }
            }
        }
        return;
    }
    let now = Instant::now();
    let step = Duration::from_millis(delay_ms);
    let mut queue = match pending.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    for (i, seg) in segs.into_iter().enumerate() {
        queue.push(Pending {
            at: now + step * i as u32,
            pkt: seg,
            addr: *addr,
        });
    }
}

/// Возвращает исходные сегменты без изменений (домен не блокируется).
fn replay_raw(handle: &DivertHandle, raw: Vec<(Vec<u8>, WINDIVERT_ADDRESS)>) {
    for (pkt, addr) in raw {
        handle.send(&pkt, &addr);
    }
}

/// Раздаёт отложенные пакеты.
fn flush_pending(
    handle: &Arc<DivertHandle>,
    pending: &Arc<Mutex<Vec<Pending>>>,
    stats: &Arc<Mutex<Stats>>,
    force: bool,
) {
    let now = Instant::now();
    let mut ready: Vec<Pending> = Vec::new();
    {
        let mut queue = match pending.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        let mut rest: Vec<Pending> = Vec::with_capacity(queue.len());
        for p in queue.drain(..) {
            if force || p.at <= now {
                ready.push(p);
            } else {
                rest.push(p);
            }
        }
        *queue = rest;
    }
    ready.sort_by_key(|p| p.at);
    for mut p in ready {
        let mut addr = p.addr;
        if handle.send_modified(&mut p.pkt, &mut addr) {
            if let Ok(mut s) = stats.lock() {
                s.modified += 1;
            }
        }
    }
}

/// Отдельный отправитель нужен, поскольку WinDivertRecvEx блокируется в основном
/// цикле и не может вовремя раздавать отложенные сегменты.
fn pending_loop(
    handle: Arc<DivertHandle>,
    pending: Arc<Mutex<Vec<Pending>>>,
    stats: Arc<Mutex<Stats>>,
    stop: Arc<AtomicBool>,
) {
    while !stop.load(Ordering::Relaxed) {
        flush_pending(&handle, &pending, &stats, false);
        thread::sleep(Duration::from_millis(2));
    }
    // При остановке не оставляем TCP-пакеты в очереди.
    flush_pending(&handle, &pending, &stats, true);
}

pub struct Engine {
    stop: Arc<AtomicBool>,
    handle: Arc<DivertHandle>,
    pending: Arc<Mutex<Vec<Pending>>>,
    threads: Vec<JoinHandle<()>>,
    stats: Arc<Mutex<Stats>>,
    /// Потоки, соединения которых нужно оборвать при выключении.
    flows: Arc<Mutex<flow::Table>>,

    started: Instant,
}

impl Engine {
    pub fn start(cfg: Config) -> Result<Self, String> {
        log::set_enabled(cfg.debug);
        let mut filter = String::from(
            "outbound and !loopback and !impostor and ((tcp.DstPort == 443 and tcp.PayloadLength > 0) or tcp.Syn",
        );
        if cfg.block_quic {
            filter.push_str(" or udp.DstPort == 443");
        }
        if cfg.dns_doh {
            filter.push_str(" or udp.DstPort == 53");
        }
        filter.push(')');
        let filter_c = CString::new(filter.clone()).map_err(|e| e.to_string())?;

        let handle = unsafe {
            let raw = WinDivertOpen(
                filter_c.as_ptr(),
                WinDivertLayer::Network,
                0,
                WinDivertFlags::new(),
            );
            if raw.is_null() || raw as isize == -1 {
                return Err(format!(
                    "WinDivertOpen не удался (код {}). Запустите приложение от имени администратора.",
                    std::io::Error::last_os_error()
                        .raw_os_error()
                        .unwrap_or(0)
                ));
            }

            // Запас по очереди, чтобы под нагрузкой не терять пакеты.
            WinDivertSetParam(raw, WinDivertParam::QueueLength, 8192);
            WinDivertSetParam(raw, WinDivertParam::QueueSize, 32 * 1024 * 1024);
            WinDivertSetParam(raw, WinDivertParam::QueueTime, 2000);

            Arc::new(DivertHandle::new(raw))
        };

        // Сбрасываем отрицательный кэш DNS и удаляем только помеченный остаток hosts старых версий.
        let _ = std::process::Command::new("ipconfig")
            .arg("/flushdns")
            .output();
        remove_legacy_hosts_block();

        let stop = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(Mutex::new(Stats::default()));
        let flows = Arc::new(Mutex::new(flow::Table::new(FLOW_CAP)));
        let pending: Arc<Mutex<Vec<Pending>>> = Arc::new(Mutex::new(Vec::new()));
        let mut threads = Vec::new();
        {
            let stop = Arc::clone(&stop);
            let handle = Arc::clone(&handle);
            let stats = Arc::clone(&stats);
            let pending = Arc::clone(&pending);
            if let Ok(t) = thread::Builder::new()
                .name("dpi-pending-sender".to_string())
                .spawn(move || pending_loop(handle, pending, stats, stop))
            {
                threads.push(t);
            }
        }

        // DNS-перехват: канал запросов + пул воркеров.
        let dns_tx: Option<Sender<dns_resolver::DnsRequest>> = if cfg.dns_doh {
            let (tx, rx) = channel();
            let rx = Arc::new(Mutex::new(rx));
            threads.extend(dns_resolver::spawn(
                Arc::clone(&stop),
                rx,
                Arc::clone(&handle),
                Arc::clone(&stats),
                DNS_WORKERS,
            ));
            Some(tx)
        } else {
            None
        };

        // Основной цикл приёма пакетов.
        {
            let stop = Arc::clone(&stop);
            let handle = Arc::clone(&handle);
            let stats = Arc::clone(&stats);
            let flows = Arc::clone(&flows);
            let pending = Arc::clone(&pending);
            let cfg = cfg.clone();
            if let Ok(t) =
                thread::Builder::new()
                    .name("kvarcdpi-engine".to_string())
                    .spawn(move || unsafe {
                        run_loop(handle, cfg, stop, stats, flows, pending, dns_tx)
                    })
            {
                threads.push(t);
            }
        }

        // Таймер: дописанный не до конца ClientHello не должен подвешивать поток.
        {
            let stop = Arc::clone(&stop);
            let handle = Arc::clone(&handle);
            let stats = Arc::clone(&stats);
            let flows = Arc::clone(&flows);
            let pending = Arc::clone(&pending);
            let cfg = cfg.clone();
            if let Ok(t) = thread::Builder::new()
                .name("dpi-flow-timer".to_string())
                .spawn(move || flow_timer(handle, cfg, stop, stats, flows, pending))
            {
                threads.push(t);
            }
        }

        Ok(Self {
            stop,
            handle,
            pending,
            threads,
            stats,
            flows,
            started: Instant::now(),
        })
    }

    pub fn stats(&self) -> (Stats, u64) {
        let s = self.stats.lock().map(|g| g.clone()).unwrap_or_default();
        (s, self.started.elapsed().as_secs())
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        unsafe {
            let raw = self.handle.raw;
            if !raw.is_null() && raw as isize != -1 {
                // Только прекращаем приём, пока не закончены отправители и flush очереди.
                WinDivertShutdown(raw, WinDivertShutdownMode::Recv);
            }
        }
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
        // Основной цикл мог добавить последний пакет уже после выхода таймера.
        flush_pending(&self.handle, &self.pending, &self.stats, true);
        // Отключение обхода не должно блокировать сайты или менять hosts.
        reset_bypassed_connections(&self.handle, &self.flows);

        unsafe {
            let raw = self.handle.raw;
            if !raw.is_null() && raw as isize != -1 {
                WinDivertShutdown(raw, WinDivertShutdownMode::Send);
                WinDivertClose(raw);
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Таймер: дописываем/отправляем «зависшие» потоки.
fn flow_timer(
    handle: Arc<DivertHandle>,
    cfg: Config,
    stop: Arc<AtomicBool>,
    stats: Arc<Mutex<Stats>>,
    flows: Arc<Mutex<flow::Table>>,
    pending: Arc<Mutex<Vec<Pending>>>,
) {
    while !stop.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(250));
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let stale = {
            let mut t = match flows.lock() {
                Ok(g) => g,
                Err(e) => e.into_inner(),
            };
            t.drain_stale(FLOW_MAX_AGE)
        };
        for entry in stale {
            let segs = entry.acc.segments(&cfg);
            send_segments(
                &handle,
                &pending,
                segs,
                &entry.addr,
                cfg.split_delay_ms,
                &stats,
            );
        }
    }
}

unsafe fn run_loop(
    handle: Arc<DivertHandle>,
    cfg: Config,
    stop: Arc<AtomicBool>,
    stats: Arc<Mutex<Stats>>,
    flows: Arc<Mutex<flow::Table>>,
    pending: Arc<Mutex<Vec<Pending>>>,
    dns_tx: Option<Sender<dns_resolver::DnsRequest>>,
) {
    let mut buf = vec![0u8; MAX_PACKET];
    let mut addr = WINDIVERT_ADDRESS::default();

    // Принимаем по одному пакету: так ни один пакет не теряется из-за
    // разбора батча (важно для второго сегмента ClientHello).
    while !stop.load(Ordering::Relaxed) {
        let mut recv_len = 0u32;
        let ok = WinDivertRecv(
            handle.raw,
            buf.as_mut_ptr() as *mut c_void,
            MAX_PACKET as u32,
            &mut recv_len,
            &mut addr,
        );
        if ok == 0 {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            if let Ok(mut s) = stats.lock() {
                s.errors += 1;
            }
            thread::yield_now();
            continue;
        }
        let plen = (recv_len as usize).min(MAX_PACKET);
        let pkt = &mut buf[..plen];
        handle_packet(
            &handle, &cfg, &flows, &pending, &dns_tx, &stats, pkt, &mut addr,
        );
    }
}

/// Обработка одного перехваченного пакета.
#[allow(clippy::too_many_arguments)]
fn handle_packet(
    handle: &Arc<DivertHandle>,
    cfg: &Config,
    flows: &Arc<Mutex<flow::Table>>,
    pending: &Arc<Mutex<Vec<Pending>>>,
    dns_tx: &Option<Sender<dns_resolver::DnsRequest>>,
    stats: &Arc<Mutex<Stats>>,
    pkt: &mut [u8],
    addr: &mut WINDIVERT_ADDRESS,
) {
    if let Ok(mut s) = stats.lock() {
        s.packets += 1;
    }

    let is_v4 = pkt.len() >= 20 && pkt[0] >> 4 == 4;
    let is_v6 = pkt.len() >= 40 && pkt[0] >> 4 == 6;
    let udp_start = if is_v4 {
        let ihl = (pkt[0] & 0x0f) as usize * 4;
        (ihl >= 20 && pkt.len() >= ihl + 8 && pkt[9] == 17).then_some(ihl)
    } else if is_v6 && pkt[6] == 17 && pkt.len() >= 48 {
        Some(40)
    } else {
        None
    };

    if let Some(udp_start) = udp_start {
        // UDP.
        let dst_port = u16::from_be_bytes([pkt[udp_start + 2], pkt[udp_start + 3]]);
        if dst_port == 53 {
            if let Some(tx) = dns_tx {
                if let Some(req) = parse_dns_request(pkt, *addr) {
                    let _ = tx.send(req);
                    return; // оригинал не выпускаем — ответим самим
                }
            }
        }
        if cfg.block_quic && is_quic_443(pkt) {
            if let Ok(mut s) = stats.lock() {
                s.dropped += 1;
                s.quic_dropped += 1;
            }
            return;
        }
        handle.send(pkt, addr);
        return;
    }

    // TCP.
    let Some(p) = parse(pkt) else {
        handle.send(pkt, addr);
        return;
    };

    // Новое соединение: забываем старый поток с тем же портом.
    if p.flags & 0x02 != 0 && p.flags & 0x10 == 0 {
        let key = flow::key(pkt, &p);
        let mut table = match flows.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        table.reset(&key);
        drop(table);
        handle.send(pkt, addr);
        return;
    }

    if p.dst_port != 443 || p.payload_len == 0 {
        handle.send(pkt, addr);
        return;
    }
    // Наш собственный DoH-трафик не трогаем.
    if is_doh_server(pkt) {
        handle.send(pkt, addr);
        return;
    }
    if cfg.strategy == Strategy::Off {
        handle.send(pkt, addr);
        return;
    }

    let key = flow::key(pkt, &p);
    let mut table = match flows.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    {
        let found = table.get(&key);
        log::log(&format!(
            "LOOKUP sport={} seq={} len={} found={} done={} have={}",
            p.src_port,
            p.seq,
            p.payload_len,
            found.is_some(),
            found.map(|e| e.done).unwrap_or(false),
            found.map(|e| e.acc.payload.len()).unwrap_or(0)
        ));
    }

    if let Some(entry) = table.get_mut(&key) {
        if entry.done {
            // Поток уже нарезан. Ретрансмит — это повтор именно ClientHello:
            // его seq совпадает с началом накопленного hello. Всё остальное
            // (обычные данные TLS) уходит как есть.
            let is_hello_retransmit =
                p.seq == entry.hello_seq && entry.hello_len >= 40 && looks_like_tls(p.payload());
            if is_hello_retransmit {
                if let Ok(mut s) = stats.lock() {
                    s.retransmits += 1;
                }
                log::log(&format!(
                    "RETRANSMIT flow {}:{} -> {}:{} seq={} len={}",
                    p.src_port, key.src, p.dst_port, key.dst, p.seq, p.payload_len
                ));
                let segs = split_payload(pkt, &p, cfg);
                let send_addr = entry.addr;
                drop(table);
                send_segments(handle, pending, segs, &send_addr, cfg.split_delay_ms, stats);
                return;
            }
            drop(table);
            handle.send(pkt, addr);
            return;
        }
        entry.raw.push((pkt.to_vec(), *addr));
        let complete = entry.acc.push(p.payload(), p.seq);
        entry.last_seen = Instant::now();
        if !complete {
            log::log(&format!(
                "APPEND flow {}:{} -> {}:{} seq={} len={} have={} need={:?}",
                p.src_port,
                key.src,
                p.dst_port,
                key.dst,
                p.seq,
                p.payload_len,
                entry.acc.payload.len(),
                entry.acc.scan.map(|s| s.needed)
            ));
            // Ждём остальные сегменты ClientHello.
            drop(table);
            return;
        }
        let sni = entry
            .acc
            .scan
            .and_then(|s| s.sni)
            .map(|(a, b)| entry.acc.payload[a..b].to_vec());
        if sni.as_ref().is_some_and(|s| !cfg.should_split(s)) {
            // Домен не в списке блокируемых (например, CDN видео) —
            // возвращаем исходные пакеты как есть, без нарезки и задержек.
            let raw = std::mem::take(&mut entry.raw);
            entry.done = true;
            drop(table);
            replay_raw(handle, raw);
            return;
        }

        entry.done = true;
        let hello_seq = entry.acc.seq_base;
        let hello_len = entry.acc.payload.len();
        entry.hello_seq = hello_seq;
        entry.hello_len = hello_len;
        let segs = entry.acc.segments(cfg);
        let send_addr = entry.addr;
        let fake = if cfg.fake_hello {
            entry.acc.fake_head(cfg)
        } else {
            None
        };
        drop(table);
        if let Some(fake) = fake {
            // Подставной ClientHello уходит первым и без пересчёта суммы:
            // битая сумма нужна, чтобы сервер отбросил его молча.
            let faddr = send_addr;
            handle.send(&fake, &faddr);
        }
        send_segments(handle, pending, segs, &send_addr, cfg.split_delay_ms, stats);
        return;
    }

    // Новый поток. Резать имеет смысл только TLS.
    if !looks_like_tls(p.payload()) {
        drop(table);
        handle.send(pkt, addr);
        return;
    }

    let ip_id = if p.is_v4 {
        u16::from_be_bytes([pkt[4], pkt[5]])
    } else {
        0
    };
    let mut acc = HelloAccum::new(
        &pkt[..p.payload_start],
        p.ip_header_len,
        !p.is_v4,
        p.seq,
        ip_id,
    );
    let complete = acc.push(p.payload(), p.seq);
    let sni = acc
        .scan
        .and_then(|s| s.sni)
        .map(|(a, b)| acc.payload[a..b].to_vec());
    let bypass = complete && sni.as_ref().is_some_and(|s| !cfg.should_split(s));
    if bypass {
        // SNI не в списке (CDN видео и т.п.) — не трогаем соединение вообще.
        table.insert(
            key,
            flow::Entry {
                acc,
                addr: *addr,
                last_seen: Instant::now(),
                done: true,
                hello_seq: 0,
                hello_len: 0,
                raw: Vec::new(),
            },
        );
        drop(table);
        handle.send(pkt, addr);
        return;
    }
    if complete {
        let segs = acc.segments(cfg);
        let fake = if cfg.fake_hello {
            acc.fake_head(cfg)
        } else {
            None
        };
        log::log(&format!(
            "SPLIT flow {}:{} -> {}:{} payload={} sni={:?} segments={:?} fake={}",
            p.src_port,
            key.src,
            p.dst_port,
            key.dst,
            acc.payload.len(),
            acc.scan.and_then(|s| s.sni),
            segs.iter().map(|s| s.len()).collect::<Vec<_>>(),
            fake.is_some()
        ));
        let hello_seq = acc.seq_base;
        let hello_len = acc.payload.len();
        table.insert(
            key,
            flow::Entry {
                acc,
                addr: *addr,
                last_seen: Instant::now(),
                done: true,
                hello_seq,
                hello_len,
                raw: Vec::new(),
            },
        );
        drop(table);
        if let Some(fake) = fake {
            let faddr = *addr;
            handle.send(&fake, &faddr);
        }
        send_segments(handle, pending, segs, addr, cfg.split_delay_ms, stats);
    } else {
        log::log(&format!(
            "HOLD flow {}:{} -> {}:{} waiting more (have {})",
            p.src_port,
            key.src,
            p.dst_port,
            key.dst,
            acc.payload.len()
        ));
        table.insert(
            key,
            flow::Entry {
                acc,
                addr: *addr,
                last_seen: Instant::now(),
                done: false,
                hello_seq: 0,
                hello_len: 0,
                raw: vec![(pkt.to_vec(), *addr)],
            },
        );
        drop(table);
        // Пакет удерживаем: он уйдёт в составе собранного потока.
    }
}

/// Нарезает одиночный пакет (ретрансмит) по стратегии.
fn split_payload(pkt: &[u8], p: &Parsed, cfg: &Config) -> Vec<Vec<u8>> {
    let ip_id = if p.is_v4 {
        u16::from_be_bytes([pkt[4], pkt[5]])
    } else {
        0
    };
    let mut acc = HelloAccum::new(
        &pkt[..p.payload_start],
        p.ip_header_len,
        !p.is_v4,
        p.seq,
        ip_id,
    );
    let _ = acc.push(p.payload(), p.seq);
    acc.segments(cfg)
}

/// Разбирает исходящий DNS-запрос (IPv4/IPv6 + UDP/53).
///
/// IPv6 тоже нужен: системный резолвер на двустековой сети может уйти в
/// IPv6- DNS, и без перехвата такой запрос останется без ответа.
fn parse_dns_request(pkt: &[u8], addr: WINDIVERT_ADDRESS) -> Option<dns_resolver::DnsRequest> {
    let version = pkt.first()? >> 4;
    let (is_v6, udp_start) = match version {
        4 => {
            if pkt.len() < 28 || pkt[9] != 17 {
                return None;
            }
            let ihl = (pkt[0] & 0x0f) as usize * 4;
            if ihl < 20 || pkt.len() < ihl + 8 {
                return None;
            }
            (false, ihl)
        }
        6 => {
            if pkt.len() < 48 || pkt[6] != 17 {
                return None;
            }
            (true, 40)
        }
        _ => return None,
    };
    let src_port = u16::from_be_bytes([pkt[udp_start], pkt[udp_start + 1]]);
    let dst_port = u16::from_be_bytes([pkt[udp_start + 2], pkt[udp_start + 3]]);
    if dst_port != 53 || src_port == 0 {
        return None;
    }
    let udp_len = u16::from_be_bytes([pkt[udp_start + 4], pkt[udp_start + 5]]) as usize;
    if udp_len < 8 || udp_start + udp_len > pkt.len() {
        return None;
    }
    let payload = &pkt[udp_start + 8..udp_start + udp_len];
    let question = parse_query(payload)?;

    // Адреса: у IPv4 берём 4 байта, у IPv6 — 16.
    let mut src_ip = [0u8; 16];
    let mut dst_ip = [0u8; 16];
    if is_v6 {
        src_ip.copy_from_slice(&pkt[8..24]);
        dst_ip.copy_from_slice(&pkt[24..40]);
    } else {
        src_ip[..4].copy_from_slice(&pkt[12..16]);
        dst_ip[..4].copy_from_slice(&pkt[16..20]);
    }

    Some(dns_resolver::DnsRequest {
        question,
        payload: payload.to_vec(),
        packet: pkt.to_vec(),
        addr,
        is_v6,
        src_ip,
        dst_ip,
        src_port,
    })
}
