# Nolux v3.0 — macOS Testing & Verification Handover

This document is for the macOS agent taking over compilation, runtime verification, visual/HDR testing, and polish on an actual macOS machine.

---

## 1. Current State & What Was Already Verified (on Linux)

The codebase (`nolux`) has been refactored into a clean cross-platform architecture (`src/platform/windows/` and `src/platform/macos/`) sharing `src/state.rs`, `src/config.rs`, and the GPUI dashboard in `src/app/`, and rebranded to **Nolux** (`Nolux · 零光`) with the Total Eclipse icon (`assets/nolux.png`, `assets/nolux.ico`) and monochrome Menu Bar template glyph (`assets/nolux-menubar.png`).

The UI is localized (English default, 简体中文, 日本語) via `src/i18n/`. Platform code never produces UI text: it returns typed `PlatformError`s (`src/platform/error.rs`) and enums, which the app (`src/app/notice.rs`, `src/app/labels.rs`) translates at render time. The checklist below quotes the **English** strings; switch language from the title-bar language dropdown menu to verify the others.

### Already verified before handover
- **Windows (`x86_64-pc-windows-gnu`):** `cargo clippy -- -D warnings`, unit tests, release build (`Nolux.exe`), and PE import checks all pass cleanly.
- **macOS backend (`aarch64-apple-darwin`):** Every file under `src/platform/macos/` (`mod.rs`, `autostart.rs`, `blackout.rs`, `hotkey.rs`, `instance.rs`, `session.rs`, `suppression.rs`, `tray.rs`) plus `src/i18n/`, `src/config.rs`, `src/state.rs`, `src/platform/mod.rs`, and `src/platform/error.rs` was **type-checked and linted on `aarch64-apple-darwin` with `cargo clippy --tests -- -D warnings` (0 errors, 0 warnings)** against the exact locked `objc2 0.6.5` / `objc2-*-0.3.2` / `core-foundation 0.10.1` / `block2 0.6.2` crate versions.
- **Not yet run on a Mac (your job):**
  - Full link + shader compilation of `gpui_apple` (`xcrun metal` / `metallib` in `third_party/gpui-src/crates/gpui_apple/build.rs`).
  - `cargo test` execution on macOS.
  - Real runtime testing on macOS WindowServer, Metal EDR/OLED displays, Carbon global hotkey `⌃⌘W`, Menu Bar template icon, IOKit power assertions, LaunchAgent autostart, `Nolux.app` bundle + `.icns`, and `⌃⌘Q` lock-screen transitions.

---

## 2. Design Principles & macOS-Specific Product Behavior

- **Zero Admin / Zero TCC Permissions:**
  - Unlike Windows (which needs Admin/`LocalSystem` for `Win+L` and `powercfg /requests`), the macOS version intentionally requires **no Administrator/root privileges**, **no Accessibility permission**, **no Input Monitoring permission**, and **no Screen Recording permission**.
- **Lock Screen Limitation & Dedicated Hotkey (`⌃⌘W`):**
  - Modern macOS (Sonoma / Sequoia+) blocks third-party windows from rendering over the active user's Lock Screen (`⌃⌘Q`) via WindowServer/SkyLight isolation.
  - We accept this OS limitation honestly: the macOS UI clearly tells the user to use **`⌃⌘W`** (registered globally via Carbon `RegisterEventHotKey`, requiring zero TCC permissions) to immediately enter 0-nit Metal EDR blackout, while `⌃⌘Q` continues to lock the Mac and defer to macOS display sleep.
  - The Windows-only Admin Upgrade / `Win+L` Service / `VIDEOCONLOCK` UI is hidden automatically via `platform::SUPPORTS_ADMIN_LOCK_SERVICE = false`.
- **Config File Path on macOS:**
  - Stored at `~/Library/Application Support/Nolux/nolux.ini` (never inside `.app/Contents/MacOS/` so bundled/signed apps remain read-only safe).

---

## 3. Map of macOS Files to Review & Test

| File | Responsibility | Key APIs Used |
| :--- | :--- | :--- |
| `Cargo.toml` | Crate `nolux` / binary `Nolux`; target-gated macOS deps matching `Cargo.lock` | `objc2 0.6.5`, `objc2-app-kit/foundation/metal/quartz-core/core-graphics/core-foundation 0.3.2`, `core-foundation 0.10.1`, `block2 0.6.2`, `libc` |
| `build.rs` | No-op on macOS (`CARGO_CFG_TARGET_OS != "windows"`) | Avoids Windows `.rc` compilation |
| `assets/nolux.png` & `assets/nolux-menubar.png` | 512×512 transparent Total Eclipse app icon + 64×64 monochrome eclipse template glyph | Embedded into GPUI header & macOS `NSStatusItem` (`setTemplate(true)`) |
| `src/platform/macos/mod.rs` | Facade: `PlatformSession`, `InputMonitor`, `TrayController`, `NSWindow` show/hide/minimized | `CGEventSource::seconds_since_last_event_type` (excludes `KeyUp`/`FlagsChanged` + 150 ms hysteresis + 450 ms post-blackout grace), `HasWindowHandle` -> `RawWindowHandle::AppKit` |
| `src/platform/macos/blackout.rs` | Fullscreen 0-nit Metal EDR surfaces across all `NSScreen`s | `NoluxBlackoutWindow` (`NSWindow` subclass overriding `constrainFrameRect:toScreen:` + `canBecomeKeyWindow`), `CGShieldingWindowLevel()`, `CAMetalLayer` (`RGBA16Float`, `wantsExtendedDynamicRangeContent = true`, `kCGColorSpaceExtendedLinearSRGB`), `MTLCommandQueue` clear to `(0,0,0,1)`, `CGDisplayHideCursor`/`ShowCursor`, local `NSEvent` wake monitor (swallows wake `KeyDown`) |
| `src/platform/macos/hotkey.rs` | Global `⌃⌘W` hotkey | Carbon `InstallEventHandler` + `RegisterEventHotKey` (`kVK_ANSI_W = 0x0D`, `cmdKey \| controlKey`, signature `NLUX`) |
| `src/platform/macos/tray.rs` | Native macOS Menu Bar icon & dynamic menu (`gpui_macos` has no tray impl) | `NSStatusBar::systemStatusBar()`, `NSStatusItem` with `nolux-menubar.png` (`setTemplate(true)`), `NSMenu` (live status header + Show / Blackout `⌃⌘W` / dynamic Pause-Resume / Quit), `define_class!` `NoluxTrayTarget` |
| `src/platform/macos/suppression.rs` | Keep-display-awake + display-sleep assertion monitor | IOKit `IOPMAssertionCreateWithName("PreventUserIdleDisplaySleep")` + background `IOPMCopyAssertionsByProcess` (skips own PID) |
| `src/platform/macos/session.rs` | Lock/unlock & Fast User Switching detection | `NSDistributedNotificationCenter` (`com.apple.screenIsLocked` / `screenIsUnlocked`) + `NSWorkspace` session notifications |
| `src/platform/macos/instance.rs` | Single-instance guard & reveal | `flock` on `~/Library/Caches/Nolux.lock` + `NSDistributedNotificationCenter` (`com.nolux.reveal`) |
| `src/platform/macos/autostart.rs` | Login autostart (zero admin) | `~/Library/LaunchAgents/com.nolux.app.plist` (`RunAtLoad`, `Aqua`, `--autostart`) |
| `tools/package_macos.sh` | Bundles `dist/Nolux.app` with `Info.plist` + auto-generated `Nolux.icns` (`sips` + `iconutil`) | Standalone `.app` bundle helper |

---

## 4. Build & Unit Test Commands (Run First on macOS)

From the `nolux` crate directory:

```bash
# 1. Verify full macOS compilation including gpui_apple Metal shader compilation (needs Xcode CLT)
cargo check
cargo clippy --all-targets -- -D warnings

# 2. Run all unit tests (state machine, config parsing, LaunchAgent plist escaping)
cargo test

# 3. Build optimized release binary
cargo build --release

# 4. Assemble Nolux.app bundle (auto-generates Nolux.icns from assets/nolux.png)
chmod +x tools/package_macos.sh
./tools/package_macos.sh
```

---

## 5. End-to-End Manual & Automated Verification Checklist

Please test every item below on a real macOS machine (ideally Apple Silicon with built-in XDR display and/or external HDR OLED display, plus multi-monitor if available):

### A. Smoke Test, Branding & Dashboard UI
- [ ] Run `./target/release/Nolux --smoke-test` — verify the 820×700 frameless obsidian window opens cleanly with native macOS traffic lights centered inside the 42 pt `WindowTitleBar`, displays the **Nolux** Total Eclipse logo (`assets/nolux.png`), renders English in `Helvetica Neue`, fits all content without scrolling, shows the **`macOS · ⌃⌘W`** header badge, spring-animated timeout `SegmentedControl`, and pinned bottom `StatusBar`, and exits cleanly after 6 seconds.
- [ ] Launch normally (`open dist/Nolux.app` or `./target/release/Nolux`):
  - Verify **no** admin prompt, **no** Accessibility prompt, **no** Input Monitoring prompt, **no** Screen Recording prompt.
  - Verify dragging the top `WindowTitleBar` moves the window smoothly and double-clicking zooms/maximizes cleanly.
  - Verify the Menu Bar eclipse template icon (`nolux-menubar.png`, `setTemplate(true)`) renders crisply at 18×18 pt in **both Light and Dark macOS Menu Bar**.
  - Test the Menu Bar menu items: **Show dashboard**, **Black out now (⌃⌘W)**, **Pause auto blackout / Resume auto blackout** (verify label & status header toggle dynamically in sync with the dashboard toggle!), and **Quit**.
  - Verify the Dock / Finder app icon renders cleanly from `Nolux.icns` with transparent squircle corners.
  - Click the red Close button (`⌘W` / traffic light), Minimize button, or the Hero **Hide** button: verify the window hides cleanly to the Menu Bar while countdown keeps running.
  - Click Menu Bar → **Show dashboard**: verify the window un-hides, comes to the front across Spaces, and activates properly.

### A2. Languages
- [ ] Open the title-bar language dropdown menu and switch to **中文** and **日本語**: verify the whole dashboard, the status bar notice, the custom-seconds input placeholder/suffix, the window title, and the Menu Bar menu items + status header all re-translate immediately, and clicking the trigger button a second time toggles the menu closed cleanly.
- [ ] Verify CJK text uses `PingFang SC` (中文) and `Hiragino Sans` (日本語) with correct regional glyphs, and the window auto-height still fits all content without clipping.
- [ ] Quit and relaunch: verify the language persists (`language=zh|ja` in `nolux.ini`).

### B. Single-Instance Guard
- [ ] While running (hidden in Menu Bar), launch a second copy of `Nolux`.
- [ ] Verify the second copy exits immediately, no second Menu Bar icon is created, and the first instance reveals its dashboard window.

### C. Global Hotkey `⌃⌘W` & Wake Behavior
- [ ] Focus a **different** app (e.g., Terminal, Safari, Finder), then press **`⌃⌘W`**.
- [ ] **Critical check:** Release `W`, `⌘`, and `⌃` normally (both slowly and quickly). Verify blackout **stays active** and does **NOT** immediately self-dismiss on key-up!
  - If it ever self-dismisses on slow key release, inspect `POST_BLACKOUT_GRACE_MS` (`450ms`) in `src/platform/macos/mod.rs` and `WAKE_GRACE_MS` in `src/platform/macos/blackout.rs`.
- [ ] Verify the mouse cursor disappears during blackout (`CGDisplayHideCursor`) and **always** reappears after waking (`CGDisplayShowCursor`), including if exited via `⌃⌘W` toggle or Menu Bar / `SIGTERM`.
- [ ] Move mouse ≥ 4 pt → verify immediate wake.
- [ ] Trigger `⌃⌘W` again → press Space / Esc → verify immediate wake with **no macOS alert beep** and **no leaked keystroke** into the app behind.
- [ ] Trigger `⌃⌘W` while dashboard was **hidden in Menu Bar** → wake up → verify the dashboard stays hidden in the Menu Bar (never pops up uninvited).
- [ ] Trigger `⌃⌘W` while dashboard was **behind another app** (e.g., Safari) → wake up → verify Safari remains in front and the dashboard does not jump to the foreground.

### D. Metal EDR / 0-Nit Visual & Multi-Monitor Verification
- [ ] Verify blackout covers the **entire screen** including the Menu Bar, Dock, notch area (on notched MacBook Pros), and any active macOS Fullscreen Space (`CanJoinAllSpaces | FullScreenAuxiliary`).
- [ ] Check the display output bar at the bottom of the dashboard after entering & exiting blackout:
  - On XDR / HDR display: should report `Metal EDR / linear 0 nit`.
  - Visually verify in a dark room on OLED / Mini-LED XDR that pixels / local dimming zones are completely off (true 0 nit, no gray glow, no white flash on entry).
- [ ] Multi-monitor test (if available): verify all screens black out simultaneously and hot-plugging/rearranging a display during blackout triggers the `display_layout()` rebuild path cleanly.

### E. Idle Countdown & IOKit Suppression (Video / Games)
- [ ] Set timeout to `1 min`, leave mouse/keyboard untouched → verify countdown smoothly ticks down from `01:00` to `00:00` with **no false resets from clock jitter** and automatically enters blackout.
- [ ] Play a video in Safari / Chrome / IINA / VLC (both **windowed** and **fullscreen**):
  - Verify the Hero status switches to **On hold** (`An app holds a display wake lock (often video) — protection on hold`).
  - Pause/close the video → verify suppression clears within ~2–3 seconds and countdown resumes.
  - Check `pmset -g assertions` in Terminal while Nolux is idle: verify Nolux holds `PreventUserIdleDisplaySleep` (`Nolux active display protection`) AND does **not** trigger its own suppression!
- [ ] **Check fullscreen apps without power assertions:** Test Keynote / fullscreen browser reading / fullscreen Terminal. If any fullscreen app does not hold an IOKit `PreventUserIdleDisplaySleep` assertion and you want it suppressed too, consider adding a non-TCC `CGWindowListCopyWindowInfo` fullscreen check in `src/platform/macos/suppression.rs` (read only `kCGWindowLayer` / `kCGWindowBounds` / `kCGWindowOwnerPID`, never `kCGWindowName`, to avoid Screen Recording prompts).

### F. Screen Lock (`⌃⌘Q`) & Sleep/Wake Transitions
- [ ] Press **`⌃⌘Q`** to lock macOS:
  - Verify `SessionLockWatcher` receives `com.apple.screenIsLocked`, drops any active blackout, and pauses background IOKit polling.
  - Unlock via Touch ID / password → verify `com.apple.screenIsUnlocked` resets idle time cleanly, shows `Session unlocked · desktop monitoring resumed`, and does **not** immediately black out or pop up the dashboard if it was hidden.
- [ ] Trigger `⌃⌘W` blackout, then lock with `⌃⌘Q`, then unlock → verify cursor is visible, no stale blackout windows remain, and normal monitoring resumes.

### G. Autostart (`LaunchAgent`) & Persistence
- [ ] Toggle **Launch at login** ON → verify `~/Library/LaunchAgents/com.nolux.app.plist` is created with valid XML (`plutil -lint ~/Library/LaunchAgents/com.nolux.app.plist`) pointing to the executable with `--autostart`.
- [ ] Test `./target/release/Nolux --autostart` → verify it starts directly in the Menu Bar with the dashboard hidden.
- [ ] Toggle **Launch at login** OFF → verify the `.plist` file is removed.
- [ ] Change timeout / pause state, quit, relaunch → verify `~/Library/Application Support/Nolux/nolux.ini` persists settings properly.

---

## 6. Known macOS Edge Cases to Watch During Testing

1. **Menu Bar / Notch coverage (`NoluxBlackoutWindow`):** `src/platform/macos/blackout.rs` subclasses `NSWindow` (`NoluxBlackoutWindow`) to override `constrainFrameRect:toScreen:` (returning the full screen rect unclamped), `canBecomeKeyWindow -> true`, and `canBecomeMainWindow -> true`, and swallows the wake `KeyDown` event to prevent macOS alert beeps. Verify visually on notched MacBook Pros and multi-monitor setups that the top Menu Bar / notch area is completely covered and keypress wake produces no beep or leaked keystroke.
2. **Menu Bar template icon crispness:** `assets/nolux-menubar.png` is a 64×64 `@2x` monochrome eclipse crescent rendered with `image.setTemplate(true)` at 18×18 pt. Verify it looks sharp and balanced on Retina and 1x external displays in both Light and Dark Menu Bar.
3. **Window Close vs App Quit (`Cmd+Q` / Dock icon):** Verify that closing the window (`on_window_should_close`) keeps `NSStatusItem` alive, while `Cmd+Q` or Menu Bar → **Quit** cleans up `IOPMAssertion`, `RegisterEventHotKey`, `NSStatusItem`, and `Nolux.lock` cleanly.
4. **Dual-arch universal build (optional):** Once verified on Apple Silicon (`aarch64-apple-darwin`), `lipo` can combine `aarch64-apple-darwin` and `x86_64-apple-darwin` if Intel Mac support is desired.
