# Changelog / История изменений

All notable changes to this project are documented here.

## [1.2.0] - 2026-11-29

### Changed
- Full KVARCDPI branding: executable, install directory, archive, log file, config header, user agents, internal crate names and diagnostics now use `kvarcdpi` names instead of `dpi-bypass`.
- Hosts cleanup and uninstaller still remove legacy `dpi-bypass` markers, directories and shortcuts from older versions.
- Installer keeps the KVARCDPI icon and launches the app after installation.

## [1.1.0] - 2026-11-29

### Added
- Sidebar navigation and redesigned professional UI: jade/stone palette, page headers, hairline dividers, calmer cards and a restrained primary button.
- IPv6 DNS query interception (UDP/53 over IPv6) so dual-stack resolvers are not left unanswered.
- Packaging and verification scripts in `tools/`: `package.ps1`, `verify.ps1`, `check-dns.ps1`, `final-check.ps1`, `shot.ps1`, `shots.ps1`.

### Changed
- `Strategy::from_str` renamed to `Strategy::parse`; unknown values fall back to the recommended strategy.
- Release archive is now built by `tools/package.ps1`, which refreshes `dist/`, the ZIP and `SHA256SUMS.txt` together.
- General formatting and clippy cleanup across the workspace; workspace `authors` field removed.

### Fixed
- Legacy `hosts` block removal now handles multiple marked blocks instead of only the first one.
- Frozen `faddr` bindings in fake-hello send paths.

## [1.0.0] - 2026-11-28

### Added
- KVARCDPI branding, custom icon and multi-page interface (Overview / Check / Settings / About).
- Rotating crystal orbit: the crystal itself is static, a dotted white orbit rotates around it.
- Site-check page with arbitrary URL/domain and quick chips (YouTube, Instagram, Discord, VK).
- DNS-over-HTTPS with `1.1.1.1` and `1.0.0.1` upstreams, UDP fallback, AAAA suppression and caching.
- Reverse-order TLS ClientHello fragmentation (`frag`, `split2`) with TCP stream accumulation.
- Continuous animation repaint; no mouse movement required.
- Windows elevation (UAC), single-instance mutex, installer/uninstaller scripts.
- Repository documentation: LICENSE, THIRD_PARTY_NOTICES, SECURITY, CONTRIBUTING, README.en.

### Changed
- Disable is now instant: heavy shutdown work runs in a background thread.
- Disable no longer blocks websites or modifies `hosts` by itself.
- Default strategy: `frag`, fragment size 40, empty `sni_filter` (all HTTPS).
- Config format version 2; older configs are ignored.

### Fixed
- ClientHello accumulation with retransmits, overlaps and out-of-order segments.
- Calculator/checksum-free pass-through of regular traffic to avoid video slowdowns.
- Cyrillic launcher filenames that broke the installer on some systems; ASCII `install.bat` / `install.vbs`.
- Stale installer artefacts: `dist` and release ZIP must be rebuilt after each source change.

## Known limitations
- Windows 10/11 x64 only; administrator rights required.
- Effectiveness depends on the ISP's DPI implementation. No guarantee of access.
- Antivirus software may flag WinDivert as a potentially unwanted program.

Format inspired by [Keep a Changelog](https://keepachangelog.com/).
