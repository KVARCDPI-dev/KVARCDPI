# KVARCDPI

[Русский](README.md) · English · [Disclaimer](DISCLAIMER.md)

[⬇️ Download latest release](https://github.com/Master1277/KVARCDPI/releases/latest)

KVARCDPI is a Windows utility that attempts to bypass Deep Packet Inspection (DPI)
blocks by manipulating TLS handshakes and DNS resolution. It is a hobby project, not
a VPN: it does not encrypt your traffic or hide your IP address, and it cannot
guarantee access to any website.

## Quick start

1. Download the latest release ZIP and extract it.
2. Run `install.bat` as Administrator (UAC prompt → **Yes**). The installer places
   the app in `C:\Program Files\KVARCDPI` and creates desktop/Start menu shortcuts.
3. Launch **KVARCDPI**, confirm UAC, open the **Overview** tab and press **ENABLE BYPASS**.
4. Restart an already-open browser once, then open the site again.

Requirements: Windows 10/11 x64, administrator rights. Antivirus software may flag
WinDivert as a potentially unwanted program — this is expected; see the FAQ below.

## How it works

- Intercepts outbound UDP/53 and answers via DNS-over-HTTPS (`1.1.1.1`, `1.0.0.1`)
  with UDP fallback. AAAA queries get an empty NOERROR so browsers prefer IPv4.
- Reassembles TLS ClientHello across TCP segments, splits the SNI and sends the
  segments in reverse order (`frag` / `split2` strategies).
- Optionally drops QUIC (UDP/443) so browsers retry over TCP+TLS.
- All other packets pass through without checksum recalculation.

## FAQ

**Does it hide my IP / encrypt traffic?** No. It only alters how the TLS handshake
and DNS queries look to a DPI system.

**Why does Defender / my antivirus complain?** WinDivert is a kernel-level packet
driver. It is open source and LGPL-3.0 licensed, signed by its author, but some AV
products classify it as PUP. Add the install directory to your AV exclusions only if
you trust this binary.

**Windows says "Windows protected your PC".** The EXE is not code-signed (an EV
certificate is paid, this project does not use one). Click **More info → Run anyway**,
or right-click the downloaded ZIP → **Properties → Unblock → OK** before extracting.
A trusted signature would remove the warning; it cannot be obtained for free.

**Why does YouTube still load slowly?** Open it in a fresh tab after enabling the
bypass; existing connections were established before the engine started. Also make
sure no other VPN/proxy (for example Happ/xray) is active at the same time.

**Can I use it on Android?** Not this build. ByeDPIAndroid / ByeByeDPI is the
Android equivalent and uses `VpnService`.

## Legal and privacy

Use only on networks and websites you are authorised to access. Respect your ISP's
terms and local law. No warranty, no telemetry, no analytics. Debug logging is off
by default. See [LICENSE](LICENSE), [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)
and [SECURITY.md](SECURITY.md).

## Build from source

```powershell
cargo build --release
cargo test --release -p kvarcdpi-core
```

The build script copies `WinDivert.dll` and `WinDivert64.sys` from the vendored
WinDivert 2.2.2 release into `target/release`. Rebuild `dist/kvarcdpi.exe` and the
release ZIP manually after source changes.
