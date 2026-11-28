# Changelog / История изменений

All notable changes to this project are documented here.

## Unreleased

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
