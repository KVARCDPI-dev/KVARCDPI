#![windows_subsystem = "windows"]

use std::{
    env,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::Duration,
};

use dpi_core::config::{Config, Strategy};
use dpi_engine::{run_url_check, Engine, UrlCheckReport};
use eframe::egui::{self, Color32, RichText, Stroke, StrokeKind};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
    System::Threading::CreateMutexW,
    UI::Shell::ShellExecuteW,
};

// ─── Палитра ──────────────────────────────────────────────────────────────────
// Глубокий тёмный фон, слоистые поверхности и один сдержанный акцент.
// Никакого неона: свечение только мягкое, вокруг кристалла.

const BG: Color32 = Color32::from_rgb(9, 11, 11);
const SURFACE: Color32 = Color32::from_rgb(17, 20, 19);
const SURFACE_2: Color32 = Color32::from_rgb(23, 27, 25);
const SURFACE_3: Color32 = Color32::from_rgb(29, 34, 31);
const TEXT: Color32 = Color32::from_rgb(232, 236, 233);
const TEXT_DIM: Color32 = Color32::from_rgb(154, 163, 157);
const TEXT_FAINT: Color32 = Color32::from_rgb(112, 121, 115);

const JADE: Color32 = Color32::from_rgb(116, 190, 154);
const JADE_DEEP: Color32 = Color32::from_rgb(38, 86, 63);
const JADE_DARK: Color32 = Color32::from_rgb(26, 58, 44);
const STEEL: Color32 = Color32::from_rgb(139, 166, 188);
const AMBER: Color32 = Color32::from_rgb(196, 160, 106);
const RUST: Color32 = Color32::from_rgb(190, 116, 108);

const RAIL_WIDTH: f32 = 218.0;
const CONTENT_MAX: f32 = 880.0;

/// Волосяная рамка карточки.
fn hairline() -> Color32 {
    Color32::from_white_alpha(16)
}

/// Ещё тоньше — для разделителей внутри карточек.
fn hairline_soft() -> Color32 {
    Color32::from_white_alpha(9)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Overview,
    Check,
    Settings,
    About,
}

impl Page {
    /// Разбор страницы из аргумента командной строки: `--page=check`.
    fn parse(arg: &str) -> Option<Self> {
        match arg.trim().to_ascii_lowercase().as_str() {
            "overview" | "main" | "home" => Some(Page::Overview),
            "check" | "test" => Some(Page::Check),
            "settings" | "options" => Some(Page::Settings),
            "about" => Some(Page::About),
            _ => None,
        }
    }
    fn title(self) -> &'static str {
        match self {
            Page::Overview => "Главная",
            Page::Check => "Проверка сайта",
            Page::Settings => "Настройки",
            Page::About => "О программе",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Page::Overview => "Обход блокировок по SNI и DNS — состояние и статистика",
            Page::Check => "Проверим, отвечает ли сайт через текущий маршрут",
            Page::Settings => "Стратегия обхода, DNS и параметры нарезки",
            Page::About => "Как работает KVARCDPI и чего от него ждать",
        }
    }
}

/// Снимок статистики движка для панели на главной.
struct LiveStats {
    packets: u64,
    split: u64,
    dns: u64,
    dropped: u64,
    uptime: u64,
    pps: u64,
}

impl Default for LiveStats {
    fn default() -> Self {
        Self {
            packets: 0,
            split: 0,
            dns: 0,
            dropped: 0,
            uptime: 0,
            pps: 0,
        }
    }
}

struct App {
    cfg: Config,
    config_path: PathBuf,
    engine: Option<Engine>,
    status: String,
    time: f32,
    logo_texture: egui::TextureHandle,
    crystal_texture: egui::TextureHandle,
    page: Page,
    service_url: String,
    check_rx: Option<Receiver<UrlCheckReport>>,
    check_running: bool,
    check_report: Option<UrlCheckReport>,
    stats: LiveStats,
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        let logo_texture = ctx.load_texture(
            "kvarcdpi-logo",
            egui::ColorImage::from_rgba_unmultiplied(
                [256, 256],
                include_bytes!("../assets/kvarcdpi_logo_256.rgba"),
            ),
            egui::TextureOptions::LINEAR,
        );
        let crystal_texture = ctx.load_texture(
            "kvarcdpi-crystal",
            egui::ColorImage::from_rgba_unmultiplied(
                [512, 512],
                include_bytes!("../assets/kvarcdpi_crystal_512.rgba"),
            ),
            egui::TextureOptions::LINEAR,
        );
        let config_path = env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("config.txt")))
            .unwrap_or_else(|| PathBuf::from("config.txt"));
        let cfg = Config::load(&config_path);
        cfg.save(&config_path);

        let mut engine = None;
        let mut status = "Обход выключен".to_string();
        if env::args().any(|a| a == "--autostart") {
            match Engine::start(cfg.clone()) {
                Ok(e) => {
                    engine = Some(e);
                    status = "Обход включён".to_string();
                }
                Err(e) => status = format!("Ошибка запуска: {e}"),
            }
        }

        // Открыть сразу нужную вкладку: --page=check
        let page = env::args()
            .find_map(|a| a.strip_prefix("--page=").map(|s| s.to_string()))
            .and_then(|s| Page::parse(&s))
            .unwrap_or(Page::Overview);

        Self {
            cfg,
            config_path,
            engine,
            status,
            time: 0.0,
            logo_texture,
            crystal_texture,
            page,
            service_url: "https://www.youtube.com/".to_string(),
            check_rx: None,
            check_running: false,
            check_report: None,
            stats: LiveStats::default(),
        }
    }

    fn toggle(&mut self) {
        if self.engine.take().is_some() {
            self.status = "Обход выключен".to_string();
            self.stats = LiveStats::default();
            return;
        }
        match Engine::start(self.cfg.clone()) {
            Ok(engine) => {
                self.engine = Some(engine);
                self.status = "Обход включён".to_string();
            }
            Err(e) => self.status = format!("Ошибка запуска: {e}"),
        }
    }

    fn start_check(&mut self) {
        if self.check_running {
            return;
        }
        let address = self.service_url.trim().to_string();
        if address.is_empty() {
            self.check_report = Some(UrlCheckReport {
                http_detail: "Сначала введите ссылку или домен".to_string(),
                ..UrlCheckReport::default()
            });
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.check_rx = Some(rx);
        self.check_running = true;
        self.check_report = None;
        thread::spawn(move || {
            let report = run_url_check(&address, Duration::from_secs(12));
            let _ = tx.send(report);
        });
    }

    fn poll(&mut self, dt: f32) {
        self.time = (self.time + dt) % 100000.0;

        let received = match self.check_rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(report)) => Some(Some(report)),
            Some(Err(TryRecvError::Disconnected)) => Some(None),
            _ => None,
        };
        if let Some(result) = received {
            self.check_rx = None;
            self.check_running = false;
            self.check_report = result;
        }

        if let Some(engine) = &self.engine {
            let (s, secs) = engine.stats();
            self.stats = LiveStats {
                packets: s.packets,
                split: s.modified,
                dns: s.dns_ok + s.dns_cached,
                dropped: s.dropped,
                uptime: secs,
                pps: if secs > 0 { s.packets / secs } else { 0 },
            };
        }
    }
}

// ─── Базовые элементы ─────────────────────────────────────────────────────────

/// Карточка: слоистая поверхность, волосяная рамка и мягкая тень.
fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let inner = egui::Frame {
        inner_margin: egui::Margin::symmetric(20, 18),
        corner_radius: 16.0.into(),
        fill: SURFACE,
        stroke: Stroke::new(1.0, hairline()),
        shadow: egui::Shadow {
            offset: [0, 10],
            blur: 26,
            spread: 0,
            color: Color32::from_black_alpha(96),
        },
        ..Default::default()
    }
    .show(ui, add);

    // Верхняя кромка — тонкий блик, как на стекле.
    let rect = inner.response.rect;
    let width = (rect.width() * 0.40).min(240.0);
    ui.painter().rect_stroke(
        egui::Rect::from_center_size(
            egui::pos2(rect.center().x, rect.top() + 0.5),
            egui::vec2(width, 1.0),
        ),
        1.0,
        Stroke::new(1.0, Color32::from_white_alpha(20)),
        StrokeKind::Middle,
    );
}

/// Заголовок раздела: мелкие прописные с разрядкой.
fn label(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(10.0)
            .strong()
            .color(TEXT_FAINT)
            .extra_letter_spacing(1.4),
    );
}

/// Точка-индикатор состояния.
fn dot(ui: &mut egui::Ui, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), size / 2.0, color);
}

/// Главная кнопка — сдержанный акцент без свечения.
fn primary_button(
    ui: &mut egui::Ui,
    text: &str,
    enabled: bool,
    height: f32,
    width: f32,
) -> egui::Response {
    let fill = if enabled { JADE_DEEP } else { SURFACE_2 };
    let stroke = if enabled {
        Stroke::new(1.0, Color32::from_rgb(72, 132, 104))
    } else {
        Stroke::new(1.0, hairline())
    };
    let color = if enabled { TEXT } else { TEXT_FAINT };
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).size(13.0).strong().color(color))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(height / 2.0)
            .min_size(egui::vec2(width, height)),
    )
}

/// Пункт навигации в боковой колонке.
fn nav_item(ui: &mut egui::Ui, text: &str, active: bool) -> bool {
    let text_color = if active { TEXT } else { TEXT_DIM };
    let response = ui.add(
        egui::Button::new(
            RichText::new(text)
                .size(12.5)
                .color(text_color)
                .extra_letter_spacing(0.3),
        )
        .fill(if active {
            SURFACE_2
        } else {
            Color32::TRANSPARENT
        })
        .stroke(Stroke::NONE)
        .corner_radius(10.0)
        .min_size(egui::vec2(RAIL_WIDTH - 40.0, 40.0)),
    );
    if active {
        // Активный маркер слева.
        let rect = response.rect;
        ui.painter().rect_filled(
            egui::Rect::from_center_size(
                egui::pos2(rect.left() + 3.0, rect.center().y),
                egui::vec2(3.0, 18.0),
            ),
            2.0,
            JADE,
        );
    }
    response.clicked()
}

/// Строка показателя: подпись слева, значение справа.
fn stat_row(ui: &mut egui::Ui, name: &str, value: String, accent: Option<Color32>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).size(11.5).color(TEXT_DIM));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(accent) = accent {
                dot(ui, accent, 6.0);
                ui.add_space(7.0);
            }
            ui.label(RichText::new(value).size(12.5).strong().color(TEXT));
        });
    });
}

// ─── Кристалл ─────────────────────────────────────────────────────────────────

/// Кристалл с мягким ореолом и медленной орбитой.
fn draw_crystal(
    ui: &mut egui::Ui,
    center: egui::Pos2,
    side: f32,
    time: f32,
    active: bool,
    texture: &egui::TextureHandle,
) {
    let p = ui.painter();

    // Мягкий ореол: несколько концентрических кругов с падающей прозрачностью.
    // Это не неон — просто мягкий свет вокруг камня.
    let glow_strength = if active { 1.0 } else { 0.55 };
    for i in 0..7 {
        let t = i as f32 / 6.0;
        let radius = side * (0.30 + t * 0.34);
        let alpha = (13.0 * (1.0 - t) * glow_strength) as u8;
        p.circle_filled(
            center,
            radius,
            Color32::from_rgba_unmultiplied(126, 196, 160, alpha),
        );
    }

    // Тень-«пол» под кристаллом.
    p.rect_filled(
        egui::Rect::from_center_size(
            egui::pos2(center.x, center.y + side * 0.40),
            egui::vec2(side * 0.52, side * 0.07),
        ),
        side * 0.035,
        Color32::from_black_alpha(120),
    );

    // Орбита: одно кольцо и медленно бегущая точка с подсветкой.
    let radius = side * 0.56;
    let speed = if active { 0.30 } else { 0.13 };
    let rotation = time * speed;
    p.circle_stroke(
        center,
        radius,
        Stroke::new(1.0, Color32::from_white_alpha(if active { 22 } else { 13 })),
    );

    const DOTS: usize = 34;
    for i in 0..DOTS {
        let base = i as f32 * std::f32::consts::TAU / DOTS as f32;
        let angle = base + rotation;
        let head = (0.5 + 0.5 * base.cos()).powi(8);
        let alpha = (16.0 + 120.0 * head) as u8;
        let r = radius + (base * 2.0).sin() * 1.6;
        p.circle_filled(
            center + egui::vec2(angle.cos() * r, angle.sin() * r),
            1.1 + 1.0 * head,
            Color32::from_white_alpha(alpha),
        );
    }

    // Сам кристалл.
    p.image(
        texture.id(),
        egui::Rect::from_center_size(center, egui::vec2(side, side)),
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        Color32::WHITE,
    );
}

fn draw_logo(ui: &mut egui::Ui, center: egui::Pos2, side: f32, texture: &egui::TextureHandle) {
    ui.painter().image(
        texture.id(),
        egui::Rect::from_center_size(center, egui::vec2(side, side)),
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        Color32::WHITE,
    );
}

// ─── Страницы ────────────────────────────────────────────────────────────────

fn overview_page(ui: &mut egui::Ui, app: &mut App, running: bool) {
    let status_text = app.status.clone();
    let hero_height = (ui.available_height() - 150.0).max(420.0);

    ui.columns(2, |cols| {
        cols[0].set_min_width(340.0);

        // ── Герой: кристалл и главное действие.
        card(&mut cols[0], |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), hero_height),
                egui::Layout::top_down(egui::Align::Center),
                |ui| {
                    label(ui, "СОСТОЯНИЕ ОБХОДА");
                    ui.add_space(10.0);

                    let (crystal, _) =
                        ui.allocate_exact_size(egui::vec2(232.0, 232.0), egui::Sense::hover());
                    draw_crystal(ui, crystal.center(), 224.0, app.time, running, &app.crystal_texture);

                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(if running { "Обход включён" } else { "Обход выключен" })
                            .size(24.0)
                            .strong()
                            .color(TEXT),
                    );
                    ui.add_space(6.0);
                    let message = if running {
                        "Новые соединения обрабатываются. Если браузер уже открыт — обновите страницу."
                    } else if status_text.starts_with("Ошибка") {
                        status_text.as_str()
                    } else {
                        "Включите обход, чтобы открыть сайты, ограниченные сетью."
                    };
                    ui.label(RichText::new(message).size(11.5).color(TEXT_DIM));
                    ui.add_space(16.0);

                    let button_text = if running { "ВЫКЛЮЧИТЬ ОБХОД" } else { "ВКЛЮЧИТЬ ОБХОД" };
                    if primary_button(ui, button_text, true, 50.0, 260.0).clicked() {
                        app.toggle();
                    }
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Требуются права администратора · можно выключить в любой момент")
                            .size(10.0)
                            .color(TEXT_FAINT),
                    );
                },
            );
        });

        // ── Боковая колонка: статистика и справка.
        cols[1].vertical(|ui| {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    label(ui, "ЖИВАЯ СТАТИСТИКА");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if running {
                            dot(ui, JADE, 7.0);
                        } else {
                            dot(ui, TEXT_FAINT, 7.0);
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(if running { "идёт" } else { "пауза" })
                                .size(10.0)
                                .color(TEXT_FAINT),
                        );
                    });
                });
                ui.add_space(12.0);

                let s = &app.stats;
                stat_row(ui, "Пакеты", s.packets.to_string(), None);
                ui.add_space(9.0);
                stat_row(ui, "Нарезано", s.split.to_string(), None);
                ui.add_space(9.0);
                stat_row(ui, "DNS-запросов", s.dns.to_string(), None);
                ui.add_space(9.0);
                stat_row(ui, "Отброшено", s.dropped.to_string(), None);
                ui.add_space(13.0);

                let rect = ui.max_rect();
                ui.painter().hline(
                    rect.left()..=rect.right(),
                    rect.top(),
                    Stroke::new(1.0, hairline_soft()),
                );
                ui.add_space(13.0);

                stat_row(
                    ui,
                    "Время работы",
                    if running {
                        format!("{} с", s.uptime)
                    } else {
                        "—".to_string()
                    },
                    None,
                );
                ui.add_space(9.0);
                stat_row(
                    ui,
                    "Пакетов в секунду",
                    if running {
                        s.pps.to_string()
                    } else {
                        "—".to_string()
                    },
                    None,
                );
            });

            ui.add_space(14.0);

            card(ui, |ui| {
                label(ui, "КАК ЭТО РАБОТАЕТ");
                ui.add_space(12.0);
                let steps = [
                    ("DNS через DoH", "Запросы идут к Cloudflare, потому что обычный DNS режет имена."),
                    ("Разрез ClientHello", "Имя в TLS разрезается — сеть не видит домен целиком."),
                    ("Блокировка QUIC", "Браузер переходит на TCP, где обход работает."),
                ];
                for (i, (title, text)) in steps.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{:02}", i + 1))
                                .size(10.0)
                                .strong()
                                .color(JADE),
                        );
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(*title).size(11.5).strong().color(TEXT));
                            ui.label(RichText::new(*text).size(10.5).color(TEXT_DIM));
                        });
                    });
                    if i + 1 < steps.len() {
                        ui.add_space(11.0);
                    }
                }
            });
        });
    });

    // ── Быстрая проверка сайта.
    ui.add_space(16.0);
    card(ui, |ui| {
        label(ui, "ПРОВЕРКА САЙТА");
        ui.add_space(5.0);
        ui.label(
            RichText::new("Введите адрес — проверим, отвечает ли сайт через текущий маршрут.")
                .size(11.5)
                .color(TEXT_DIM),
        );
        ui.add_space(14.0);
        let mut go = false;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 170.0).max(160.0);
            ui.add_sized(
                [width, 42.0],
                egui::TextEdit::singleline(&mut app.service_url)
                    .hint_text("https://www.youtube.com/")
                    .font(egui::TextStyle::Body)
                    .frame(egui::Frame {
                        inner_margin: egui::Margin::symmetric(12, 8),
                        corner_radius: 12.0.into(),
                        fill: SURFACE_2,
                        stroke: Stroke::new(1.0, hairline()),
                        ..Default::default()
                    }),
            );
            ui.add_space(10.0);
            if primary_button(ui, "ПРОВЕРИТЬ", true, 42.0, 150.0).clicked() {
                go = true;
            }
        });
        if go {
            app.page = Page::Check;
            app.start_check();
        }
    });
}

fn check_page(ui: &mut egui::Ui, app: &mut App) {
    let mut run_check = false;

    card(ui, |ui| {
        label(ui, "ССЫЛКА ИЛИ ДОМЕН");
        ui.add_space(10.0);
        ui.add_sized(
            [ui.available_width(), 44.0],
            egui::TextEdit::singleline(&mut app.service_url)
                .hint_text("https://www.youtube.com/")
                .font(egui::TextStyle::Body)
                .frame(egui::Frame {
                    inner_margin: egui::Margin::symmetric(14, 10),
                    corner_radius: 12.0.into(),
                    fill: SURFACE_2,
                    stroke: Stroke::new(1.0, hairline()),
                    ..Default::default()
                }),
        );

        ui.add_space(14.0);
        label(ui, "БЫСТРЫЕ ССЫЛКИ");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for (name, url) in [
                ("YouTube", "https://www.youtube.com/"),
                ("Instagram", "https://www.instagram.com/"),
                ("VK", "https://vk.com/"),
                ("Discord", "https://discord.com/"),
            ] {
                let clicked = ui
                    .add(
                        egui::Button::new(RichText::new(name).size(11.0).color(TEXT_DIM))
                            .fill(SURFACE_2)
                            .stroke(Stroke::new(1.0, hairline()))
                            .corner_radius(14.0)
                            .min_size(egui::vec2(88.0, 30.0)),
                    )
                    .clicked();
                if clicked {
                    app.service_url = url.to_string();
                }
                ui.add_space(8.0);
            }
        });

        ui.add_space(18.0);
        let enabled = !app.check_running;
        let button_text = if app.check_running {
            "ПРОВЕРЯЕМ…"
        } else {
            "ПРОВЕРИТЬ САЙТ"
        };
        ui.horizontal(|ui| {
            ui.add_space(((ui.available_width() - 280.0) * 0.5).max(0.0));
            if primary_button(ui, button_text, enabled, 48.0, 280.0).clicked() {
                run_check = true;
            }
        });
        ui.add_space(9.0);
        ui.label(
            RichText::new(if app.engine.is_some() {
                "Проверка идёт через включённый обход"
            } else {
                "Обход выключен — проверка идёт напрямую"
            })
            .size(10.5)
            .color(TEXT_FAINT),
        );
    });
    if run_check {
        app.start_check();
    }

    if app.check_running {
        ui.add_space(16.0);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::hover());
                let p = ui.painter();
                p.circle_stroke(rect.center(), 11.0, Stroke::new(1.5, hairline()));
                let angle = app.time * 3.2;
                p.circle_filled(
                    rect.center() + egui::vec2(angle.cos() * 11.0, angle.sin() * 11.0),
                    2.6,
                    JADE,
                );
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Проверяем маршрут…")
                            .size(13.0)
                            .strong()
                            .color(TEXT),
                    );
                    ui.label(
                        RichText::new("Ищем адрес сайта и ждём ответа сервера.")
                            .size(10.5)
                            .color(TEXT_DIM),
                    );
                });
            });
        });
    }

    if let Some(report) = &app.check_report {
        ui.add_space(16.0);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                label(ui, "РЕЗУЛЬТАТ");
                ui.add_space(10.0);
                let (text, color) = if report.http_ok {
                    ("САЙТ ОТВЕТИЛ", JADE)
                } else if report.dns_ok {
                    ("ОТВЕТ НЕ ПОЛУЧЕН", AMBER)
                } else {
                    ("АДРЕС НЕ НАЙДЕН", RUST)
                };
                ui.label(RichText::new(text).size(10.0).strong().color(color));
            });
            ui.add_space(14.0);

            ui.columns(3, |cols| {
                let dns_detail = if report.dns_detail.is_empty() {
                    format!("{} мс", report.dns_ms)
                } else {
                    format!("{} · {} мс", report.dns_detail, report.dns_ms)
                };
                result_card(
                    &mut cols[0],
                    "ПОИСК АДРЕСА",
                    &dns_detail,
                    Some(report.dns_ok),
                    STEEL,
                );
                result_card(
                    &mut cols[1],
                    "ОТВЕТ САЙТА",
                    if report.http_detail.is_empty() {
                        "ответа пока нет"
                    } else {
                        &report.http_detail
                    },
                    Some(report.http_ok),
                    JADE,
                );
                let latency = if report.http_ms > 0 {
                    format!("{} мс", report.http_ms)
                } else {
                    "—".to_string()
                };
                result_card(
                    &mut cols[2],
                    "ВРЕМЯ ОТВЕТА",
                    &latency,
                    if report.http_ms > 0 {
                        Some(report.http_ok)
                    } else {
                        None
                    },
                    AMBER,
                );
            });

            ui.add_space(14.0);
            if !report.normalized_url.is_empty() {
                ui.label(
                    RichText::new(&report.normalized_url)
                        .size(10.5)
                        .color(TEXT_DIM),
                );
                ui.add_space(6.0);
            }
            ui.label(
                RichText::new("Даже 403 или 404 означает, что сайт ответил. Таймаут сам по себе не доказывает блокировку.")
                    .size(10.0)
                    .color(TEXT_FAINT),
            );
        });
    }
}

/// Карточка результата проверки.
fn result_card(ui: &mut egui::Ui, title: &str, detail: &str, state: Option<bool>, accent: Color32) {
    egui::Frame {
        inner_margin: egui::Margin::symmetric(14, 12),
        corner_radius: 12.0.into(),
        fill: SURFACE_2,
        stroke: Stroke::new(1.0, hairline_soft()),
        ..Default::default()
    }
    .show(ui, |ui| {
        ui.horizontal(|ui| {
            let tint = match state {
                Some(true) => JADE,
                Some(false) => RUST,
                None => TEXT_FAINT,
            };
            dot(ui, tint, 6.0);
            ui.add_space(7.0);
            ui.label(
                RichText::new(title)
                    .size(9.5)
                    .strong()
                    .color(TEXT_FAINT)
                    .extra_letter_spacing(1.0),
            );
        });
        ui.add_space(9.0);
        ui.label(RichText::new(detail).size(11.0).color(accent));
    });
}

fn settings_page(ui: &mut egui::Ui, cfg: &mut Config, path: &Path, editable: bool) {
    card(ui, |ui| {
        label(ui, "СТРАТЕГИЯ ОБХОДА");
        ui.add_space(12.0);
        ui.columns(3, |cols| {
            for (i, col) in cols.iter_mut().enumerate() {
                let strategy = Strategy::all()[i];
                let selected = cfg.strategy == strategy;
                let caption = match strategy {
                    Strategy::Frag => "РЕКОМЕНДУЕМЫЙ",
                    Strategy::Split2 => "АЛЬТЕРНАТИВНЫЙ",
                    Strategy::Off => "ОТКЛЮЧИТЬ",
                };
                let hint = match strategy {
                    Strategy::Frag => "ClientHello режется на части",
                    Strategy::Split2 => "Разрез точно по SNI",
                    Strategy::Off => "HTTPS не трогаем",
                };
                let fill = if selected { JADE_DARK } else { SURFACE_2 };
                let border = if selected {
                    Stroke::new(1.0, Color32::from_rgb(64, 118, 94))
                } else {
                    Stroke::new(1.0, hairline())
                };
                let width = col.available_width();
                let response = col.add_enabled(
                    editable,
                    egui::Button::new(
                        RichText::new(caption)
                            .size(9.5)
                            .strong()
                            .color(if selected { JADE } else { TEXT_FAINT })
                            .extra_letter_spacing(0.8),
                    )
                    .fill(fill)
                    .stroke(border)
                    .corner_radius(12.0)
                    .min_size(egui::vec2(width, 42.0)),
                );
                if response.clicked() {
                    cfg.strategy = strategy;
                    cfg.save(path);
                }
                col.add_space(5.0);
                col.add(egui::Label::new(RichText::new(hint).size(10.0).color(TEXT_FAINT)).wrap());
            }
        });
        ui.add_space(12.0);
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Рекомендуемый режим режет ClientHello на мелкие части — так домен не виден ни одному отдельному пакету.",
                )
                .size(10.5)
                .color(TEXT_DIM),
            )
            .wrap(),
        );
        if !editable {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Чтобы изменить настройки, сначала выключите обход.")
                    .size(11.0)
                    .color(AMBER),
            );
        }
    });

    ui.add_space(16.0);

    card(ui, |ui| {
        label(ui, "ДОПОЛНИТЕЛЬНО");
        ui.add_space(14.0);

        let mut changed = false;
        changed |= ui
            .add_enabled(
                editable,
                egui::Checkbox::new(
                    &mut cfg.block_quic,
                    RichText::new("Блокировать QUIC, чтобы браузер переходил на TCP")
                        .size(12.0)
                        .color(TEXT),
                ),
            )
            .changed();
        ui.add_space(9.0);
        changed |= ui
            .add_enabled(
                editable,
                egui::Checkbox::new(
                    &mut cfg.dns_doh,
                    RichText::new("Отправлять DNS-запросы через Cloudflare")
                        .size(12.0)
                        .color(TEXT),
                ),
            )
            .changed();

        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Размер фрагмента").size(12.0).color(TEXT));
            ui.add_space(12.0);
            if ui
                .add_enabled(
                    editable,
                    egui::Slider::new(&mut cfg.frag_size, 4..=128).text("байт"),
                )
                .changed()
            {
                changed = true;
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Пауза между частями").size(12.0).color(TEXT));
            ui.add_space(12.0);
            if ui
                .add_enabled(
                    editable,
                    egui::Slider::new(&mut cfg.split_delay_ms, 0..=100).text("мс"),
                )
                .changed()
            {
                changed = true;
            }
        });

        ui.add_space(16.0);
        ui.label(
            RichText::new("Ограничить обход доменами")
                .size(12.0)
                .color(TEXT),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new("Пусто — резать все HTTPS-соединения (надёжнее для капч и скриптов).")
                .size(10.5)
                .color(TEXT_FAINT),
        );
        ui.add_space(8.0);
        if ui
            .add_enabled(
                editable,
                egui::TextEdit::singleline(&mut cfg.sni_filter)
                    .hint_text("youtube.com, instagram.com …")
                    .desired_width(ui.available_width())
                    .font(egui::TextStyle::Body)
                    .frame(egui::Frame {
                        inner_margin: egui::Margin::symmetric(12, 8),
                        corner_radius: 12.0.into(),
                        fill: SURFACE_2,
                        stroke: Stroke::new(1.0, hairline()),
                        ..Default::default()
                    }),
            )
            .changed()
        {
            changed = true;
        }

        if changed {
            cfg.save(path);
        }
    });
}

fn about_page(ui: &mut egui::Ui) {
    card(ui, |ui| {
        label(ui, "ЧТО ДЕЛАЕТ");
        ui.add_space(10.0);
        ui.add(
            egui::Label::new(
                RichText::new(
                    "KVARCDPI помогает браузеру подключаться к сайтам, доступ к которым ограничивает сеть. Результат зависит от провайдера и может отличаться.",
                )
                .size(12.0)
                .color(TEXT),
            )
            .wrap(),
        );

        ui.add_space(18.0);
        label(ui, "ЭТО НЕ VPN");
        ui.add_space(10.0);
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Программа не скрывает IP и не шифрует весь интернет-трафик — она помогает только тем соединениям, которые сеть режет по имени сайта. Нужны права администратора, потому что работа идёт через драйвер перехвата пакетов.",
                )
                .size(11.5)
                .color(TEXT_DIM),
            )
            .wrap(),
        );

        ui.add_space(18.0);
        label(ui, "СЕТЕВЫЕ ЗАПРОСЫ");
        ui.add_space(10.0);
        ui.add(
            egui::Label::new(
                RichText::new(
                    "При включённой настройке DNS запросы сначала идут к Cloudflare, а при сбое — к резервным серверам. Проверка сайта отправляет запрос по введённому адресу. Приложение не отправляет разработчику отчёты и статистику.",
                )
                .size(11.5)
                .color(TEXT_DIM),
            )
            .wrap(),
        );

        ui.add_space(18.0);
        label(ui, "ПОДДЕРЖКА");
        ui.add_space(10.0);
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Если сайт не открылся сразу — перезапустите браузер: соединения, открытые до включения обхода, идут по старому маршруту.",
                )
                .size(11.5)
                .color(TEXT_DIM),
            )
            .wrap(),
        );
    });
}

// ─── Окно ─────────────────────────────────────────────────────────────────────

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        BG.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui.ctx().request_repaint_after(Duration::from_millis(16));
        let dt = ui.ctx().input(|i| i.stable_dt.min(0.1));
        self.poll(dt);
        let running = self.engine.is_some();

        let mut visuals = ui.visuals().clone();
        visuals.window_fill = BG;
        visuals.panel_fill = BG;
        visuals.override_text_color = Some(TEXT);
        visuals.widgets.noninteractive.bg_fill = SURFACE_2;
        visuals.widgets.inactive.bg_fill = SURFACE_2;
        visuals.widgets.hovered.bg_fill = SURFACE_3;
        visuals.widgets.active.bg_fill = SURFACE_3;
        visuals.widgets.open.bg_fill = SURFACE_2;
        ui.ctx().set_visuals(visuals);

        egui::Frame {
            inner_margin: egui::Margin::symmetric(0, 0),
            fill: BG,
            ..Default::default()
        }
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                // ── Боковая колонка: фиксированная ширина.
                ui.allocate_ui_with_layout(
                    egui::vec2(RAIL_WIDTH, ui.available_height()),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.add_space(22.0);
                        ui.horizontal(|ui| {
                            ui.add_space(20.0);
                            let (logo, _) = ui
                                .allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
                            draw_logo(ui, logo.center(), 34.0, &self.logo_texture);
                            ui.add_space(10.0);
                            ui.label(RichText::new("KVARCDPI").size(16.0).strong().color(TEXT));
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.add_space(64.0);
                            ui.label(
                                RichText::new("ОБХОД ДОСТУПА")
                                    .size(8.5)
                                    .strong()
                                    .color(TEXT_FAINT)
                                    .extra_letter_spacing(1.6),
                            );
                        });
                        ui.add_space(22.0);

                        for (page, title) in [
                            (Page::Overview, "Главная"),
                            (Page::Check, "Проверка сайта"),
                            (Page::Settings, "Настройки"),
                            (Page::About, "О программе"),
                        ] {
                            if nav_item(ui, title, self.page == page) {
                                self.page = page;
                            }
                            ui.add_space(3.0);
                        }

                        // Статус прижат к низу колонки.
                        let spare = (ui.available_height() - 74.0).max(0.0);
                        ui.add_space(spare);

                        let rail_width = RAIL_WIDTH - 40.0;
                        ui.horizontal(|ui| {
                            ui.add_space(20.0);
                            let rect = ui.max_rect();
                            ui.painter().hline(
                                rect.left()..=(rect.left() + rail_width),
                                rect.top(),
                                Stroke::new(1.0, hairline_soft()),
                            );
                        });
                        ui.add_space(16.0);
                        ui.horizontal(|ui| {
                            ui.add_space(20.0);
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            let color = if running { JADE } else { TEXT_FAINT };
                            ui.painter().circle_filled(rect.center(), 4.0, color);
                            ui.add_space(9.0);
                            ui.label(
                                RichText::new(if running {
                                    "Обход включён"
                                } else {
                                    "Обход выключен"
                                })
                                .size(11.5)
                                .color(if running {
                                    TEXT
                                } else {
                                    TEXT_DIM
                                }),
                            );
                        });
                        ui.add_space(5.0);
                        ui.horizontal(|ui| {
                            ui.add_space(20.0);
                            ui.label(
                                RichText::new(if running {
                                    format!("работает {} с", self.stats.uptime)
                                } else {
                                    "нажмите «Включить обход»".to_string()
                                })
                                .size(10.0)
                                .color(TEXT_FAINT),
                            );
                        });
                    },
                );

                // Разделитель колонок.
                let (sep, _) = ui.allocate_exact_size(
                    egui::vec2(1.0, ui.available_height()),
                    egui::Sense::hover(),
                );
                ui.painter().vline(
                    sep.center().x,
                    sep.top()..=sep.bottom(),
                    Stroke::new(1.0, hairline_soft()),
                );

                // ── Содержимое: колонка ограниченной ширины, по центру.
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                            let width = ui.available_width().min(CONTENT_MAX);
                            ui.allocate_ui_with_layout(
                                egui::vec2(width, ui.available_height()),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.add_space(26.0);
                                    ui.label(
                                        RichText::new(self.page.title())
                                            .size(21.0)
                                            .strong()
                                            .color(TEXT),
                                    );
                                    ui.add_space(3.0);
                                    ui.label(
                                        RichText::new(self.page.subtitle())
                                            .size(11.5)
                                            .color(TEXT_FAINT),
                                    );
                                    ui.add_space(20.0);

                                    match self.page {
                                        Page::Overview => overview_page(ui, self, running),
                                        Page::Check => check_page(ui, self),
                                        Page::Settings => settings_page(
                                            ui,
                                            &mut self.cfg,
                                            &self.config_path,
                                            !running,
                                        ),
                                        Page::About => about_page(ui),
                                    }
                                    ui.add_space(28.0);
                                },
                            );
                        });
                    });
            });
        });
    }
}

fn main() {
    unsafe {
        if !is_admin() {
            elevate();
            return;
        }
        if !single_instance() {
            return;
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([980.0, 720.0])
            .with_min_inner_size([860.0, 620.0])
            .with_decorations(true)
            .with_icon(egui::IconData {
                rgba: include_bytes!("../assets/kvarcdpi_logo_256.rgba").to_vec(),
                width: 256,
                height: 256,
            }),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "KVARCDPI",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(App::new(&cc.egui_ctx)))
        }),
    );
}

/// Именованный мьютекс не даёт запустить вторую копию движока.
/// Хендл намеренно не закрывается — живёт до выхода процесса.
unsafe fn single_instance() -> bool {
    let name: Vec<u16> = "DpiBypassSingleInstance\0".encode_utf16().collect();
    let handle = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
    handle.is_null() || GetLastError() != ERROR_ALREADY_EXISTS
}

unsafe fn is_admin() -> bool {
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

unsafe fn elevate() {
    let Ok(exe) = env::current_exe() else {
        return;
    };
    let mut path: Vec<u16> = exe.to_string_lossy().encode_utf16().collect();
    path.push(0);
    let mut verb: Vec<u16> = "runas".encode_utf16().collect();
    verb.push(0);
    let joined = env::args().skip(1).collect::<Vec<_>>().join(" ");
    let mut args: Vec<u16> = joined.encode_utf16().collect();
    args.push(0);
    let params = if joined.is_empty() {
        std::ptr::null()
    } else {
        args.as_ptr()
    };
    ShellExecuteW(
        std::ptr::null_mut(),
        verb.as_ptr(),
        path.as_ptr(),
        params,
        std::ptr::null(),
        1,
    );
}
