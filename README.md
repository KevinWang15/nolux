<p align="center">
  <img src="nolux/assets/nolux.png" alt="Nolux Logo" width="112" height="112" />
</p>

<h1 align="center">Nolux · 零光</h1>

<p align="center">
  <strong>True 0-nit HDR / EDR OLED screensaver for Windows and macOS.</strong><br/>
  Built with Rust, Direct3D 11 / DXGI HDR10, Apple Metal EDR, and GPUI.
</p>

---

## Why Nolux?

Modern OLED and Mini-LED displays keep glowing when a standard SDR "black" window is stretched over an HDR desktop, or force monitors into deep sleep (breaking multi-monitor layouts, audio devices, and KVM/DisplayPort handshakes). **Nolux** keeps the display signal alive while driving every connected screen to protocol-level **0 nit** pure black—turning OLED pixels completely off—and wakes instantaneously on any mouse or keyboard input without popping its window in your face.

## Features

### Windows
- **Protocol-Level 0-nit HDR10 (`ST 2084`)**: Renders `R10G10B10A2_UNORM` + `DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020` directly across every connected monitor (with automatic SDR fallback and WARP fallback).
- **Optional Admin Mode (Zero-Friction Standard Mode by Default)**:
  - **Standard Mode (No Admin / No UAC)**: Desktop 0-nit blackout, fullscreen game/video suppression (`SHQueryUserNotificationState`), `HKCU\Run` login autostart, system tray integration.
  - **Admin Full Mode (One-Click Permanent Upgrade)**: Elevates once via UAC, installs and starts the `LocalSystem` lock-screen service (`NoluxService`), migrates autostart to an elevated Scheduled Task (zero UAC on login), and cleanly terminates all lingering non-admin processes. Unlocks:
    - **`Win+L` Lock-Screen 0-nit Protection**: Spawns an isolated Win32 + DXGI HDR10 worker with `TokenUIAccess = 1` that tracks whichever locked desktop is active (`WinSta0\Default` Lock Screen Curtain and `WinSta0\Winlogon` Sign-In screen)—no legacy `.scr` screensaver hacks.
    - **Keep Display Signal on Lock**: Optionally overrides Windows' hidden 60-second AC `VIDEOCONLOCK` timeout (queried via `powercfg /qh`) while active and restores your original system value when disabled or uninstalled.
    - **Windowed Video Suppression**: Background non-blocking `powercfg /requests` detection so windowed videos never trigger blackout.
  - **Safe Downgrade**: Two-click confirmation cleanly uninstalls `NoluxService`, restores `VIDEOCONLOCK`, migrates autostart back to `HKCU\Run`, and relaunches as a standard user.
- **Unobtrusive Wake Behavior**: Waking from blackout never forces the dashboard open if it was hidden in the tray, and restores your previously active foreground window seamlessly.

### Languages
- **English (default), 简体中文, 日本語**: switch instantly from the title-bar language dropdown menu. Every surface (dashboard, status notices, tray / Menu Bar menu, native error dialogs) re-translates live, and each locale renders in its native UI font (Segoe UI / Microsoft YaHei UI / Yu Gothic UI on Windows; Helvetica Neue / PingFang SC / Hiragino Sans on macOS). The choice persists as `language=en|zh|ja` in `nolux.ini`.

### macOS
- **Linear 0-nit Metal EDR + Hardware Backlight Off**: Fullscreen `CAMetalLayer` (`RGBA16Float`, `wantsExtendedDynamicRangeContent = true`, `kCGColorSpaceExtendedLinearSRGB`) across all displays—covering Menu Bar, Dock, notch, and fullscreen Spaces—plus optional hardware backlight turn-off (`DisplayServices.framework`) for non-HDR built-in panels with automatic restoration on wake or `SIGTERM`/`SIGINT`.
- **Zero Admin / Zero TCC Permissions**: Requires no root/Admin privileges, no Accessibility permission, no Input Monitoring permission, and no Screen Recording permission.
- **Global Blackout Hotkey (`⌃⌘W`)**: Registered via Carbon `RegisterEventHotKey`. Because modern macOS prevents third-party apps from drawing over the system Lock Screen (`⌃⌘Q`), Nolux offers `⌃⌘W` for instant 0-nit blackout from any app while leaving `⌃⌘Q` cleanly to macOS.
- **Native IOKit Suppression**: Keeps the display awake during normal monitoring (`IOPMAssertionCreateWithName`) and automatically pauses countdown when another app (video player, game, browser) holds a display sleep assertion (`IOPMCopyAssertionsByProcess`).
- **Native Menu Bar Integration & Autostart**: Monochrome eclipse template glyph (`18×18 pt`, adapts to Light & Dark Menu Bar), dynamic status/pause menu, and standard-user `~/Library/LaunchAgents/com.nolux.app.plist`.

## Repository Layout

```text
.
├── .github/workflows/ci.yml     # Windows x64 + macOS Universal CI, Apple notarization & Release
├── packaging/macos/             # Info.plist, Developer ID G2 CA, universal bundle & notary scripts
├── nolux/                       # Main Rust application crate (binary: Nolux)
│   ├── src/
│   │   ├── main.rs              # Thin entry delegating to platform::entry_point()
│   │   ├── i18n/                # Leaf module: Locale, typed string catalog, en/zh/ja tables
│   │   ├── app/
│   │   │   ├── mod.rs           # GPUI app bootstrap (window, theme, tray)
│   │   │   ├── dashboard.rs     # Dashboard model: tick loop, blackout lifecycle, actions
│   │   │   ├── notice.rs        # Semantic status-bar events, localized at render time
│   │   │   ├── labels.rs        # Domain state -> localized text (output, power, phase)
│   │   │   ├── window_fit.rs    # Zero-flash content-fitted window height
│   │   │   ├── theme.rs         # Obsidian & emerald palette, per-locale font
│   │   │   └── view.rs          # Dashboard GPUI view builders and Render impl
│   │   ├── state.rs             # Shared idle/countdown & suppression state machine
│   │   ├── config.rs            # Cross-platform INI configuration
│   │   └── platform/
│   │       ├── mod.rs           # Shared platform types & cfg re-exports
│   │       ├── error.rs         # Typed PlatformError (kind + untranslated detail)
│   │       ├── windows/         # DXGI HDR10, hooks, LocalSystem lock service, power policy, tray
│   │       └── macos/           # Metal EDR, DisplayServices, Carbon ⌃⌘W hotkey, IOKit, NSStatusItem
│   ├── assets/                  # Total Eclipse PNG/ICO & macOS Menu Bar template glyph
│   ├── tools/                   # Packaging, icon generation, and PE import checks
│   └── MACOS_HANDOVER.md        # macOS verification & testing checklist
└── third_party/
    └── gpui-src/                # Vendored GPUI component/framework fork
```

## Building

### Windows (Native or Linux Cross-Compile)

```bash
cd nolux

# Native Windows build
cargo build --release

# Or cross-compile from Linux with MinGW-w64
cargo build --release --target x86_64-pc-windows-gnu
```

Package the standalone Windows binary and reproducible source archive:

```bash
python3 tools/package.py
```

### macOS (Apple Silicon / Intel, requires Xcode Command Line Tools)

```bash
cd nolux
cargo test
cargo build --release

# Assemble standalone dist/Nolux.app bundle with auto-generated Nolux.icns
./tools/package_macos.sh
```

See [nolux/MACOS_HANDOVER.md](nolux/MACOS_HANDOVER.md) for the full macOS runtime & HDR verification checklist.

## CI, macOS Notarization & Releases

[`.github/workflows/ci.yml`](.github/workflows/ci.yml) runs on every push to `main`, pull request, `v*` tag, or manual `workflow_dispatch`:

- **Windows (x64):** `cargo test --locked`, `cargo build --release --locked`, and `tools/check_pe.py` verification (`level="asInvoker"`).
- **macOS (Universal — `arm64` + `x86_64`):** installs the Xcode Metal toolchain if needed, runs `cargo test --locked`, builds both architectures, and packages a universal `Nolux.app` via `packaging/macos/package.sh`.
- **Developer ID Signing & Apple Notarization:** runs automatically on `v*` tags (matching `nolux/Cargo.toml`) or via manual `workflow_dispatch` on `main` (`notarize_macos` / `publish_release`), using the `macos-signing` GitHub Environment (`MAC_CERTIFICATE_P12`, `MAC_CERTIFICATE_PASSWORD`, `MAC_NOTARY_APPLE_ID`, `MAC_NOTARY_APP_PASSWORD`, `MAC_TEAM_ID`). Signs, notarizes, staples, and Gatekeeper-verifies both `Nolux-macos.zip` and `Nolux-macos.dmg`.
- **GitHub Release:** publishes `Nolux-<version>-macos-universal.dmg`, `Nolux-<version>-macos-universal.zip`, `Nolux-<version>-windows-x64.exe`, and `SHA256SUMS.txt`.

## License

MIT © [Ke Wang](mailto:me@ke.wang). Third-party GPUI sources under `third_party/gpui-src/` retain their respective licenses (see `third_party/gpui-src/LICENSE-APACHE`).
