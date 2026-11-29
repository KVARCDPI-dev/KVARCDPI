use std::{fs, path::Path};

/// Версия формата config.txt. Старые файлы игнорируются целиком —
/// иначе в них остались бы несовместимые ключи (например, старая стратегия).
const CONFIG_VERSION: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    /// Ничего не трогаем.
    Off,
    /// Альтернативный режим: разрезать ClientHello на две части по SNI.
    Split2,
    /// Рекомендуемый режим по умолчанию: нарезать ClientHello мелкими кусками.
    Frag,
}

impl Strategy {
    pub fn as_str(self) -> &'static str {
        match self {
            Strategy::Off => "off",
            Strategy::Split2 => "split2",
            Strategy::Frag => "frag",
        }
    }

    /// Разбирает название стратегии из config.txt.
    /// Неизвестное значение трактуется как рекомендуемая стратегия.
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "выключено" => Strategy::Off,
            "frag" | "fragment" => Strategy::Frag,
            // «fake-ttl» из прошлой версии не работал (SNI всё равно уходил
            // в исходном пакете) — переводим на рабочую схему.
            _ => Strategy::Split2,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Strategy::Off => "Выключено (только трафик)",
            Strategy::Split2 => "Разрез по SNI",
            Strategy::Frag => "Мелкие фрагменты (рекомендуется)",
        }
    }

    pub fn all() -> [Strategy; 3] {
        [Strategy::Frag, Strategy::Split2, Strategy::Off]
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub strategy: Strategy,
    /// Ронять QUIC (UDP/443), чтобы браузер сразу ушёл на TCP.
    pub block_quic: bool,
    /// Перехватывать DNS и отвечать через DoH (системный DNS у многих
    /// провайдеров отдаёт NXDOMAIN на заблокированные домены).
    pub dns_doh: bool,
    /// Размер куска в режиме Frag.
    pub frag_size: usize,
    /// Экспериментальная пауза между нарезанными сегментами, мс.
    pub split_delay_ms: u64,
    /// Отправлять подставной ClientHello со случайным SNI перед настоящим.
    pub fake_hello: bool,
    /// Подробный лог в dpi-bypass.log рядом с exe.
    pub debug: bool,
    /// Разрезать TLS только для этих доменов (через запятую, суффиксы).
    /// Пустое значение = резать все HTTPS-соединения.
    pub sni_filter: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            strategy: Strategy::Frag,
            block_quic: true,
            dns_doh: true,
            frag_size: 40,
            split_delay_ms: 0,
            fake_hello: false,
            debug: false,
            // Пусто = резать все HTTPS. Так ломаются капчи/скрипты соцсетей
            // реже: они часто грузятся с доменов, которых нет в списке.
            sni_filter: String::new(),
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Self {
        let default = Self::default();
        let Ok(text) = fs::read_to_string(path) else {
            return default;
        };
        let mut version = 0u32;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.splitn(2, '=');
            let key = parts.next().unwrap_or("").trim();
            let val = parts.next().unwrap_or("").trim();
            if key == "version" {
                version = val.parse().unwrap_or(0);
            }
        }
        if version != CONFIG_VERSION {
            // Файл от старой версии — начинаем с чистых настроек.
            return default;
        }

        let mut cfg = default;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.splitn(2, '=');
            let key = parts.next().unwrap_or("").trim();
            let val = parts.next().unwrap_or("").trim();
            match key {
                "version" => {}
                "strategy" => cfg.strategy = Strategy::parse(val),
                "block_quic" => cfg.block_quic = val.eq_ignore_ascii_case("true") || val == "1",
                "dns_doh" => cfg.dns_doh = val.eq_ignore_ascii_case("true") || val == "1",
                "frag_size" => {
                    if let Ok(v) = val.parse::<usize>() {
                        cfg.frag_size = v.clamp(4, 512);
                    }
                }
                "debug" => cfg.debug = val.eq_ignore_ascii_case("true") || val == "1",
                "fake_hello" => cfg.fake_hello = val.eq_ignore_ascii_case("true") || val == "1",
                "split_delay_ms" => {
                    if let Ok(v) = val.parse::<u64>() {
                        cfg.split_delay_ms = v.min(2000);
                    }
                }
                "sni_filter" => cfg.sni_filter = val.to_string(),
                _ => {}
            }
        }
        cfg
    }

    /// Нужно ли резать TLS для этого SNI. Пустой фильтр = резать всё.
    pub fn should_split(&self, sni: &[u8]) -> bool {
        if self.sni_filter.trim().is_empty() {
            return true;
        }
        let host = String::from_utf8_lossy(sni).to_ascii_lowercase();
        self.sni_filter
            .split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .any(|d| !d.is_empty() && (host == d || host.ends_with(&format!(".{}", d))))
    }

    pub fn save(&self, path: &Path) {
        let text = format!(
            "# DPI Bypass config\nversion={}\nstrategy={}\nblock_quic={}\ndns_doh={}\nfrag_size={}\nsplit_delay_ms={}\nfake_hello={}\ndebug={}\nsni_filter={}\n",
            CONFIG_VERSION,
            self.strategy.as_str(),
            self.block_quic,
            self.dns_doh,
            self.frag_size,
            self.split_delay_ms,
            self.fake_hello,
            self.debug,
            self.sni_filter
        );
        let _ = fs::write(path, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_config_is_ignored() {
        let dir = std::env::temp_dir().join("dpi_cfg_test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("config.txt");
        std::fs::write(&path, "strategy=frag\nblock_quic=false\nfrag_size=16\n").unwrap();
        let cfg = Config::load(&path);
        assert_eq!(cfg.strategy, Strategy::Frag);
        assert!(cfg.block_quic);
    }

    #[test]
    fn new_config_roundtrip() {
        let dir = std::env::temp_dir().join("dpi_cfg_test2");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("config.txt");
        let cfg = Config {
            strategy: Strategy::Frag,
            frag_size: 24,
            ..Config::default()
        };
        cfg.save(&path);
        let loaded = Config::load(&path);
        assert_eq!(loaded.strategy, Strategy::Frag);
        assert_eq!(loaded.frag_size, 24);
    }
}
