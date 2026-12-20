# GPUI

A batteries-included fork of Zed's GPU-accelerated Rust UI framework ([`zed-industries/zed/crates/gpui`](https://github.com/zed-industries/zed/tree/main/crates/gpui), forked from [`4e161e7`](https://github.com/zed-industries/zed/tree/4e161e70b5c02b0f63a50beb6937f9cd249c1678/crates/gpui)).

Upstream GPUI gives you a fast hybrid immediate/retained GPU rendering engine. **This fork builds a complete desktop application platform on top of it** — adding a 90+ component design system, 2,092 bundled Lucide icons, single-pass GPU shader view transitions, Dual-Kawase backdrop blur & optical `LiquidGlass`, composable analytics charts, a pure-Rust BYOK AI & MCP suite, a 2D freeform canvas editor, native OS app-builder primitives (tray, global hotkeys, frameless translucent windows, native dialogs & toasts), and a 17-page interactive developer playground.

| | |
|---|---|
| **GPU Shader View Transitions & Live Theming**: 9 single-pass fullscreen & component-scoped shaders (`ChromaticWarp`, `PageCurl`, `Shockwave`, `LiquidDissolve`, `RadialReveal`, …) + brand accents<br>![GPU Shader View Transitions](docs/demo/theme-transitions.gif) | **Composable `LiquidGlass`, Dual-Kawase Blur & Overlays**: Snell refraction & RGB prism glass, frosted `Drawer` & `CommandPalette` (`⌘K`), `BlurContainer` & zero-relayout GPU spinners<br>![LiquidGlass and Backdrop Blur](docs/demo/liquid-glass-blur.gif) |
| **Composable Analytics & Filtering**: `CartesianPlot` (`StackedBarLayer`, `LineLayer`, baselines), drag-brush range zoom, `TimeRangePicker`, faceted `FilterBar` & `BreakdownList`<br>![Analytics and Charts](docs/demo/analytics-charts.gif) | **Pure-Rust BYOK AI & Live Editor Co-Pilot**: `AskAi` & non-blocking `Build with AI` (`rig-core` + `rig-agent` + `rmcp`), foreground `AppTool` canvas edits, GFM `Markdown` & generative widgets<br>![AI Components](docs/demo/ai-components.gif) |
| **2D `FreeformCanvas` & `DragDropContainer`**: live-painted ghost drop previews, magnetic snap guides, 8-way resize, marquee multi-select, undo/redo & context menus<br>![Freeform Canvas and Drag-and-Drop](docs/demo/freeform-canvas-dnd.gif) | **Floating Windows & Native Desktop Primitives**: GPU-blurred `Dialog`, stacked `Toast`s, 8-way resizable `FloatingWindow` & standalone native OS popup launcher<br>![Desktop Overlays and Native Windows](docs/demo/desktop-overlays.gif) |
| **Deep Component Catalog**: 2D HSVA `ColorPicker`, native `FileDropzone`, cascading tri-state `Tree` with search & 10,000-row `VirtualTable` (`uniform_list`)<br>![Pickers, Trees and Virtual Tables](docs/demo/pickers-trees-tables.gif) | **2,092 Bundled Lucide SVGs & 242-Token Palette**: zero-copy static icons with live search, stroke/animation controls & Rust codegen, plus 22 hues × 11 shades (`50–950`)<br>![Lucide Icons and Color Palette](docs/demo/icons-palette.gif) |
| **Smart Inputs & Autocomplete**: row-by-row `AutoGrowInput`, sync fuzzy & debounced async completion popovers, and shell-style `Tab`-completing `PathInput`<br>![Inputs and Autocomplete](docs/demo/inputs-autocomplete.gif) | **Live Props Workbenches & Selection**: live Rust codegen (`Button`), GPU-animated `Switch`, tri-state `Checkbox`, spring-synced `Slider`, grouped `Select` & multi-tag `ComboBox`<br>![Controls and Selection](docs/demo/controls-selection.gif) |
| **Spotlight `Tour`, Lightbox & Extras**: `Popconfirm`, interactive cutout `Tour`, GPU-blurred `ImagePreview` (rotate/zoom), `Carousel`, live `QRCode` & speed-dial `FloatButtonGroup`<br>![Tour, Lightbox, Carousel and QRCode](docs/demo/media-tour-extras.gif) | **Splits, Wizards & Desktop Status**: nested `SplitPane`, right-click `ContextMenu`, `Stepper` wizard, auto-advancing `PinInput`, GPU-animated `ActivityBadge` & two-click `ConfirmButton`<br>![SplitPane, Stepper, PinInput and ActivityBadge](docs/demo/split-wizard-desktop.gif) |

All twelve GIFs above are recorded directly from the real `gpui_playground` app by `demo/record.sh` (see [Demo recordings](#demo-recordings)).

---

## Meet the Interactive Playground (`gpui_playground`)

The fastest way to explore everything this fork adds is the bundled **GPUI Playground** — a 17-page native desktop workbench in [`crates/gpui_playground`](crates/gpui_playground):

```sh
cargo run -p gpui_playground

# Jump straight to any page, theme, or accent:
cargo run -p gpui_playground -- --page=analytics --theme=dark --accent=emerald
```

Every page combines live interactive sandboxes with:

- **Mobile** — run `cargo run -p gpui_playground -- --page=mobile` to try [25 mobile examples](crates/gpui/src/components/mobile) with a mouse or touch. **Controls** covers individual gestures and widgets. **Patterns** combines them into screens with editable text, adaptive layouts, galleries and multi-select lists. Switch between phone and tablet, rotate the preview and try the keyboard in the profile form. See [GPUI for Android](crates/gpui_android) for native app integration.
- **Props inspectors & live Rust codegen** — toggle variants, sizes, blur radii, or chart modes and copy the exact GPUI Rust snippet with one click.
- **Top-bar theming & shader switcher** — switch among 7 brand accents, cycle all 9 GPU shader view transitions (`FX: ...`), and flip Light / System / Dark from the exact pointer click origin.
- **Live GPUI Event Inspector** — collapsible bottom drawer streaming live component events (`Events` button) plus a `⌘K` / `Ctrl+K` `CommandPalette` for instant fuzzy navigation.
- **Offline `Build with AI` live co-pilot** — test multi-step `rig-agent` foreground `AppTool` calls editing the live `FreeformCanvas` without entering an API key, or connect OpenAI, Anthropic, Gemini, Ollama, or any MCP server.
- **Built-in asset explorers** — search, customize stroke/animation, and copy snippets for all **2,092 Lucide icons** and inspect all **242 color palette constants**.

---

## What This Fork Adds

### 1. GPU Visual Engine: Shader Transitions, Backdrop Blur & Offloading

- **9 GPU-Composited View Transitions (`ViewTransition` & `TransitionView`)**: Single-pass fullscreen and component-scoped shaders (`ChromaticWarp`, `PrismaticBlob`, `Glitch`, `BlurFade`, `Shockwave`, `PageCurl`, `LiquidDissolve`, `RadialReveal`, `CrossFade`) implemented across WGSL (`gpui_wgpu`) and DirectX 11 HLSL (`gpui_windows`), with `Scene::generation()` offscreen snapshot & bind-group caching, smooth mid-flight interruption, and reduced-motion fallbacks. See [docs/view-transitions.md](docs/view-transitions.md).
- **Cross-Renderer Dual-Kawase `BackdropBlur` & Composable `LiquidGlass`**: Unified `Styled::backdrop_blur(Pixels)` pyramid running across WGPU, DirectX 11, and Metal, powering `BlurContainer`, `LoadingOverlay`, blurred `Dialog`/`Drawer` scrims, and composable **`LiquidGlass`** optical containers (GPU Snell refraction, RGB chromatic prism dispersion, Fresnel rim & continuous progressive blur).
- **Zero-Relayout GPU Offloading**: Scene-level `QuadAnimation` (120 FPS springs, easing & synced shimmer waves bypassing `render()` and Taffy layout), persistent WGPU storage buffer delta uploads (**55.4× faster** `prepare_instances`), GPU-animated `ActivityBadge` & 5-variant `Spinner`s (`Ring`, `Loader`, `Dots`, `Bars`, `Pulse`), and rounded `ContentMask` clipping.

### 2. Native Component Library & Browser-Grade Ergonomics (`gpui::components`)

Enabled by default via the `components` Cargo feature (disable with `default-features = false` if you only want core GPUI):

- **Theming & Palette**: 242 zero-cost `Rgba` constants (`palette`: 22 hues × 11 shades `50..=950`), `Theme::light()`, `Theme::dark()`, `Theme::dark_glass()`, `Theme::light_glass()`, fluent theme customizers (`with_accent`, `with_vibrancy`, `with_surfaces`, `with_borders`, `with_elevation_shadows`, `with_font_family`, `with_chart_colors`), 100% `Styled` passthrough, and click-origin `ThemeSwitcher`. See [docs/theming-and-stylability.md](docs/theming-and-stylability.md).
- **Browser-Grade Interaction**: Full `Tab` focus traversal, focus traps, click-to-blur, subtle dashed `focus-visible` outlines, Arrow-key navigation inside lists/toolbars/calendars/time columns, CSS-style text shrinking & wrapping, browser-like scroll bubbling & gesture latching, slim auto-hiding overlay scrollbars, idle-silent blinking carets, and `Shift+Up/Down` text selection navigation.
- **90+ Production Components**:
  - **Layout & Navigation**: `AppShell`, `Sidebar`, `Navbar`, `Container`, `Grid`, `VStack`/`HStack` (`.divided()`), `SplitPane`, `ScrollArea` (height-limited, horizontal, dual-axis & viewport-filling), `Card`, `Section`, `SettingRow`, `PageHeader`, `Divider`, `Tabs` (Underline, Pills, Segmented + animated `ActivityBadge`), `Accordion`/`Disclosure`, `Menu` (nested vertical & horizontal), `Breadcrumb`, `Pagination`, `Stepper`, `Carousel`.
  - **Inputs & Forms**: `Input` (full UTF-16 IME, word nav, undo/redo, clearable, mask toggle, prefix/suffix addons, sync/async completion), `AutoGrowInput`, `PathInput` (local FS & async remote autocomplete), `TextBox`/`TextArea`, `NumberInput`, `PinInput` (OTP), `TagInput`, `ColorPicker` (2D HSVA spectrum, hue/alpha sliders, hex & presets), `FileDropzone` (native drag-drop & OS picker), `DatePicker`, `TimePicker`, `Rating`, `Field`, `Label`, `Kbd`, and declarative `FormState`/`FormRule` validation.
  - **Selection & Hierarchies**: `Toggle`/`Switch`, `ToggleButton`, `ToggleGroup`, `Checkbox` (tri-state), `CheckboxGroup`, `RadioGroup` (`List` & `Cards`), `Select`, `ComboBox` (direct inline typing, single & multi-tag, dynamic mutators & custom leading visuals), `TreeSelect`, `Cascader`, `Transfer` (dual-column shuttle), `Slider` & dual-thumb `RangeSlider` with `SliderMark` ticks.
  - **Data, Typography & Feedback**: `Tree` (cascading tri-state checkboxes + live search), `Table` (sortable, multi-select, expandable rows, sticky header), `VirtualTable` (10k+ rows via `uniform_list`), `List` & `VirtualList`, virtualized `SelectableText` (selection, shortcuts & context menu), `Descriptions`, `Timeline`, `Heading`, `Text`, `EditableText`, `TruncatedText`, `CodeBlock`, `Button` (7 variants, 5 sizes, loading, pill, icon-only), `ButtonGroup`, `CopyButton`, `FloatButton`/`FloatButtonGroup`, `ProgressBar`, `ProgressRing`, `Skeleton`, `Alert`, `Badge`, `Avatar`/`AvatarGroup`, `EmptyState`, `ResultView`, `Watermark`, and pure-Rust ISO/IEC 18004 `QRCode`.
  - **Overlays & Menus**: `CommandPalette` (`⌘K` + standalone Spotlight mode with `quick_slots`, `CommandAction` & camelCase/acronym `fuzzy_match_detailed`), `Drawer`, `Dialog` & `DialogWindow`, `ToastHost` & `NativeToastManager`, `Popover`, `DropdownMenu`, `ContextMenu` & window-anchored `PopupMenu`, `Popconfirm`, `Tour` spotlight walkthrough, `ImagePreview` (GPU-blurred zoom/rotate lightbox), and `Tooltip`.

For a browser simulator, call `WebPlatform::with_touch_emulation` with an optional keyboard overlay. Enable `bundled-fonts` and call `cx.text_system().add_bundled_fonts()?` to use the same fonts as the Playground. Custom scroll predicates in 0.3 receive the pixel delta and the original event, for example `|delta, event| event.source == ScrollSource::Touch && delta.y > px(0.)`.

See [docs/complete-component-catalog.md](docs/complete-component-catalog.md) and [docs/interactive-and-loading-components.md](docs/interactive-and-loading-components.md).

### 3. Composable Analytics, Charts & Faceted Filtering

- **`CartesianPlot` & Stackable Layers**: Orthogonal `StackedBarLayer`, `LineLayer` (solid/dashed strokes, monotone smoothing, area gradients, surface haloing over bars, gap splitting & endpoint callouts), `ReferenceLine`, and `ReferenceBand` on `XAxis::category` or `XAxis::continuous`, with unified hover/drag-brush zoom, `FxHasher` geometry caching, per-pixel min/max decimation (**11.7× faster** scrub across 10k points), and extensible tooltips.
- **Dashboard Primitives**: `ChartCard` (interactive legend toggles + collapsible data table), `Sparkline` (`Area`, `Line`, `Bars` + haloed baseline), `GroupedSparkline`, `BreakdownList` (ratio mode, spring widths, click-to-filter), `StatGroup`/`StatItem`/`StatDelta`, compound `TimeRangePicker` (`Quick Select`, `CalendarGrid`, steppers & zoom-out), and structured faceted `FilterBar` (`=`, `!=`, `is one of` with virtualized popovers & live counts). See [docs/charts-and-analytics.md](docs/charts-and-analytics.md).

### 4. Pure-Rust BYOK AI Suite (`gpui::components::ai`)

Since 0.3, the native agent runtime uses the default-enabled `ai` feature. If you disable default features, request `ai` for the assistant or just `components` for widgets, Markdown and inline answers. The latter also works on WebAssembly.

- **`AskAi` & Live Editor `Build with AI`**: Powered by **`rig-core`**, **`rig-agent`**, and the official **`rmcp`** (`rig-rmcp`) SDK. Supports **OpenAI Responses API**, **Anthropic Messages**, **Google Gemini**, **OpenAI-compatible Chat Completions** (Ollama, vLLM, DeepSeek, OpenRouter, custom enterprise gateways with extra CA certs), and offline `SimulatedModel`.
- **Foreground Live Editor Tools & MCP**: Attach `Build with AI` (`AskAiState::build_with_ai` + non-blocking draggable `build_with_ai_overlay`) directly over any GPUI editor via `AppTool::for_entity` / `AppTool::async_for_entity` and `context_provider` so the agent inspects, edits, and visually verifies live state while you keep working behind it. Connect external **Streamable HTTP** or native **Stdio** MCP servers, paste multimodal images, branch conversations (`< 2 / 3 >`), and manage per-conversation workspace files.
- **Pure-Rust GFM Markdown & Generative Answer Components**: `pulldown-cmark` + `syntect`/`two-face` syntax highlighting, single-flow wrapped `StyledText`, compact inline-code pills, multi-block drag selection & copy, safe URL validation, and extensible ```` ```component:<name> ```` widgets (`stat-card`, `callout`, `bar-chart`, `sparkline`, `data-table`, `key-value`, `badge-list`). See [docs/ai-components.md](docs/ai-components.md).

### 5. Visual Editors: `FreeformCanvas`, `DragDropContainer` & `FloatingWindow`

- **`FreeformCanvas`**: Production 2D canvas editor with 8-way item resize (`Shift` aspect lock), `Shift` axis-locked dragging, canvas-frame resize, 4px/8px dot grid, magnetic sibling/center/gap snap guides with offset badges, marquee drag-select, one-click align & distribute, transactional `CanvasHistory` Undo/Redo, Copy/Cut/Paste/Duplicate, `Ctrl+[/]` z-order, `Tab` cycling, locked items, and extensible right-click / `Shift+F10` context menus.
- **`DragDropContainer`**: Drag items across containers and reorder with a live-painted half-transparent landing preview (`DropPreview::Ghost`), outline, or space mode.
- **`FloatingWindow`**: Reusable in-app floating windows with draggable headers, 8-way edge & corner resize with OS cursors, double-click maximize/restore, viewport clamping, and modal or non-blocking modes.

### 6. Native Desktop & Windows App-Builder Primitives

Built to ship zero-dependency native launchers, floating HUDs, tray tools, and screenshot utilities without writing custom Win32/AppKit FFI glue:

- **Zero-Latency Window Control**: `WindowOptions` flags (`always_on_top`, `skip_taskbar`, `non_activating`, `click_through`, `hide_window_border`, `window_corner_preference`, `backdrop_corner_radius`, `backdrop_blur_radius` with WinRT `HostBackdropBrush` Gaussian blur on Windows) and live `Window` controls (`show`, `show_no_activate`, `hide`, `hide_immediately`, `set_cloaked`, synchronous `paint_now` bypassing vsync wait, `set_click_through`, `set_bounds_on_display`, `capture_image`, `show_native_context_menu`).
- **Dual-Mode Native OS Overlays**: Swap between in-window overlays and dedicated OS windows for dialogs (`DialogWindow` via `WindowKind::Dialog`), persistent/reflowing custom-view toasts (`NativeToastManager` via `WindowKind::PopUp`), and detached click-through tooltips (`NativeTooltipManager`). See [docs/native-overlays.md](docs/native-overlays.md).
- **OS Integration & Desktop Chrome**: `GlobalHotKeyManager` + live `ShortcutRecorder`, System Tray (`set_tray_icon`, `TrayMenuItem`, `on_tray_event`), Launch at Login (`AutostartOptions`), `SingleInstance`, multi-monitor `window_placement` & unified cross-DPI desktop coordinates, filtered open/save dialogs, `WindowTitleBar`, `StatusBar`, `KeyHint`, `ConfirmButton`, `CompactStepper`, `StatusIndicator`, `TrendBadge`, `StringList`, `ColorSwatchPopover`, `FloatingToolbar`, and `SimulatedBackdrop`.
- **Windows Production Hardening**: RDP session reconnect, display-change, zero-refresh & D3D device-lost recovery, cross-DPI scale reconciliation, Direct3D atlas tile reuse, PNG/CF_DIB clipboard fidelity, and `tooling/fxc-lite` for regenerating precompiled Windows HLSL shaders (`shaders_bytes.rs`) directly from WSL. See [docs/windows-native-app-builder.md](docs/windows-native-app-builder.md).

### 7. 2,092 Bundled Lucide Icons (`gpui::icons`)

Enabled by default via the `lucide` Cargo feature. All 2,092 [Lucide](https://lucide.dev) SVGs live verbatim under `crates/gpui/assets/lucide/` with zero-copy static rendering (`Svg::static_data`), a typed `LucideIcon` enum, runtime lookup (`LucideIcon::from_name`), `LucideAssetSource`, and the `Icon` element (ambient color inheritance, custom stroke width, and GPU `.spin()`).

---

## Quick Start

Add the fork to your `Cargo.toml`:

```toml
[dependencies]
gpui = { git = "https://github.com/KevinWang15/gpui" }
gpui_platform = { git = "https://github.com/KevinWang15/gpui", features = ["font-kit", "wayland", "x11"] }
```

To use core GPUI without the component library or icon bundle, opt out with `default-features = false` (enabling only `lucide` or platform features as needed).

```rust
use gpui::components::*;
use gpui::icons::{LucideAssetSource, LucideIcon};
use gpui::{App, Context, Window, WindowOptions, prelude::*, px};
use gpui_platform::application;

struct Demo {
    input: gpui::Entity<InputState>,
    enabled: bool,
}

impl gpui::Render for Demo {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        container().py(px(24.)).child(
            card()
                .child(card_header().bordered().child(card_title("Welcome")))
                .child(
                    card_content()
                        .child(field().label("Name").child(input(&self.input)))
                        .child(
                            toggle("enabled", self.enabled)
                                .label("Enable notifications")
                                .on_change(cx.listener(|this, v, _, cx| {
                                    this.enabled = *v;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    card_footer().child(
                        button("save")
                            .primary()
                            .leading_icon(LucideIcon::Check)
                            .label("Save"),
                    ),
                ),
        )
    }
}

fn main() {
    application()
        .with_assets(LucideAssetSource::new())
        .run(|cx: &mut App| {
            init_components(cx);
            cx.open_window(WindowOptions::default(), |_, cx| {
                let input = cx.new(|cx| InputState::new(cx).placeholder("Ada Lovelace"));
                cx.new(|_| Demo { input, enabled: true })
            })
            .unwrap();
        });
}
```

---

## Performance Highlights

Measured in `--release` on Linux (x86_64, Lavapipe software Vulkan for headless WGPU tests; a 120 Hz frame budget is **8.33 ms**). Full methodology and reproducible benchmark commands live in [docs/performance.md](docs/performance.md):

| Workload | Baseline | Optimized | Speedup |
| --- | --- | --- | --- |
| **`QuadAnimation` advance** (120-row page, 60f) | 2,674.9 µs med (full relayout) | **0.2 µs med** | **Zero relayout (>10,000× CPU)** |
| **WGPU `prepare_instances`** (4,000 quads + 400 shadows) | 242.2 µs/frame (~550 KB) | **4.4 µs/frame (~128 B delta)** | **55.4× faster** |
| **`CartesianPlot` line hover scrub** (10,000 pts, 60f) | 1,209.7 µs med | **103.5 µs med** | **11.7× faster** |
| **`FilterBar` popover nav** (10 chips, 120 opts, 40f) | 2,384.5 µs med | **393.2 µs med** | **6.06× faster** |
| **`CartesianPlot` bar drag-brush** (90d × 6 series) | 488.0 µs med (62 renders) | **0.4 µs med (16 renders)** | **5.55× faster** |
| **WGPU `ViewTransition` composite** (1280×800, 30f) | 5.61 ms steady | **1.13 ms steady** | **5.0× faster** |

---

## Documentation

- [**AI Components (Ask AI, Build with AI, Rig Agent & rmcp)**](docs/ai-components.md)
- [**Building Native Windows & Desktop Apps with GPUI**](docs/windows-native-app-builder.md)
- [**GPU View Transitions & Radial Theme Switching**](docs/view-transitions.md)
- [**Analytics, Charts, Time Range Picker & Faceted Filtering**](docs/charts-and-analytics.md)
- [**Theming & Component Stylability**](docs/theming-and-stylability.md)
- [**Extended Desktop Component Catalog**](docs/complete-component-catalog.md)
- [**Interactive, Loading & Blurred Container Components**](docs/interactive-and-loading-components.md)
- [**Dual-Mode Dialogs & Toasts (In-Window vs. Native OS Windows)**](docs/native-overlays.md)
- [**Performance Benchmarks & Optimizations**](docs/performance.md)

---

## Development, Tests & Demo Recordings

```sh
# Launch the 17-page interactive developer playground
cargo run -p gpui_playground

# Run component, icon, WGSL shader, and playground tests
cargo test -p gpui --lib -- components::tests icons::tests
cargo test -p gpui_wgpu --lib -- view_transition_shader_is_valid_wgsl
cargo test -p gpui_playground

# Run release-mode component & WGPU ViewTransition benchmarks
cargo test --release -p gpui --lib --features components,lucide -- components::perf_tests --ignored --nocapture --test-threads=1
cargo test --release -p gpui_wgpu --lib -- view_transition_perf_30_frames --ignored --nocapture --test-threads=1

# Single-file showcase example
cargo run -p gpui --example components_showcase

# Regenerate crates/gpui/src/icons/lucide_generated.rs after updating Lucide SVGs
python3 scripts/generate_lucide.py

# Regenerate crates/gpui_windows/src/shaders_bytes.rs from WSL after editing .hlsl files
./scripts/regen-windows-shaders.sh
```

### Demo recordings

`demo/record.sh [scene ...]` builds `gpui_playground` and re-records the GIFs in `docs/demo/` (all 12 scenes by default, about 3 minutes). It runs on Linux and needs `Xvfb`, `xcompmgr`, `xdotool`, `xwininfo`, `ffmpeg`, and Python 3 with `Pillow`. Everything runs on a private virtual X11 display with Mesa Lavapipe when no GPU is present, so it never touches or is disturbed by your real desktop. Scratch frames go to `demo/out/`.

---

## Licenses

- **GPUI & workspace support crates**: Apache-2.0 (see [`LICENSE-APACHE`](LICENSE-APACHE)).
- **Lucide SVG icons** (`crates/gpui/assets/lucide/`): ISC License, with portions derived from Feather Icons under the MIT License (see [`crates/gpui/assets/lucide/LICENSE`](crates/gpui/assets/lucide/LICENSE)).
