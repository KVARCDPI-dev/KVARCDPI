//! Самопроверка делает новые DNS/HTTPS-запросы напрямую.
//! Это не повторяет браузерный маршрут, его прокси и уже открытые соединения.

use std::{
    net::ToSocketAddrs,
    time::{Duration, Instant},
};

use reqwest::blocking::Client;

const TARGET: &str = "www.youtube.com";
const TARGET_URL: &str = "https://www.youtube.com/";
const CONTROL: &str = "yandex.ru";
const CONTROL_URL: &str = "https://yandex.ru/";

#[derive(Debug, Clone, Default)]
pub struct TestReport {
    pub dns_ok: bool,
    pub dns_ms: u128,
    pub dns_detail: String,
    pub tls_ok: bool,
    pub tls_ms: u128,
    pub tls_detail: String,
    pub extra_ok: bool,
    pub extra_detail: String,
}

impl TestReport {
    pub fn summary(&self) -> String {
        if self.tls_ok {
            "Прямой HTTPS-запрос к YouTube ответил".to_string()
        } else if !self.dns_ok {
            "DNS-имя YouTube не разрешилось".to_string()
        } else if self.extra_ok {
            "Прямой тест YouTube не прошёл; это не доказывает блокировку".to_string()
        } else {
            "Результат не однозначен: не ответил и контрольный сайт".to_string()
        }
    }
}

/// Полная проверка: DNS + настоящий HTTPS-запрос.
pub fn run_selftest(timeout: Duration) -> TestReport {
    let mut report = TestReport::default();

    // 1. DNS через системный резолвер (трафик перехватывает движок).
    let t0 = Instant::now();
    match (TARGET, 443).to_socket_addrs() {
        Ok(mut addrs) => match addrs.next() {
            Some(addr) => {
                report.dns_ok = true;
                report.dns_detail = format!("{TARGET} → {addr}");
            }
            None => report.dns_detail = format!("{TARGET} — пустой ответ"),
        },
        Err(e) => report.dns_detail = format!("{TARGET} — ошибка: {e}"),
    }
    report.dns_ms = t0.elapsed().as_millis();

    let client = match Client::builder()
        .timeout(timeout)
        .connect_timeout(timeout)
        .no_proxy()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/131.0")
        .build()
    {
        Ok(c) => Some(c),
        Err(e) => {
            report.tls_detail = format!("не удалось создать HTTP-клиент: {e}");
            return report;
        }
    };

    // 2. Новый прямой HTTPS-запрос. Таймаут нельзя приписывать DPI без
    //    проверки TCP/TLS по этапам и сравнения с маршрутом браузера.
    let t1 = Instant::now();
    match client.as_ref().map(|c| c.get(TARGET_URL).send()) {
        Some(Ok(resp)) => {
            report.tls_ok = true;
            report.tls_detail = format!("HTTP {} от {}", resp.status(), TARGET);
        }
        Some(Err(e)) => {
            report.tls_detail = describe(&e);
        }
        None => report.tls_detail = "не удалось создать HTTP-клиент".to_string(),
    }
    report.tls_ms = t1.elapsed().as_millis();

    // 3. Отдельный контрольный сайт — только для сравнения, не «тест интернета».
    let t2 = Instant::now();
    match client.as_ref().map(|c| c.get(CONTROL_URL).send()) {
        Some(Ok(resp)) => {
            report.extra_ok = true;
            report.extra_detail = format!(
                "{CONTROL} — HTTP {} ({} мс)",
                resp.status(),
                t2.elapsed().as_millis()
            );
        }
        Some(Err(e)) => report.extra_detail = format!("{CONTROL} — {}", describe(&e)),
        None => report.extra_detail = format!("{CONTROL} — нет клиента"),
    }

    report
}

/// Человекочитаемое описание без вывода, что таймаут обязательно вызван DPI.
fn describe(e: &reqwest::Error) -> String {
    let text = e.to_string();
    if e.is_timeout() {
        return format!(
            "{text} — таймаут нового прямого запроса; это не доказывает недоступность YouTube в браузере"
        );
    }
    if e.is_connect() {
        return format!(
            "{text} — прямое соединение не установлено; браузер может использовать другой маршрут"
        );
    }
    text
}

/// Результат проверки произвольного сайта из раздела «Проверка».
#[derive(Debug, Clone, Default)]
pub struct UrlCheckReport {
    pub input: String,
    pub normalized_url: String,
    pub host: String,
    pub dns_ok: bool,
    pub dns_ms: u128,
    pub dns_detail: String,
    /// `true`, если получен любой HTTP-ответ (включая 403/404).
    pub http_ok: bool,
    pub http_ms: u128,
    pub http_detail: String,
}

/// Проверяет адрес системным DNS и новым прямым HTTP(S)-запросом.
/// Вызов блокирующий — запускать только в фоновом потоке.
pub fn run_url_check(input: &str, timeout: Duration) -> UrlCheckReport {
    let mut report = UrlCheckReport {
        input: input.trim().to_string(),
        ..UrlCheckReport::default()
    };
    if report.input.is_empty() {
        report.http_detail = "Введите ссылку или домен для проверки".to_string();
        return report;
    }

    let candidate = if report.input.contains("://") {
        report.input.clone()
    } else {
        format!("https://{}", report.input)
    };
    let parsed = match reqwest::Url::parse(&candidate) {
        Ok(url) => url,
        Err(e) => {
            report.http_detail = format!("Некорректная ссылка: {e}");
            return report;
        }
    };
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        report.http_detail = "Поддерживаются только ссылки http:// и https://".to_string();
        return report;
    }
    let Some(host) = parsed.host_str().map(str::to_string) else {
        report.http_detail = "В ссылке не найден адрес сайта".to_string();
        return report;
    };
    let port = parsed.port_or_known_default().unwrap_or(443);
    report.host = host.clone();
    report.normalized_url = parsed.as_str().to_string();

    let dns_started = Instant::now();
    match (host.as_str(), port).to_socket_addrs() {
        Ok(mut addresses) => match addresses.next() {
            Some(address) => {
                report.dns_ok = true;
                report.dns_detail = address.to_string();
            }
            None => report.dns_detail = "DNS вернул пустой ответ".to_string(),
        },
        Err(e) => report.dns_detail = format!("DNS: {e}"),
    }
    report.dns_ms = dns_started.elapsed().as_millis();

    let client = match Client::builder()
        .timeout(timeout)
        .connect_timeout(timeout)
        .no_proxy()
        .user_agent("DPI-Bypass-Service-Check/1.0")
        .build()
    {
        Ok(client) => client,
        Err(e) => {
            report.http_detail = format!("Не удалось создать HTTP-клиент: {e}");
            return report;
        }
    };

    let http_started = Instant::now();
    match client.get(parsed).send() {
        Ok(response) => {
            report.http_ok = true;
            report.http_detail = format!("HTTP {}", response.status().as_u16());
        }
        Err(e) => {
            report.http_detail = if e.is_timeout() {
                format!("Таймаут нового прямого запроса: {e}")
            } else {
                format!("Прямой запрос не завершился: {e}")
            };
        }
    }
    report.http_ms = http_started.elapsed().as_millis();
    report
}
