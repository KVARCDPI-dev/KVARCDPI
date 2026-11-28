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
use eframe::egui::{self, Color32, RichText, Stroke};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
    System::Threading::CreateMutexW,
    UI::Shell::ShellExecuteW,
};

const BG: Color32 = Color32::from_rgb(10, 11, 10);
const CARD: Color32 = Color32::from_rgb(19, 21, 20);
const CARD_ALT: Color32 = Color32::from_rgb(27, 30, 28);
const BORDER: Color32 = Color32::from_rgb(49, 55, 51);
const TEXT: Color32 = Color32::from_rgb(242, 244, 239);
const MUTED: Color32 = Color32::from_rgb(153, 160, 152);
const CYAN: Color32 = Color32::from_rgb(164, 235, 189);
const MINT: Color32 = Color32::from_rgb(111, 216, 154);
const VIOLET: Color32 = Color32::from_rgb(190, 165, 229);
const GOLD: Color32 = Color32::from_rgb(238, 197, 126);
const RED: Color32 = Color32::from_rgb(241, 112, 117);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Overview,
    Check,
    Settings,
    About,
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

        Self {
            cfg,
            config_path,
            engine,
            status,
            time: 0.0,
            logo_texture,
            crystal_texture,
            page: Page::Overview,
            service_url: "https://www.youtube.com/".to_string(),
            check_rx: None,
            check_running: false,
            check_report: None,
        }
    }

    fn toggle(&mut self) {
        if self.engine.take().is_some() {
            self.status = "Обход выключен".to_string();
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
        self.time = (self.time + dt) % 10000.0;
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

    }
}

fn glass(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame {
        inner_margin: egui::Margin::same(20),
        corner_radius: 22.0.into(),
        fill: CARD,
        stroke: Stroke::new(1.0, BORDER),
        shadow: egui::Shadow {
            offset: [0, 8],
            blur: 20,
            spread: 0,
            color: Color32::from_black_alpha(100),
        },
        ..Default::default()
    }
    .show(ui, add);
}

fn pill_button(ui: &mut egui::Ui, label: &str, fill: Color32, width: f32, height: f32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(13.0).strong().color(TEXT))
            .fill(fill)
            .stroke(Stroke::new(1.0, Color32::from_white_alpha(50)))
            .corner_radius(height / 2.0)
            .min_size(egui::vec2(width, height)),
    )
}

fn nav_button(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    let fill = if selected { Color32::from_rgb(32, 54, 39) } else { CARD };
    let color = if selected { CYAN } else { MUTED };
    ui.add(
        egui::Button::new(RichText::new(label).size(11.0).strong().color(color))
            .fill(fill)
            .stroke(Stroke::new(1.0, if selected { Color32::from_rgb(75, 119, 83) } else { BORDER }))
            .corner_radius(16.0)
            .min_size(egui::vec2(94.0, 38.0)),
    )
}

fn draw_logo(ui: &mut egui::Ui, center: egui::Pos2, side: f32, texture: &egui::TextureHandle) {
    let rect = egui::Rect::from_center_size(center, egui::vec2(side, side));
    ui.painter().image(
        texture.id(),
        rect,
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        Color32::WHITE,
    );
}

fn draw_crystal(
    ui: &mut egui::Ui,
    center: egui::Pos2,
    side: f32,
    time: f32,
    active: bool,
    texture: &egui::TextureHandle,
) {
    let p = ui.painter();

    // Сам кристалл стоит неподвижно.
    let rect = egui::Rect::from_center_size(center, egui::vec2(side, side));
    p.image(
        texture.id(),
        rect,
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        Color32::WHITE,
    );

    // Вокруг — вращающаяся тонкая орбита из точек с бегущим бликом.
    let radius = side * 0.60;
    let speed = if active { 0.42 } else { 0.24 };
    let rotation = time * speed;

    p.circle_stroke(
        center,
        radius,
        Stroke::new(1.0, Color32::from_white_alpha(if active { 52 } else { 34 })),
    );
    p.circle_stroke(
        center,
        radius - 7.0,
        Stroke::new(1.0, Color32::from_white_alpha(14)),
    );

    const DOTS: usize = 40;
    for i in 0..DOTS {
        let base = i as f32 * std::f32::consts::TAU / DOTS as f32;
        let angle = base + rotation;
        // Яркая «голова» пробегает по орбите, остальные точки мерцают слабо.
        let head = (0.5 + 0.5 * base.cos()).powi(6);
        let shimmer = 0.5 + 0.5 * (base * 3.0 + rotation * 0.5).sin();
        let alpha = (28.0 + 175.0 * head + 22.0 * shimmer) as u8;
        let dot_radius = 1.4 + 1.5 * head;
        let r = radius + (base * 2.0).sin() * 2.0;
        p.circle_filled(
            center + egui::vec2(angle.cos() * r, angle.sin() * r),
            dot_radius,
            Color32::from_white_alpha(alpha),
        );
    }

    // Четыре маленьких ромба-метки по внешней орбите.
    for k in 0..4 {
        let angle = rotation * 0.6 + k as f32 * std::f32::consts::TAU / 4.0;
        let rr = radius + 12.0;
        let c = center + egui::vec2(angle.cos() * rr, angle.sin() * rr);
        p.circle_filled(c, 2.2, Color32::from_white_alpha(110));
        p.circle_stroke(c, 4.5, Stroke::new(1.0, Color32::from_white_alpha(48)));
    }
}

fn check_result_card(ui: &mut egui::Ui, title: &str, detail: &str, state: Option<bool>, accent: Color32) {
    glass(ui, |ui| {
        let (label, tint) = match state {
            Some(true) => ("ОТВЕЧАЕТ", MINT),
            Some(false) => ("НЕ ОТВЕТИЛ", RED),
            None => ("ОЖИДАЕТ", MUTED),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new("●").size(10.0).color(tint));
            ui.label(RichText::new(title).size(11.0).strong().color(TEXT));
        });
        ui.add_space(8.0);
        ui.label(RichText::new(label).size(10.0).strong().color(tint));
        ui.add_space(4.0);
        ui.label(RichText::new(detail).size(10.0).color(accent));
    });
}

fn small_chip(ui: &mut egui::Ui, label: &str) -> bool {
    ui.add(
        egui::Button::new(RichText::new(label).size(10.0).color(MUTED))
            .fill(CARD_ALT)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(14.0)
            .min_size(egui::vec2(82.0, 30.0)),
    )
    .clicked()
}

fn settings_page(ui: &mut egui::Ui, cfg: &mut Config, path: &Path, editable: bool) {
    page_heading(ui, "НАСТРОЙКИ", "Обычно можно оставить значения по умолчанию.");
    ui.add_space(12.0);
    glass(ui, |ui| {
        ui.label(RichText::new("СТРАТЕГИЯ ОБХОДА").size(10.0).strong().color(CYAN));
        ui.add_space(10.0);
        ui.columns(3, |cols| {
            for (i, col) in cols.iter_mut().enumerate() {
                let strategy = Strategy::all()[i];
                let selected = cfg.strategy == strategy;
                let label = match strategy {
                    Strategy::Frag => "РЕКОМЕНДУЕМЫЙ",
                    Strategy::Split2 => "АЛЬТЕРНАТИВНЫЙ",
                    Strategy::Off => "ОТКЛЮЧИТЬ",
                };
                let fill = if selected { Color32::from_rgb(34, 59, 40) } else { CARD_ALT };
                let width = col.available_width();
                let response = col.add_enabled(
                    editable,
                    egui::Button::new(RichText::new(label).size(10.0).strong().color(if selected { CYAN } else { MUTED }))
                        .fill(fill)
                        .stroke(Stroke::new(1.0, if selected { Color32::from_rgb(78, 130, 88) } else { BORDER }))
                        .corner_radius(16.0)
                        .min_size(egui::vec2(width, 48.0)),
                );
                if response.clicked() {
                    cfg.strategy = strategy;
                    cfg.save(path);
                }
            }
        });
        ui.add_space(12.0);
        ui.label(RichText::new("По умолчанию выбран рекомендуемый режим. Альтернативный можно попробовать, если сайты не открываются; «Отключить» не меняет HTTPS-соединения.").size(10.0).color(MUTED));
        if !editable {
            ui.add_space(8.0);
            ui.label(RichText::new("Сначала выключите обход, чтобы менять настройки.").size(11.0).color(GOLD));
        }
        ui.add_space(10.0);
        ui.collapsing(RichText::new("Дополнительные настройки").strong().color(TEXT), |ui| {
            if ui.add_enabled(editable, egui::Checkbox::new(&mut cfg.block_quic, RichText::new("Блокировать QUIC, чтобы браузер переходил на TCP").color(TEXT))).changed() {
                cfg.save(path);
            }
            if ui.add_enabled(editable, egui::Checkbox::new(&mut cfg.dns_doh, RichText::new("Отправлять DNS-запросы через Cloudflare").color(TEXT))).changed() {
                cfg.save(path);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Размер фрагмента").size(11.0).color(TEXT));
                if ui.add_enabled(editable, egui::Slider::new(&mut cfg.frag_size, 4..=128).text("байт")).changed() {
                    cfg.save(path);
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Пауза между частями").size(11.0).color(TEXT));
                if ui.add_enabled(editable, egui::Slider::new(&mut cfg.split_delay_ms, 0..=100).text("мс")).changed() {
                    cfg.save(path);
                }
            });
            ui.add_space(8.0);
            ui.label(RichText::new("Ограничить обход указанными доменами (пусто — все)").size(11.0).color(TEXT));
            if ui.add_enabled(editable, egui::TextEdit::singleline(&mut cfg.sni_filter)
                .hint_text("youtube.com, instagram.com …")
                .desired_width(ui.available_width())).changed() {
                cfg.save(path);
            }
        });
    });
}

fn page_heading(ui: &mut egui::Ui, eyebrow: &str, subtitle: &str) {
    ui.label(RichText::new(eyebrow).size(11.0).strong().color(CYAN));
    ui.add_space(4.0);
    ui.label(RichText::new(subtitle).size(13.0).color(MUTED));
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        BG.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui.ctx().request_repaint_after(Duration::from_millis(16));
        let dt = ui.ctx().input(|i| i.stable_dt.min(0.1));
        self.poll(dt);
        let running = self.engine.is_some();
        let time = self.time;

        let mut visuals = ui.visuals().clone();
        visuals.window_fill = BG;
        visuals.panel_fill = BG;
        visuals.override_text_color = Some(TEXT);
        visuals.widgets.noninteractive.bg_fill = CARD;
        visuals.widgets.inactive.bg_fill = CARD_ALT;
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(40, 45, 41);
        visuals.widgets.active.bg_fill = Color32::from_rgb(47, 74, 52);
        ui.ctx().set_visuals(visuals);

        egui::Frame {
            inner_margin: egui::Margin::symmetric(26, 22),
            fill: BG,
            ..Default::default()
        }
        .show(ui, |ui| {
            // Slow-moving aurora and ambient glow.
            let bounds = ui.available_rect_before_wrap();
            ui.painter().circle_filled(
                bounds.left_top() + egui::vec2(90.0 + (time * 0.32).sin() * 34.0, 28.0),
                230.0,
                Color32::from_rgba_unmultiplied(106, 170, 91, 10),
            );
            ui.painter().circle_filled(
                bounds.right_bottom() + egui::vec2(-20.0, -8.0 + (time * 0.27).cos() * 30.0),
                260.0,
                Color32::from_rgba_unmultiplied(155, 107, 135, 7),
            );

            // Brand + unmistakable page navigation.
            ui.horizontal(|ui| {
                let (logo, _) = ui.allocate_exact_size(egui::vec2(48.0, 48.0), egui::Sense::hover());
                draw_logo(ui, logo.center(), 48.0, &self.logo_texture);
                ui.vertical(|ui| {
                    ui.label(RichText::new("KVARCDPI").size(21.0).strong().color(TEXT));
                    ui.label(RichText::new("ОБХОД ДОСТУПА К САЙТАМ").size(9.0).strong().color(MUTED));
                });
                ui.add_space(22.0);
                if nav_button(ui, "ГЛАВНАЯ", self.page == Page::Overview).clicked() { self.page = Page::Overview; }
                if nav_button(ui, "ПРОВЕРКА", self.page == Page::Check).clicked() { self.page = Page::Check; }
                if nav_button(ui, "НАСТРОЙКИ", self.page == Page::Settings).clicked() { self.page = Page::Settings; }
                if nav_button(ui, "О ПРОГРАММЕ", self.page == Page::About).clicked() { self.page = Page::About; }
            });

            ui.add_space(18.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                match self.page {
                    Page::Overview => {
                        let mut toggle_now = false;
                        let status_text = self.status.clone();
                        glass(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("СОСТОЯНИЕ ОБХОДА").size(10.0).strong().color(CYAN));
                                ui.add_space(8.0);
                                let (crystal, _) = ui.allocate_exact_size(egui::vec2(250.0, 250.0), egui::Sense::hover());
                                draw_crystal(ui, crystal.center(), 238.0, time, running, &self.crystal_texture);
                                ui.add_space(2.0);
                                ui.label(RichText::new(if running { "Обход включён" } else { "Обход выключен" })
                                    .size(27.0).strong().color(TEXT));
                                ui.add_space(6.0);
                                let message = if running {
                                    "Новые подключения обрабатываются. Если браузер уже открыт — обновите страницу."
                                } else if status_text.starts_with("Ошибка") {
                                    status_text.as_str()
                                } else {
                                    "Нажмите кнопку ниже, чтобы попробовать открыть сайты, ограниченные сетью."
                                };
                                ui.label(RichText::new(message).size(12.0).color(MUTED));
                                ui.add_space(16.0);
                                let label = if running { "ВЫКЛЮЧИТЬ" } else { "ВКЛЮЧИТЬ ОБХОД" };
                                let fill = if running { Color32::from_rgb(105, 51, 55) } else { Color32::from_rgb(47, 112, 65) };
                                if pill_button(ui, label, fill, 280.0, 58.0).clicked() {
                                    toggle_now = true;
                                }
                                ui.add_space(8.0);
                                ui.label(RichText::new("Потребуются права администратора · выключить можно в любой момент")
                                    .size(10.0).color(MUTED));
                            });
                        });
                        if toggle_now { self.toggle(); }

                        ui.add_space(12.0);
                        glass(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(RichText::new("ПРОВЕРКА САЙТА").size(10.0).strong().color(CYAN));
                                    ui.add_space(4.0);
                                    ui.label(RichText::new("Введите адрес, чтобы проверить, отвечает ли сайт.").size(11.0).color(MUTED));
                                });
                                ui.add_space(ui.available_width() * 0.10);
                                if pill_button(ui, "ПРОВЕРИТЬ САЙТ  →", Color32::from_rgb(38, 42, 39), 210.0, 42.0).clicked() {
                                    self.page = Page::Check;
                                }
                            });
                        });
                    }
                    Page::Check => {
                        page_heading(ui, "ПРОВЕРКА САЙТА", "Введите ссылку или домен — проверим, отвечает ли сайт.");
                        ui.add_space(14.0);
                        let mut run_check = false;
                        glass(ui, |ui| {
                            ui.label(RichText::new("ССЫЛКА ИЛИ ДОМЕН").size(10.0).strong().color(CYAN));
                            ui.add_space(8.0);
                            egui::Frame {
                                inner_margin: egui::Margin::symmetric(14, 5),
                                corner_radius: 16.0.into(),
                                fill: Color32::from_rgb(12, 14, 13),
                                stroke: Stroke::new(1.0, BORDER),
                                ..Default::default()
                            }.show(ui, |ui| {
                                ui.add_sized(
                                    [ui.available_width(), 38.0],
                                    egui::TextEdit::singleline(&mut self.service_url)
                                        .hint_text("https://www.youtube.com/")
                                        .font(egui::TextStyle::Body)
                                        .frame(egui::Frame {
                                            fill: Color32::TRANSPARENT,
                                            stroke: Stroke::NONE,
                                            ..Default::default()
                                        }),
                                );
                            });
                            ui.add_space(10.0);
                            ui.label(RichText::new("БЫСТРЫЕ ССЫЛКИ").size(9.0).strong().color(MUTED));
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if small_chip(ui, "YouTube") { self.service_url = "https://www.youtube.com/".into(); }
                                if small_chip(ui, "Instagram") { self.service_url = "https://www.instagram.com/".into(); }
                                if small_chip(ui, "Discord") { self.service_url = "https://discord.com/".into(); }
                                if small_chip(ui, "VK") { self.service_url = "https://vk.com/".into(); }
                            });
                            ui.add_space(14.0);
                            ui.horizontal(|ui| {
                                ui.add_space(((ui.available_width() - 286.0) * 0.5).max(0.0));
                                let label = if self.check_running { "ПРОВЕРЯЕМ…" } else { "ПРОВЕРИТЬ САЙТ" };
                                if ui.add_enabled(!self.check_running, egui::Button::new(RichText::new(label).size(12.0).strong().color(TEXT))
                                    .fill(Color32::from_rgb(43, 105, 61))
                                    .stroke(Stroke::new(1.0, Color32::from_rgb(92, 151, 101)))
                                    .corner_radius(24.0)
                                    .min_size(egui::vec2(286.0, 50.0))).clicked() {
                                    run_check = true;
                                }
                            });
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.add_space(((ui.available_width() - 440.0) * 0.5).max(0.0));
                                let hint = if self.engine.is_some() { "Проверка использует включённый обход" } else { "Проверка идёт напрямую · обход выключен" };
                                ui.label(RichText::new(hint).size(10.0).color(MUTED));
                            });
                        });
                        if run_check { self.start_check(); }

                        if self.check_running {
                            ui.add_space(16.0);
                            glass(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
                                    let p = ui.painter();
                                    p.circle_stroke(rect.center(), 12.0, Stroke::new(2.0, BORDER));
                                    let angle = time * 4.0;
                                    let point = rect.center() + egui::vec2(angle.cos() * 12.0, angle.sin() * 12.0);
                                    p.circle_filled(point, 3.0, CYAN);
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new("Проверяем маршрут…").size(13.0).strong().color(TEXT));
                                    ui.label(RichText::new("Проверяем адрес сайта и ждём ответ сервера.").size(10.0).color(MUTED));
                                    });
                                });
                            });
                        }

                        if let Some(report) = &self.check_report {
                            ui.add_space(14.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("РЕЗУЛЬТАТ").size(10.0).strong().color(CYAN));
                                ui.add_space(8.0);
                                ui.label(RichText::new(if report.http_ok { "САЙТ ОТВЕТИЛ" } else { "ПРОВЕРКА ЗАВЕРШЕНА" })
                                    .size(10.0).strong().color(if report.http_ok { MINT } else { GOLD }));
                            });
                            ui.add_space(8.0);
                            ui.columns(3, |cols| {
                                let dns_detail = if report.dns_detail.is_empty() {
                                    format!("нет данных · {} мс", report.dns_ms)
                                } else {
                                    format!("{} · {} мс", report.dns_detail, report.dns_ms)
                                };
                                check_result_card(
                                    &mut cols[0], "ПОИСК АДРЕСА", &dns_detail,
                                    Some(report.dns_ok), CYAN,
                                );
                                check_result_card(
                                    &mut cols[1], "ОТВЕТ САЙТА", &if report.http_detail.is_empty() { "ответа пока нет".into() } else { report.http_detail.clone() },
                                    Some(report.http_ok), MINT,
                                );
                                let latency = if report.http_ok || report.http_ms > 0 { format!("{} мс", report.http_ms) } else { "—".to_string() };
                                check_result_card(&mut cols[2], "ВРЕМЯ ОТВЕТА", &latency,
                                    if report.http_ok || report.http_ms > 0 { Some(report.http_ok) } else { None }, VIOLET);
                            });
                            ui.add_space(6.0);
                            glass(ui, |ui| {
                                ui.label(RichText::new(if report.normalized_url.is_empty() { &report.http_detail } else { &report.normalized_url })
                                    .size(10.0).color(MUTED));
                                ui.add_space(4.0);
                                ui.label(RichText::new("Даже 403 или 404 означает, что сайт ответил. Таймаут сам по себе не доказывает блокировку.")
                                    .size(10.0).color(MUTED));
                            });
                        }
                    }
                    Page::Settings => {
                        settings_page(ui, &mut self.cfg, &self.config_path, self.engine.is_none());
                    }
                    Page::About => {
                        page_heading(ui, "О ПРОГРАММЕ", "Коротко о том, что делает KVARCDPI и чего от него ждать.");
                        ui.add_space(14.0);
                        glass(ui, |ui| {
                            ui.label(RichText::new("ЧТО ДЕЛАЕТ").size(10.0).strong().color(CYAN));
                            ui.add_space(8.0);
                            ui.label(RichText::new("Помогает браузеру подключаться к сайтам, доступ к которым ограничивает сеть. Результат зависит от провайдера и может отличаться.")
                                .size(12.0).color(TEXT));
                            ui.add_space(12.0);
                            ui.label(RichText::new("ЭТО НЕ VPN")
                                .size(10.0).strong().color(CYAN));
                            ui.add_space(12.0);
                            ui.label(RichText::new("Программа не скрывает IP и не шифрует весь интернет-трафик. Для работы нужны права администратора. После включения иногда нужно обновить страницу или перезапустить браузер.")
                                .size(11.0).color(TEXT));
                            ui.add_space(12.0);
                            ui.label(RichText::new("СЕТЕВЫЕ ЗАПРОСЫ")
                                .size(10.0).strong().color(CYAN));
                            ui.add_space(5.0);
                            ui.label(RichText::new("При включённой настройке DNS запросы сначала идут к Cloudflare, а при сбое — к резервным DNS-серверам. Проверка сайта отправляет запрос по введённому адресу. Приложение не отправляет разработчику отчёты или статистику.")
                                .size(11.0).color(MUTED));
                        });
                    }
                }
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
            .with_inner_size([900.0, 760.0])
            .with_min_inner_size([760.0, 620.0])
            .with_decorations(true)
            .with_transparent(true)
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

unsafe fn single_instance() -> bool {
    let name: Vec<u16> = "DpiBypassSingleInstance\0".encode_utf16().collect();
    let handle = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
    handle.is_null() || GetLastError() != ERROR_ALREADY_EXISTS
}

unsafe fn is_admin() -> bool {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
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
    let params = if joined.is_empty() { std::ptr::null() } else { args.as_ptr() };
    ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), path.as_ptr(), params, std::ptr::null(), 1);
}
