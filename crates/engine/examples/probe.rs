//! Консольная проверка обхода: поднимает движок и делает реальные запросы.
//!
//! Запуск: `cargo run --release --example probe -- [--config путь]`
//! Требует прав администратора (WinDivert). При необходимости поднимает себя.

use std::{env, path::PathBuf, time::Duration};

use kvarcdpi_core::config::Config;
use kvarcdpi_engine::{is_admin, run_selftest, Engine};

fn elevate() {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let Ok(exe) = env::current_exe() else { return };
    let mut path: Vec<u16> = exe.to_string_lossy().encode_utf16().collect();
    path.push(0);
    let mut verb: Vec<u16> = "runas".encode_utf16().collect();
    verb.push(0);
    let args: Vec<String> = env::args().skip(1).collect();
    let joined = args.join(" ");
    let mut argv: Vec<u16> = joined.encode_utf16().collect();
    argv.push(0);
    let params = if joined.is_empty() {
        std::ptr::null()
    } else {
        argv.as_ptr()
    };
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            path.as_ptr(),
            params,
            std::ptr::null(),
            1,
        );
    }
}

fn main() {
    let no_engine = env::args().any(|a| a == "--no-engine");
    if !no_engine && !is_admin() {
        println!("Нужны права администратора — перезапускаю с повышенными.");
        elevate();
        std::process::exit(0);
    }

    let config_path = env::args()
        .skip(1)
        .find(|a| a.ends_with(".txt"))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join("config.txt")))
                .unwrap_or_else(|| PathBuf::from("config.txt"))
        });
    let log_path = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("probe-result.txt")))
        .unwrap_or_else(|| PathBuf::from("probe-result.txt"));

    let cfg = Config::load(&config_path);
    let mut lines: Vec<String> = Vec::new();
    let mut say = |line: String| {
        println!("{line}");
        lines.push(line);
    };

    say(format!(
        "Конфиг: {} | стратегия: {} | QUIC: {} | DoH: {}",
        config_path.display(),
        cfg.strategy.as_str(),
        cfg.block_quic,
        cfg.dns_doh
    ));

    let mut engine = if no_engine {
        say("Движок НЕ запущен (режим проверки без перехвата).".to_string());
        None
    } else {
        match Engine::start(cfg) {
            Ok(e) => {
                say("Движок запущен. Проверяю…".to_string());
                Some(e)
            }
            Err(e) => {
                say(format!("Не удалось запустить движок: {e}"));
                write_log(&log_path, &lines);
                std::process::exit(1);
            }
        }
    };

    let report = run_selftest(Duration::from_secs(8));

    say(format!(
        "DNS   : {} ({} мс)",
        if report.dns_ok { "OK" } else { "ПРОВАЛ" },
        report.dns_ms
    ));
    say(format!("        {}", report.dns_detail));
    say(format!(
        "TLS   : {} ({} мс)",
        if report.tls_ok { "OK" } else { "ПРОВАЛ" },
        report.tls_ms
    ));
    say(format!("        {}", report.tls_detail));
    say(format!("Контроль: {}", report.extra_detail));
    say(format!("Итог: {}", report.summary()));

    let (stats, secs) = engine.as_ref().map(|e| e.stats()).unwrap_or_default();
    say(format!(
        "Статистика за {} с: пакетов {} | нарезано {} | отброшено {} | DNS {} (кэш {}, резерв {}) | ошибок {}",
        secs,
        stats.packets,
        stats.modified,
        stats.dropped,
        stats.dns_ok,
        stats.dns_cached,
        stats.dns_fallback,
        stats.errors
    ));

    write_log(&log_path, &lines);

    // --hold=N: оставить движок включённым на N секунд (для проверки браузером).
    let hold = env::args()
        .find(|a| a.starts_with("--hold="))
        .and_then(|a| a[7..].parse::<u64>().ok());
    if let Some(secs) = hold {
        println!("Движок остаётся включённым {secs} с.");
        std::thread::sleep(std::time::Duration::from_secs(secs));
    }

    if let Some(e) = engine.as_mut() {
        e.stop();
    }
}

fn write_log(path: &std::path::Path, lines: &[String]) {
    let _ = std::fs::write(path, lines.join("\n"));
}
