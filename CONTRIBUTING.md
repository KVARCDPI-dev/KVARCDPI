# Contributing / Участие в разработке

Thanks for considering a contribution.

## Development setup

- Windows 10/11 x64, administrator rights for running the app.
- Rust 1.83+ via [rustup](https://rustup.rs/).
- The repository vendors WinDivert 2.2.2 under `vendor/windivert-release/`; no separate download is needed.

```powershell
cargo build --release
cargo test --release -p dpi-core
```

Build output: `target/release/dpi-bypass.exe`. The build script copies `WinDivert.dll`
and `WinDivert64.sys` next to it.

## Before opening a pull request

1. Keep changes focused; describe what problem they solve.
2. Add or update tests in `crates/core` for parsing/framing changes.
3. Run `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets`.
4. Do not commit generated artefacts (`target/`, logs, ZIPs) — see `.gitignore`.
5. After changing code, rebuild `dist/dpi-bypass.exe` and the release ZIP manually;
   they are not updated automatically.

## Reporting bugs

Use GitHub Issues and include:

- Windows version and build, network adapter type (Wi-Fi/Ethernet/VPN).
- KVARCDPI version and config (`config.txt`).
- Browser and version.
- Expected vs actual behaviour, and whether `debug=true` in config produced a log
  (attach `dpi-bypass.log` only if you are comfortable sharing the domains it contains).

## Legal

By contributing you agree that your contribution is licensed under Apache-2.0,
the same license as the project. Do not add code that violates applicable law or
third-party licenses. See `THIRD_PARTY_NOTICES.md` for bundled components.
