<p align="center">
  <img src="nolux/assets/nolux.png" alt="Nolux" width="96" height="96" />
</p>

<h1 align="center">Nolux · 零光</h1>

<p align="center">
  A 0-nit HDR / EDR OLED screensaver for Windows and macOS, written in Rust with <a href="https://github.com/KevinWang15/gpui">GPUI</a>.<br/>
  <a href="https://github.com/KevinWang15/nolux/releases/latest">Download latest release</a> (Windows x64 &middot; macOS Universal, signed &amp; notarized)
</p>

OLED and Mini-LED displays keep glowing behind standard SDR black windows on an HDR desktop, while deep monitor sleep drops HDMI/DisplayPort links and disrupts multi-monitor layouts, audio devices, and KVM switches. Nolux keeps the display signal alive while driving every connected screen to protocol-level 0-nit black, then wakes on input.

| | |
|---|---|
| **Eclipse Dial & 0-nit blackout**: live countdown, hover totality preview, instant 0-nit black & wake<br>![Eclipse Dial and blackout](docs/demo/eclipse-dial.gif) | **Thresholds & pause**: preset pills, custom seconds (`1–86400`), and one-click pause/resume<br>![Thresholds and pause](docs/demo/timeout-controls.gif) |
| **Languages**: live switching between English, 中文, and 日本語 with native regional fonts<br>![Languages](docs/demo/languages.gif) | **Admin mode (Windows)**: `Win+L` lock-screen service, display-signal lock policy & two-click downgrade<br>![Admin mode](docs/demo/admin-mode.gif) |

These are recorded from the real app via `demo/capture_windows.ps1` and `demo/encode_gifs.py` (see [Demo recordings](#demo-recordings)).

## Behavior

- **Idle countdown**: choose a preset (`1`, `3`, `5`, `10` min) or any custom threshold in seconds (`1–86400`), pause/resume automatic blackout, or trigger blackout immediately.
- **Wake handling**: a 0.5 s grace period after entering blackout ignores accidental cursor movement; subsequent mouse or keyboard input exits blackout and returns focus to the previously active window without reopening a hidden dashboard.
- **Displays & window ordering**: updates automatically when monitors are added, removed, or rearranged while running, and keeps blackout surfaces above floating topmost windows and system chrome.
- **Tray & login startup**: lives in the Windows system tray or macOS Menu Bar, and starts hidden in the tray when launched at login (`--autostart`).
- **Languages**: English (default), 简体中文, and 日本語 from the title-bar menu. Dashboard copy, status notices, tray/Menu Bar items, and dialogs update live using native regional fonts (`Segoe UI` / `Microsoft YaHei UI` / `Yu Gothic UI` on Windows; `Helvetica Neue` / `PingFang SC` / `Hiragino Sans` on macOS).

## Platform details

### Windows

- **HDR10 (`ST 2084`) output**: renders `R10G10B10A2_UNORM` with `DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020` per connected display, falling back to SDR or WARP automatically when HDR10 is unavailable.
- **Standard mode (default)**: runs unelevated with desktop 0-nit blackout, fullscreen game and video suppression (`SHQueryUserNotificationState`), `HKCU\Run` login autostart, and system tray controls.
- **Admin mode (optional)**: one-click UAC elevation installs the `LocalSystem` lock service (`NoluxService`) and moves login autostart to an elevated Scheduled Task. Adds:
  - **`Win+L` lock-screen protection**: spawns a `TokenUIAccess` DXGI HDR10 worker that tracks both the Lock Screen (`WinSta0\Default`) and Sign-In (`WinSta0\Winlogon`) desktops.
  - **Keep display signal on lock**: sets the AC lock-screen display-off timeout (`VIDEOCONLOCK`) to never while enabled so 0-nit black replaces display sleep, and restores the prior system value when disabled or downgraded.
  - **Windowed video suppression**: background `powercfg /requests` polling pauses countdown while a windowed video holds a display request.
- **Returning to Standard mode**: guarded by a two-click confirmation; removes `NoluxService`, restores `VIDEOCONLOCK`, moves autostart back to `HKCU\Run`, and relaunches unelevated.

### macOS

- **Metal EDR & backlight control**: renders fullscreen `CAMetalLayer` surfaces (`RGBA16Float`, `wantsExtendedDynamicRangeContent = true`, `kCGColorSpaceExtendedLinearSRGB`) at shielding window level across all displays and fullscreen Spaces, with optional hardware backlight turn-off (`DisplayServices.framework`) for non-HDR built-in panels (restored on wake or process exit).
- **Global blackout hotkey (`⌃⌘W`)**: registered via Carbon `RegisterEventHotKey` for immediate 0-nit blackout from any app. macOS restricts third-party apps from drawing over the system Lock Screen (`⌃⌘Q`), so `⌃⌘W` handles quick blackout while leaving `⌃⌘Q` to macOS.
- **Permissions & suppression**: runs as a standard user with no Accessibility, Input Monitoring, or Screen Recording permissions required. Holds an IOKit display wake assertion during monitoring (`IOPMAssertionCreateWithName`) and pauses countdown whenever another app holds a display sleep assertion (`IOPMCopyAssertionsByProcess`).
- **Menu Bar & login startup**: monochrome template icon in the Menu Bar with status and pause controls, plus standard-user LaunchAgent (`~/Library/LaunchAgents/com.nolux.app.plist`).

## Configuration

Settings are stored in `nolux.ini`:

- **Windows**: `nolux.ini` next to `Nolux.exe`
- **macOS**: `~/Library/Application Support/Nolux/nolux.ini`

```ini
timeout_seconds=180
paused=0
admin_mode=0
keep_display_on_lock=1
language=en
```

`language` accepts `en`, `zh`, and `ja` (or `jp`).

## Layout

```text
.
├── .github/workflows/ci.yml   # Windows x64 + macOS Universal CI, notarization & Releases
├── packaging/macos/           # Info.plist, DMG background (SVG/PNG + layout), G2 CA, bundle & notary scripts
├── demo/                      # Windows demo capture script and GIF encoder
├── docs/demo/                 # Recorded README GIFs
├── nolux/                     # Main Rust crate (binary: Nolux)
│   ├── src/
│   │   ├── main.rs            # Entry point delegating to platform::entry_point()
│   │   ├── i18n/              # Locale enum, typed string catalog, en/zh/ja tables
│   │   ├── app/               # GPUI bootstrap, dashboard state, window sizing, notices, theme, views
│   │   ├── state.rs           # Idle countdown, wake grace, and suppression state machine
│   │   ├── config.rs          # Cross-platform nolux.ini persistence
│   │   └── platform/
│   │       ├── windows/       # DXGI HDR10, input hooks, LocalSystem lock service, power policy, tray
│   │       └── macos/         # Metal EDR, DisplayServices, Carbon ⌃⌘W hotkey, IOKit, NSStatusItem
│   ├── assets/                # App icons (SVG/PNG/ICO) and macOS Menu Bar template glyph
│   ├── tools/                 # Packaging, icon generation, and PE manifest verification
│   └── MACOS_HANDOVER.md      # macOS runtime and EDR verification checklist
└── third_party/
    └── gpui-src/              # Vendored GPUI fork
```

## Building

### Windows

```bash
cd nolux

# Native Windows (MSVC)
cargo build --release

# Cross-compile from Linux (MinGW-w64)
cargo build --release --target x86_64-pc-windows-gnu
```

### macOS

Requires Xcode Command Line Tools (and the Metal toolchain via `xcodebuild -downloadComponent MetalToolchain` if `xcrun metal` is missing).

```bash
cd nolux
cargo test
cargo build --release

# Build dist/Nolux.app with generated Nolux.icns
./tools/package_macos.sh
```

See [nolux/MACOS_HANDOVER.md](nolux/MACOS_HANDOVER.md) for the macOS runtime verification checklist.

### Demo recordings

The GIFs in `docs/demo/` are captured from the real Windows binary:

1. Run `demo/capture_windows.ps1` inside an interactive Windows desktop session (`-Scene std` unelevated for Standard mode scenes, `-Scene admin-mode` elevated for Admin mode).
2. Run `python3 demo/encode_gifs.py <raw_dir>` (requires `ffmpeg` and Python 3 with `Pillow`) to composite the cursor and captions, deduplicate static frames, and encode the palette-optimized GIFs into `docs/demo/`.

## CI & releases

[`.github/workflows/ci.yml`](.github/workflows/ci.yml) runs on pushes to `main`, pull requests, `v*` tags, and manual `workflow_dispatch`:

- **Windows (x64)**: `cargo test --locked`, `cargo build --release --locked`, and `tools/check_pe.py` (`asInvoker` manifest check).
- **macOS (Universal)**: runs `cargo test --locked`, builds `arm64` and `x86_64`, and packages a universal `Nolux.app` with `packaging/macos/package.sh`.
- **Signing, notarization & release**: on `v*` tags (matching `nolux/Cargo.toml`) or manual dispatch (`notarize_macos` / `publish_release`), signs and notarizes `Nolux-macos.zip` and `Nolux-macos.dmg` via the `macos-signing` GitHub Environment and publishes `Nolux-<version>-macos-universal.dmg`, `Nolux-<version>-macos-universal.zip`, `Nolux-<version>-windows-x64.exe`, and `SHA256SUMS.txt`.

## License

MIT © [Ke Wang](mailto:me@ke.wang). Vendored GPUI sources under `third_party/gpui-src/` retain their respective licenses (see `third_party/gpui-src/LICENSE-APACHE`).
