# Third-party notices / Сторонние компоненты

KVARCDPI incorporates or distributes the following third-party components.

| Component | License | Purpose |
|---|---|---|
| [WinDivert 2.2.2](https://github.com/basil00/Divert) | LGPL-3.0 | Windows kernel driver and user-mode DLL for packet interception. Full license: `LICENSES/WinDivert-LGPL-3.0.txt`. Official source: https://github.com/basil00/Divert |
| `windivert-sys` | LGPL-3.0 | Raw Rust FFI bindings for WinDivert |
| [egui / eframe](https://github.com/emilk/egui) | MIT OR Apache-2.0 | Cross-platform immediate-mode GUI |
| [reqwest](https://github.com/seanmonstar/reqwest) | MIT OR Apache-2.0 | HTTPS client for DNS-over-HTTPS and site checks |
| [serde_json](https://github.com/serde-rs/json) | MIT OR Apache-2.0 | JSON parsing for DoH responses |
| [windows-sys](https://github.com/microsoft/windows-rs) | MIT OR Apache-2.0 | Windows API bindings for UAC elevation and mutex |
| Rust standard library | MIT OR Apache-2.0 | Runtime |

WinDivert is distributed in binary form (`WinDivert.dll`, `WinDivert64.sys`) next to
the executable. Its LGPL-3.0 license text is included in this repository and should
be included with any binary distribution. The corresponding source code is available
from the official project above.

No other third-party binary is bundled. Art assets in `crates/app/assets` belong to
this project unless stated otherwise.

---

# Уведомления о сторонних компонентах

KVARCDPI используетWinDivert (LGPL-3.0), egui/eframe, reqwest, serde_json и windows-sys.
Полный текст лицензии WinDivert лежит в `LICENSES/WinDivert-LGPL-3.0.txt`.
Исходники WinDivert: https://github.com/basil00/Divert
