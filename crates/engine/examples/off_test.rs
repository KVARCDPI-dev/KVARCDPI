use std::time::Duration;

use kvarcdpi_core::config::Config;
use kvarcdpi_engine::Engine;

fn log(line: &str) {
    let path = r"C:\Users\Winstor\AppData\Local\Temp\opencode\off-test.out";
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write;
        let _ = writeln!(f, "{line}");
    }
}

fn curl(label: &str) {
    let out = std::process::Command::new("curl.exe")
        .args([
            "-4",
            "-sS",
            "-o",
            "NUL",
            "-w",
            "%{http_code}",
            "--max-time",
            "12",
            "https://www.youtube.com/",
        ])
        .output();
    log(&format!(
        "{label}: {}",
        out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_else(|e| e.to_string())
    ));
}

fn main() {
    log("=== off test ===");
    let cfg = Config {
        debug: false,
        ..Config::default()
    };
    let mut engine = match Engine::start(cfg) {
        Ok(e) => e,
        Err(e) => {
            log(&format!("start failed: {e}"));
            return;
        }
    };
    std::thread::sleep(Duration::from_secs(2));
    curl("ON");

    let t = std::time::Instant::now();
    engine.stop();
    log(&format!("STOP took {} ms", t.elapsed().as_millis()));
    std::thread::sleep(Duration::from_millis(800));
    curl("OFF");
    curl("OFF-2");
}
