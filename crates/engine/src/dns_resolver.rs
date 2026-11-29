//! Перехват DNS-запросов и ответ через DoH с резервными каналами.
//!
//! В некоторых сетях системный DNS может не разрешать адреса отдельных доменов,
//! а DoH-эндпоинты по обычному UDP/53 недоступны.
//! Поэтому используется цепочка: DoH → резервный обычный DNS → исходный запрос.

use std::{
    collections::HashMap,
    net::UdpSocket,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{Receiver, RecvTimeoutError},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

use kvarcdpi_core::dns::{build_response, DnsAnswer, DnsQuestion};
use reqwest::blocking::Client;
use windivert_sys::address::WINDIVERT_ADDRESS;

use crate::{DivertHandle, Stats};

/// DoH-эндпоинты (IP-литералы — системный DNS тут не работает).
const DOH_UPSTREAMS: &[&str] = &["https://1.1.1.1/dns-query", "https://1.0.0.1/dns-query"];
/// Стартуем с последнего успешного DoH-сервера, но переключаемся при сбое.
static PREFERRED_DOH: AtomicUsize = AtomicUsize::new(0);

/// Резервные обычные DNS-серверы, если DoH не ответил.
const PLAIN_UPSTREAMS: &[(&str, u16)] = &[("9.9.9.9", 53), ("77.88.8.8", 53)];

const CACHE_MIN_TTL: u64 = 30;
const CACHE_MAX_TTL: u64 = 600;

pub struct DnsRequest {
    pub question: DnsQuestion,
    /// Сырой DNS-запрос без IP/UDP — для резервного канала.
    pub payload: Vec<u8>,
    /// Исходный пакет целиком — перешлём провайдерскому DNS, если всё провалилось.
    pub packet: Vec<u8>,
    pub addr: WINDIVERT_ADDRESS,
    /// Запрос пришёл по IPv6 (иначе IPv4).
    pub is_v6: bool,
    /// Адрес клиента (4 или 16 байт — зависит от is_v6).
    pub src_ip: [u8; 16],
    /// Адрес DNS-сервера, к которому обратился клиент.
    pub dst_ip: [u8; 16],
    pub src_port: u16,
}

type Cache = HashMap<(String, u16), (Instant, Vec<DnsAnswer>, u8)>;

/// Запускает пул воркеров резолвера. Возвращает потоки.
pub fn spawn(
    stop: Arc<AtomicBool>,
    rx: Arc<Mutex<Receiver<DnsRequest>>>,
    handle: Arc<DivertHandle>,
    stats: Arc<Mutex<Stats>>,
    workers: usize,
) -> Vec<thread::JoinHandle<()>> {
    let cache: Arc<Mutex<Cache>> = Arc::new(Mutex::new(HashMap::new()));
    let mut out = Vec::new();
    for _ in 0..workers.max(1) {
        let stop = Arc::clone(&stop);
        let rx = Arc::clone(&rx);
        let handle = Arc::clone(&handle);
        let stats = Arc::clone(&stats);
        let cache = Arc::clone(&cache);
        let client = Client::builder()
            .timeout(Duration::from_secs(3))
            .user_agent("kvarcdpi/1.0")
            .build()
            .ok();
        if let Ok(t) = thread::Builder::new()
            .name("dpi-dns".to_string())
            .spawn(move || worker(stop, rx, handle, stats, cache, client))
        {
            out.push(t);
        }
    }
    out
}

fn worker(
    stop: Arc<AtomicBool>,
    rx: Arc<Mutex<Receiver<DnsRequest>>>,
    handle: Arc<DivertHandle>,
    stats: Arc<Mutex<Stats>>,
    cache: Arc<Mutex<Cache>>,
    client: Option<Client>,
) {
    while !stop.load(Ordering::Relaxed) {
        let req = {
            let guard = match rx.lock() {
                Ok(g) => g,
                Err(e) => e.into_inner(),
            };
            match guard.recv_timeout(Duration::from_millis(200)) {
                Ok(r) => Some(r),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        };
        let Some(req) = req else { continue };
        answer(&req, &handle, &stats, &cache, client.as_ref());
    }
}

fn answer(
    req: &DnsRequest,
    handle: &DivertHandle,
    stats: &Arc<Mutex<Stats>>,
    cache: &Arc<Mutex<Cache>>,
    client: Option<&Client>,
) {
    let key = (req.question.qname.clone(), req.question.qtype);

    // 1. Кэш.
    if let Some((expiry, answers, rcode)) = get_cache(cache, &key) {
        if Instant::now() < expiry {
            let dns = build_response(&req.question, &answers, rcode);
            inject(req, &dns, handle);
            bump(stats, |s| s.dns_cached += 1);
            return;
        }
    }

    // 2. AAAA нам не нужен — отдаём пустой NOERROR, браузер пойдёт по IPv4.
    if req.question.qtype == 28 {
        let dns = build_response(&req.question, &[], 0);
        inject(req, &dns, handle);
        bump(stats, |s| s.dns_ok += 1);
        return;
    }

    // 3. DoH.
    if let Some((answers, rcode)) = client.and_then(|c| resolve_doh(c, &req.question)) {
        let ttl = answers
            .iter()
            .map(|a| a.ttl as u64)
            .min()
            .unwrap_or(60)
            .clamp(CACHE_MIN_TTL, CACHE_MAX_TTL);
        put_cache(
            cache,
            key,
            Instant::now() + Duration::from_secs(ttl),
            answers.clone(),
            rcode,
        );
        let dns = build_response(&req.question, &answers, rcode);
        inject(req, &dns, handle);
        bump(stats, |s| s.dns_ok += 1);
        return;
    }

    // 4. Резервный обычный DNS.
    if let Some(payload) = resolve_plain(req) {
        inject_raw(req, &payload, handle);
        bump(stats, |s| {
            s.dns_ok += 1;
            s.dns_fallback += 1;
        });
        return;
    }

    // 5. Ничего не сработало — отдаём запрос провайдерскому DNS как есть,
    //    чтобы клиент не висел в ожидании ответа.
    forward_original(req, handle);
    bump(stats, |s| s.dns_fail += 1);
}

fn get_cache(
    cache: &Arc<Mutex<Cache>>,
    key: &(String, u16),
) -> Option<(Instant, Vec<DnsAnswer>, u8)> {
    let guard = match cache.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    guard.get(key).cloned()
}

fn put_cache(
    cache: &Arc<Mutex<Cache>>,
    key: (String, u16),
    expiry: Instant,
    answers: Vec<DnsAnswer>,
    rcode: u8,
) {
    let mut guard = match cache.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    if guard.len() > 4096 {
        guard.clear();
    }
    guard.insert(key, (expiry, answers, rcode));
}

/// Резолвим через DoH (JSON-вариант Cloudflare).
fn resolve_doh(client: &Client, q: &DnsQuestion) -> Option<(Vec<DnsAnswer>, u8)> {
    let start = PREFERRED_DOH.load(Ordering::Relaxed) % DOH_UPSTREAMS.len();
    let mut negative_answer = None;
    for offset in 0..DOH_UPSTREAMS.len() {
        let index = (start + offset) % DOH_UPSTREAMS.len();
        let base = DOH_UPSTREAMS[index];
        let url = format!("{}?name={}&type={}", base, url_encode(&q.qname), q.qtype);
        let Ok(resp) = client
            .get(&url)
            .header("Accept", "application/dns-json")
            .send()
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(json) = resp.json::<serde_json::Value>() else {
            continue;
        };
        let status = json.get("Status").and_then(|v| v.as_u64()).unwrap_or(2) as u8;
        if status != 0 && status != 3 {
            continue;
        }
        let mut answers = Vec::new();
        if status == 0 {
            if let Some(arr) = json.get("Answer").and_then(|v| v.as_array()) {
                for entry in arr {
                    let rtype = entry.get("type").and_then(|v| v.as_u64()).unwrap_or(0) as u16;
                    // IPv6 и прочие типы не отдаём — только A и CNAME.
                    if !matches!(rtype, 1 | 5) {
                        continue;
                    }
                    let name = entry
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or(&q.qname)
                        .to_string();
                    let data = entry
                        .get("data")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let ttl = entry.get("TTL").and_then(|v| v.as_u64()).unwrap_or(60) as u32;
                    answers.push(DnsAnswer {
                        name,
                        rtype,
                        ttl,
                        data,
                    });
                }
            }
        }
        PREFERRED_DOH.store(index, Ordering::Relaxed);
        if !answers.is_empty() || (status == 0 && q.qtype != 1) {
            crate::log::log(&format!("DNS DoH выбрал {base} для {}", q.qname));
            return Some((answers, status));
        }
        // Пустой A-ответ или NXDOMAIN: проверяем следующий endpoint, прежде
        // чем возвращать отрицательный ответ клиенту.
        negative_answer = Some((answers, status));
    }
    negative_answer
}

/// Резервный путь: обычный UDP-запрос к живому DNS-серверу.
fn resolve_plain(req: &DnsRequest) -> Option<Vec<u8>> {
    for (server, port) in PLAIN_UPSTREAMS {
        let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
            continue;
        };
        if sock
            .set_read_timeout(Some(Duration::from_millis(1500)))
            .is_err()
        {
            continue;
        }
        if sock.connect((*server, *port)).is_err() {
            continue;
        }
        if sock.send(&req.payload).is_err() {
            continue;
        }
        let mut buf = [0u8; 4096];
        match sock.recv(&mut buf) {
            Ok(n) if n >= 12 => {
                // Ответ пришёл с резервного сервера, но клиент ждёт ответа
                // от своего — отдаём пакет от имени запрошенного сервера.
                return Some(buf[..n].to_vec());
            }
            _ => continue,
        }
    }
    None
}

/// Собирает IP/UDP-пакет с ответом DNS от имени сервера, к которому
/// обращался клиент. Формат IPv4 или IPv6 — как в исходном запросе.
fn build_packet(req: &DnsRequest, dns: &[u8]) -> Vec<u8> {
    let udp_len = 8 + dns.len();
    if req.is_v6 {
        let total = 40 + udp_len;
        let mut p = vec![0u8; total];
        p[0] = 0x60; // IPv6
        p[4..6].copy_from_slice(&(udp_len as u16).to_be_bytes()); // длина payload
        p[6] = 17; // UDP
        p[7] = 64; // hop limit
        p[8..24].copy_from_slice(&req.dst_ip); // источник — DNS-сервер клиента
        p[24..40].copy_from_slice(&req.src_ip); // получатель — клиент
        p[40..42].copy_from_slice(&53u16.to_be_bytes());
        p[42..44].copy_from_slice(&req.src_port.to_be_bytes());
        p[44..46].copy_from_slice(&(udp_len as u16).to_be_bytes());
        p[48..].copy_from_slice(dns);
        return p;
    }
    let total = 20 + udp_len;
    let mut p = vec![0u8; total];
    p[0] = 0x45;
    p[2..4].copy_from_slice(&(total as u16).to_be_bytes());
    p[8] = 64;
    p[9] = 17; // UDP
    p[12..16].copy_from_slice(&req.dst_ip[..4]); // источник — DNS-сервер клиента
    p[16..20].copy_from_slice(&req.src_ip[..4]); // получатель — клиент
    p[20..22].copy_from_slice(&53u16.to_be_bytes());
    p[22..24].copy_from_slice(&req.src_port.to_be_bytes());
    p[24..26].copy_from_slice(&(udp_len as u16).to_be_bytes());
    p[28..].copy_from_slice(dns);
    p
}

fn inject(req: &DnsRequest, dns: &[u8], handle: &DivertHandle) {
    let mut addr = req.addr;
    addr.set_outbound(false);
    addr.set_impostor(true);
    let mut packet = build_packet(req, dns);
    handle.send_modified(&mut packet, &mut addr);
}

fn inject_raw(req: &DnsRequest, dns: &[u8], handle: &DivertHandle) {
    let mut addr = req.addr;
    addr.set_outbound(false);
    addr.set_impostor(true);
    let mut packet = build_packet(req, dns);
    handle.send_modified(&mut packet, &mut addr);
}

/// Отправляем исходный запрос провайдерскому DNS — пусть ответит как есть.
fn forward_original(req: &DnsRequest, handle: &DivertHandle) {
    let mut addr = req.addr;
    addr.set_outbound(true);
    addr.set_impostor(true);
    handle.send(&req.packet, &addr);
}

fn bump(stats: &Arc<Mutex<Stats>>, f: impl FnOnce(&mut Stats)) {
    if let Ok(mut s) = stats.lock() {
        f(&mut s);
    }
}

#[inline]
fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}
