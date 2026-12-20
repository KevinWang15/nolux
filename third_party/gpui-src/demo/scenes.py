"""The README demo scenes for GPUI Playground (recorded by demo/record.py)."""

from record import App, Rec


def theme_transitions():
    """Showcases GPU-composited fullscreen & component-scoped shader ViewTransitions + accents."""
    import time
    from record import run

    app = App(page="blur", theme="light", accent="indigo")
    try:
        r = Rec(app.win, "theme-transitions", show_cursor=True)
        # Scroll straight to Component-to-Component & Physical GPU Shader View Transitions.
        r.scroll_instant(r.lp(760, 420), 10)

        # Warm up the ViewTransition WGSL pipeline & snapshot textures off-camera (Cross-Fade
        # Light -> Dark -> Light) so the very first recorded Chromatic Warp runs with zero
        # cold shader-compilation stall on software Vulkan (Lavapipe).
        cf_x = app.win.x + int(1155 * app.win.w / 1300)
        cf_y = app.win.y + int(740 * app.win.h / 840)
        run("xdotool", "mousemove", str(cf_x), str(cf_y))
        for _ in range(2):
            run("xdotool", "click", "1")
            time.sleep(0.95)
        # Re-park pointer cleanly at neutral center before frame 0.
        r.mouse(r.lp(660, 460))
        time.sleep(0.25)

        r.caption("9 GPU shader ViewTransitions — 1-pass fullscreen compositor")
        r.pause(600)

        # 1. Chromatic Warp (Light -> Dark, 740ms)
        r.caption("Chromatic Warp — hyper-zoom spin with RGB aberration")
        r.click_and_burst(r.lp(390, 625), move_ms=300, burst_ms=1100, step_ms=35)
        r.pause(450)

        # 2. Page Curl (Dark -> Light, 680ms)
        r.caption("Page Curl — 3D cylindrical curl with specular ridge")
        r.click_and_burst(r.lp(405, 740), move_ms=280, burst_ms=1000, step_ms=35)
        r.pause(450)

        # 3. Shockwave (Light -> Dark, 620ms)
        r.caption("Shockwave — refractive optical ripple & caustic crest")
        r.click_and_burst(r.lp(1155, 625), move_ms=320, burst_ms=950, step_ms=35)
        r.pause(450)

        # 4. Liquid Dissolve (Dark -> Light, 660ms)
        r.caption("Liquid Dissolve — 3D glossy metaball droplets")
        r.click_and_burst(r.lp(645, 740), move_ms=300, burst_ms=1000, step_ms=35)
        r.pause(450)

        # 5. Radial Reveal (Light -> Dark, 420ms)
        r.caption("Radial Reveal — expands from exact pointer click origin")
        r.click_and_burst(r.lp(905, 740), move_ms=280, burst_ms=750, step_ms=35)
        r.pause(400)

        # 6. Component-scoped TransitionView + live navbar brand accents
        r.caption("Component-scoped TransitionView & live brand accents")
        r.click_and_burst(r.lp(1185, 100), move_ms=320, burst_ms=900, step_ms=35)
        r.click(r.lp(700, 27), ms=280, hold_ms=480)  # Emerald accent
        r.click(r.lp(750, 27), ms=220, hold_ms=650)  # Rose accent

        r.save(width=880)
    finally:
        app.close()


def liquid_glass_blur():
    """Showcases Composable LiquidGlass, Dual-Kawase BackdropBlur, Spinners, Drawer & CommandPalette."""
    app = App(page="blur", theme="light", accent="indigo")
    try:
        r = Rec(app.win, "liquid-glass-blur", show_cursor=True)
        r.caption("Composable LiquidGlass — GPU Snell refraction & RGB prism")
        r.pause(600)

        # Drag the optical lens smoothly over subpixel text, badges, and colorful bars.
        r.drag_path(
            [
                r.lp(435, 595),
                r.lp(690, 525),
                r.lp(930, 585),
                r.lp(545, 650),
            ],
            move_ms=280,
            leg_ms=440,
            step_ms=42,
            end_hold_ms=260,
        )

        # Click inside the floating glass bar, then drag the bar itself.
        r.caption("Floating glass bar — live buttons inside refractive glass")
        r.click(r.lp(660, 675), ms=260, hold_ms=220)  # Pulse (0) -> Pulse (1)
        r.drag(r.lp(598, 675), r.lp(760, 595), move_ms=220, drag_ms=460, step_ms=42, end_hold_ms=260)

        # Open slide-over Drawer with GPU-blurred scrim & animate its spring slide-in.
        r.caption("Slide-over Drawer with GPU Dual-Kawase blurred scrim")
        r.click_and_burst(r.lp(1215, 132), move_ms=300, burst_ms=520, step_ms=55)
        r.pause(650)
        r.key("Escape", ms=300)

        # Open CommandPalette (⌘K) via its header button and fuzzy-filter pages.
        r.caption("CommandPalette (⌘K) — fuzzy jump across pages & actions")
        r.click(r.lp(1095, 132), ms=280, hold_ms=420)
        r.type("analyt", per_char=85)
        r.pause(750)
        r.key("Escape", ms=280)

        # Scroll to BlurContainer privacy shield & zero-relayout GPU Spinners / ProgressRing.
        r.caption("BlurContainer privacy shield & zero-relayout GPU spinners")
        r.scroll_instant(r.lp(760, 420), 24)
        r.pause(550)
        r.click(r.lp(775, 285), ms=280, hold_ms=650)  # Reveal Secret (unblur)
        r.burst(650, step_ms=60)  # Capture live spinner rotation

        r.save(width=880)
    finally:
        app.close()


def analytics_charts():
    """Showcases CartesianPlot, drag-brush range zoom, TimeRangePicker, FilterBar & BreakdownList."""
    app = App(page="analytics", theme="light", accent="indigo")
    try:
        r = Rec(app.win, "analytics-charts", show_cursor=True)
        r.caption("Analytics dashboard: StatGroup, Sparklines & CartesianPlot")
        r.pause(550)

        # Scrub across the Area Sparkline + Baseline.
        r.hover_sweep([r.lp(325, 515), r.lp(435, 515), r.lp(545, 515)], leg_ms=240)
        r.pause(240)

        # Scroll down to StackedBar + Line CartesianPlot & BreakdownList.
        r.scroll_instant(r.lp(760, 420), 9)
        r.caption("Composable CartesianPlot — stacked bars, baselines & tooltips")
        r.hover_sweep(
            [r.lp(440, 155), r.lp(660, 155), r.lp(910, 155), r.lp(1100, 155)],
            leg_ms=240,
        )
        r.pause(250)

        # Scrub the smooth cumulative LineLayer chart.
        r.caption("Monotone spline LineLayer with dashed baseline & callouts")
        r.hover_sweep([r.lp(380, 520), r.lp(490, 495), r.lp(585, 470)], leg_ms=240)
        r.pause(300)

        # Drag-brush across the stacked bars to zoom the time range.
        r.caption("Drag-brush on bars to zoom range; click BreakdownList to filter")
        r.drag(r.lp(520, 155), r.lp(860, 155), move_ms=280, drag_ms=520, step_ms=42, end_hold_ms=550)

        # Click a model row in BreakdownList to add a live FilterBar chip.
        r.click(r.lp(790, 415), ms=300, hold_ms=550)

        # Scroll back to top to show synced TimeRangePicker + active FilterBar chip + updated KPIs.
        r.scroll_instant(r.lp(760, 420), -9)
        r.caption("Synced TimeRangePicker, faceted FilterBar & reactive KPIs")
        r.pause(550)
        r.click(r.lp(308, 165), ms=280, hold_ms=950)  # Open TimeRangePicker calendar popover

        r.save(width=880)
    finally:
        app.close()


def ai_components():
    """Showcases Build with AI live editor co-pilot (rig-agent + AppTools) & GFM Markdown widgets."""
    app = App(page="ai", theme="light", accent="indigo")
    try:
        r = Rec(app.win, "ai-components", show_cursor=True)
        r.scroll_instant(r.lp(760, 420), 5)
        r.caption("Build with AI — non-blocking co-pilot over a live GPUI editor")
        r.pause(600)

        # Launch Build with AI overlay beside the live Freeform 2D Canvas.
        r.click(r.lp(385, 505), ms=320, hold_ms=600)

        # Click a prompt suggestion so the offline rig-agent runs multi-step foreground AppTools.
        r.caption("rig-agent streams reasoning & mutates the live canvas via AppTools")
        r.click(r.lp(1040, 575), ms=300, hold_ms=100)
        r.burst(3800, step_ms=65)
        r.pause(450)

        # Drag the floating Build with AI overlay slightly to prove it's movable & non-blocking.
        r.caption("Draggable floating overlay — live widgets updated behind it")
        r.drag(r.lp(990, 285), r.lp(1060, 325), move_ms=240, drag_ms=420, step_ms=42, end_hold_ms=600)

        # Close overlay cleanly via the page toggle button, then scroll to Markdown & Answer Components.
        r.click(r.lp(385, 505), ms=260, hold_ms=280)
        r.scroll_instant(r.lp(760, 420), 25)
        r.caption("Pure-GPUI GFM Markdown + extensible generative Answer Components")
        r.pause(1100)

        r.save(width=880)
    finally:
        app.close()


def freeform_canvas_dnd():
    """Showcases DragDropContainer live ghost preview & FreeformCanvas 2D drag/resize/snap/menu."""
    app = App(page="layout", theme="light", accent="indigo")
    try:
        r = Rec(app.win, "freeform-canvas-dnd", show_cursor=True)
        r.scroll_instant(r.lp(760, 420), 26)
        r.caption("DragDropContainer — drag tiles with live-painted ghost preview")
        r.pause(550)

        # Drag Revenue tile from palette into Dashboard container.
        r.drag(r.lp(380, 175), r.lp(665, 465), move_ms=280, drag_ms=540, step_ms=42, end_hold_ms=420)
        # Drag P95 latency tile into Side column.
        r.drag(r.lp(560, 175), r.lp(1120, 555), move_ms=280, drag_ms=520, step_ms=42, end_hold_ms=480)

        # Scroll down to Freeform 2D Canvas.
        r.scroll_instant(r.lp(760, 420), 9)
        r.caption("Freeform 2D Canvas — drag widgets with magnetic snap guides")
        r.pause(450)

        # Drag a new KPI metric widget from the palette onto the canvas.
        r.drag(r.lp(360, 530), r.lp(630, 640), move_ms=280, drag_ms=540, step_ms=42, end_hold_ms=420)

        # Move Today's spend widget right to trigger magnetic sibling/center snap guides.
        r.caption("Magnetic snap guides, 8-way resize & marquee multi-select")
        r.drag(r.lp(755, 625), r.lp(820, 615), move_ms=240, drag_ms=440, step_ms=42, end_hold_ms=320)

        # Drag bottom-right resize handle of Hourly trend chart to demonstrate 8-way resize.
        r.click(r.lp(920, 645), ms=240, hold_ms=180)
        r.drag(r.lp(1018, 678), r.lp(985, 668), move_ms=200, drag_ms=360, step_ms=42, end_hold_ms=260)

        # Marquee rubber-band multi-select across widgets + open keyboard context menu (Shift+F10).
        r.drag(r.lp(660, 565), r.lp(880, 710), move_ms=240, drag_ms=460, step_ms=42, end_hold_ms=380)
        r.key("shift+F10", ms=900)

        r.save(width=880)
    finally:
        app.close()


def desktop_overlays():
    """Showcases GPU-blurred Dialog, ToastHost, 8-way FloatingWindow & standalone OS command popup."""
    app = App(page="overlays", theme="light", accent="indigo")
    try:
        r = Rec(app.win, "desktop-overlays", show_cursor=True)
        r.caption("GPU-blurred in-window Dialog & stacked Toast notifications")
        r.pause(500)

        # Open standard in-window Dialog (GPU Dual-Kawase blur scrim).
        r.click(r.lp(392, 412), ms=280, hold_ms=750)
        # Click Confirm Publish (dismisses dialog and fires green Success toast!).
        r.click(r.lp(790, 488), ms=280, hold_ms=420)
        # Also trigger an Info toast to show clean toast stacking.
        r.click(r.lp(802, 412), ms=240, hold_ms=520)

        # Scroll to in-app FloatingWindow.
        r.scroll_instant(r.lp(760, 420), 12)
        r.caption("FloatingWindow — draggable header & 8-way perimeter resize")
        r.click(r.lp(392, 165), ms=280, hold_ms=450)
        # Drag header slightly left/up, then resize bottom-right corner.
        r.drag(r.lp(640, 282), r.lp(560, 235), move_ms=240, drag_ms=440, step_ms=42, end_hold_ms=250)
        r.drag(r.lp(780, 533), r.lp(890, 600), move_ms=240, drag_ms=440, step_ms=42, end_hold_ms=450)
        # Close the non-blocking FloatingWindow cleanly via the toggle button before switching pages.
        r.click(r.lp(392, 165), ms=240, hold_ms=260)

        # Switch to Desktop & Windows page, scroll to top, and open the standalone native OS popup launcher.
        r.caption("Native OS popup launcher — acronym fuzzy match & Tab actions")
        r.click(r.lp(110, 382), ms=320, hold_ms=260)
        r.scroll_instant(r.lp(760, 420), -14)
        r.frame(280)
        # Allow the new native X11 popup window + Vulkan swapchain to map and present cleanly.
        r.click_and_burst(r.lp(885, 355), move_ms=300, burst_ms=650, step_ms=65)
        r.type("nd", per_char=110)
        r.pause(450)
        r.key("Tab", ms=950)

        r.save(width=880)
    finally:
        app.close()


def pickers_trees_tables():
    """Showcases HSVA ColorPicker, FileDropzone, tri-state Tree & 10,000-row VirtualTable."""
    app = App(page="pickers", theme="light", accent="indigo")
    try:
        r = Rec(app.win, "pickers-trees-tables", show_cursor=True)
        r.caption("HSVA ColorPicker — 2D spectrum, hue bar & live hex preview")
        r.pause(500)

        # Drag across 2D saturation/value spectrum.
        r.drag_path(
            [r.lp(468, 368), r.lp(380, 420), r.lp(495, 395)],
            move_ms=260,
            leg_ms=360,
            step_ms=42,
            end_hold_ms=260,
        )
        # Slide along rainbow hue bar & pick a preset swatch.
        r.drag(r.lp(465, 522), r.lp(355, 522), move_ms=220, drag_ms=420, step_ms=42, end_hold_ms=300)
        r.click(r.lp(435, 648), ms=240, hold_ms=350)

        # Add a simulated file to FileDropzone.
        r.caption("FileDropzone — native OS drag-and-drop & upload status")
        r.click(r.lp(1170, 265), ms=320, hold_ms=550)

        # Switch to Trees, Lists & Tables page.
        r.caption("Hierarchical Tree — cascading tri-state checkboxes & search")
        r.click(r.lp(110, 232), ms=320, hold_ms=480)
        r.click(r.lp(406, 474), ms=260, hold_ms=360)  # Check color_picker.rs
        r.click(r.lp(380, 290), ms=240, hold_ms=160)  # Focus Filter tree...
        r.type("scene", per_char=85)
        r.pause(750)
        r.key("ctrl+a", ms=80)
        r.key("BackSpace", ms=240)

        # Scroll down to 10,000-row VirtualTable & smoothly scroll rows.
        r.caption("VirtualTable (10,000 rows) & VirtualList via uniform_list")
        r.scroll_instant(r.lp(760, 420), 11)
        r.pause(350)
        r.scroll(r.lp(490, 540), 16, per_click_ms=55)
        r.pause(700)

        r.save(width=880)
    finally:
        app.close()


def icons_palette():
    """Showcases all 2,092 bundled Lucide SVGs with live search/spin/codegen & 242-token Palette."""
    app = App(page="icons", theme="light", accent="indigo")
    try:
        r = Rec(app.win, "icons-palette", show_cursor=True)
        r.caption("2,092 zero-copy bundled Lucide SVGs with live Rust codegen")
        r.pause(550)

        # Search icons and select one to inspect its generated snippet.
        r.click(r.lp(410, 378), ms=280, hold_ms=150)
        r.type("rocket", per_char=80)
        r.pause(350)
        r.click(r.lp(360, 575), ms=260, hold_ms=550)

        # Search bell & toggle GPU Ring animation + stroke width.
        r.caption("Live stroke width & GPU-animated Spin / Ring / Pulse modes")
        r.click(r.lp(410, 378), ms=240, hold_ms=100)
        r.key("ctrl+a", ms=60)
        r.key("BackSpace", ms=120)
        r.type("bell", per_char=80)
        r.pause(280)
        r.click(r.lp(360, 575), ms=240, hold_ms=260)
        r.click_and_burst(r.lp(1160, 378), move_ms=280, burst_ms=820, step_ms=50)  # Ring anim

        # Click Charts category chip.
        r.click(r.lp(410, 378), ms=240, hold_ms=80)
        r.key("ctrl+a", ms=60)
        r.key("BackSpace", ms=100)
        r.click(r.lp(755, 420), ms=240, hold_ms=520)  # Charts category

        # Switch to Color Palette (22 hues x 11 shades = 242 constants).
        r.caption("242 zero-cost palette tokens (22 hues × 11 shades 50–950)")
        r.click(r.lp(110, 725), ms=320, hold_ms=550)
        r.click(r.lp(795, 650), ms=280, hold_ms=420)  # Emerald 500
        r.click(r.lp(795, 795), ms=260, hold_ms=850)  # Sky 500

        r.save(width=880)
    finally:
        app.close()


def inputs_autocomplete():
    """Showcases AutoGrowInput, sync/async autocomplete popovers & PathInput Tab completion."""
    app = App(page="inputs", theme="light", accent="indigo")
    try:
        r = Rec(app.win, "inputs-autocomplete", show_cursor=True)
        r.scroll_instant(r.lp(760, 420), 8)
        r.caption("AutoGrowInput — grows row-by-row up to max_rows, then scrolls")
        r.pause(450)

        # Type multi-line text into AutoGrowInput and trigger the 7-line overflow demo.
        r.click(r.lp(415, 195), ms=260, hold_ms=120)
        r.type("Line 1: GPUI", per_char=50)
        r.key("Return", ms=180)
        r.type("Line 2: grows", per_char=50)
        r.key("Return", ms=180)
        r.type("Line 3: scrolls", per_char=50)
        r.pause(280)
        r.click(r.lp(365, 290), ms=240, hold_ms=520)  # Insert 7 lines -> clamps to 5 rows + scroll

        # Scroll so BOTH Autocomplete & PathInput sit cleanly on screen with room for popovers.
        r.scroll_instant(r.lp(760, 420), 7)
        r.caption("Sync fuzzy & debounced async autocomplete with keyboard nav")
        r.click(r.lp(430, 148), ms=280, hold_ms=260)
        r.type("blur", per_char=75)
        r.pause(550)
        r.key("Down", ms=280)
        r.key("Return", ms=340)

        r.click(r.lp(980, 148), ms=280, hold_ms=200)
        r.type("rust", per_char=75)
        r.burst(650, step_ms=65)  # Capture async loading spinner -> results popover
        r.key("Return", ms=360)

        # Async Remote PathInput with shell-style Tab completion (same scroll view!).
        r.caption("PathInput — shell-style Tab completion for local FS & async remote")
        r.click(r.lp(980, 398), ms=280, hold_ms=200)
        r.type("~/pro", per_char=80)
        r.burst(650, step_ms=65)
        r.key("Tab", ms=520)
        r.burst(550, step_ms=65)
        r.pause(750)

        r.save(width=880)
    finally:
        app.close()


def controls_selection():
    """Showcases live Button props + Rust codegen, Switch/Checkbox/Slider & searchable ComboBox."""
    app = App(page="buttons", theme="light", accent="indigo")
    try:
        r = Rec(app.win, "controls-selection", show_cursor=True)
        r.caption("Interactive prop workbenches with live copyable Rust codegen")
        r.pause(450)

        # Toggle Button variants & props while watching live Preview + Generated GPUI Rust update.
        r.click(r.lp(945, 322), ms=260, hold_ms=340)  # Soft
        r.click(r.lp(850, 355), ms=240, hold_ms=340)  # Destructive
        r.click(r.lp(1238, 520), ms=260, hold_ms=300)  # Pill radius
        r.click_and_burst(r.lp(1238, 455), move_ms=240, burst_ms=600, step_ms=55)  # Loading spinner

        # Switch to Toggles, Checks & Radios.
        r.caption("GPU-animated Switch, tri-state Checkbox & spring-synced Slider")
        r.click(r.lp(110, 505), ms=300, hold_ms=420)
        r.click(r.lp(362, 342), ms=260, hold_ms=300)  # Switch OFF
        r.click(r.lp(362, 342), ms=160, hold_ms=320)  # Switch ON
        r.click(r.lp(838, 405), ms=260, hold_ms=360)  # Check 3rd child -> parent becomes Checked
        r.drag(r.lp(1085, 560), r.lp(910, 560), move_ms=240, drag_ms=360, step_ms=42, end_hold_ms=160)
        r.drag(r.lp(910, 560), r.lp(1175, 560), move_ms=120, drag_ms=380, step_ms=42, end_hold_ms=350)

        # Switch to Select & ComboBox.
        r.caption("Grouped Select listbox & inline-searchable multi-tag ComboBox")
        r.click(r.lp(110, 540), ms=300, hold_ms=400)
        r.click(r.lp(410, 325), ms=260, hold_ms=480)  # Open grouped Select
        r.key("Down", ms=260)
        r.key("Return", ms=320)

        r.click(r.lp(960, 425), ms=280, hold_ms=240)  # Multi-select ComboBox
        r.type("vulkan", per_char=80)
        r.pause(350)
        r.key("Return", ms=420)
        r.click(r.lp(860, 495), ms=260, hold_ms=750)  # Add "lucide" Tag

        r.save(width=880)
    finally:
        app.close()


def media_tour_extras():
    """Showcases Popconfirm, Spotlight Tour, GPU-blurred ImagePreview, Carousel, QRCode & FAB."""
    app = App(page="media", theme="light", accent="indigo")
    try:
        r = Rec(app.win, "media-tour-extras", show_cursor=True)
        r.caption("Popconfirm inline guard & interactive Spotlight Tour walkthrough")
        r.pause(450)

        # Popconfirm inline confirmation popover.
        r.click(r.lp(360, 315), ms=260, hold_ms=650)
        r.key("Escape", ms=240)

        # Launch interactive Spotlight Tour and step through targets.
        r.click(r.lp(375, 358), ms=260, hold_ms=750)
        r.key("Right", ms=750)
        r.key("Escape", ms=280)

        # Open GPU-blurred ImagePreview lightbox, advance slide, rotate 90°, zoom in.
        r.caption("GPU-blurred ImagePreview lightbox — step, rotate & zoom")
        r.click(r.lp(865, 355), ms=280, hold_ms=650)
        r.key("Right", ms=550)
        r.key("r", ms=550)
        r.key("plus", ms=600)
        r.key("Escape", ms=280)

        # Advance Carousel slide deck.
        r.caption("Interactive Carousel slide deck & live pure-Rust QRCode")
        r.click(r.lp(1227, 772), ms=280, hold_ms=520)
        r.click(r.lp(1227, 772), ms=160, hold_ms=520)

        # Scroll down to live QRCode & Watermark + speed-dial FloatButtonGroup FAB.
        r.scroll_instant(r.lp(760, 420), 22)
        r.caption("Live ISO/IEC 18004 QRCode, Watermark & speed-dial FloatButtonGroup")
        r.click(r.lp(540, 588), ms=260, hold_ms=120)
        r.key("End", ms=80)
        r.type("/releases", per_char=70)
        r.pause(400)
        r.click(r.lp(1216, 755), ms=300, hold_ms=900)  # Open speed-dial FAB

        r.save(width=880)
    finally:
        app.close()


def split_wizard_desktop():
    """Showcases nested SplitPane, ContextMenu, Stepper, PinInput, Rating & GPU ActivityBadge."""
    app = App(page="blur", theme="light", accent="indigo")
    try:
        r = Rec(app.win, "split-wizard-desktop", show_cursor=True)
        r.scroll_instant(r.lp(760, 420), 34)
        r.caption("Nested SplitPane (drag-to-resize) & right-click ContextMenu")
        r.pause(450)

        # Drag vertical and nested horizontal SplitPane dividers.
        r.drag(r.lp(697, 680), r.lp(540, 680), move_ms=260, drag_ms=420, step_ms=42, end_hold_ms=180)
        r.drag(r.lp(540, 680), r.lp(770, 680), move_ms=100, drag_ms=420, step_ms=42, end_hold_ms=200)
        r.drag(r.lp(1015, 696), r.lp(1015, 640), move_ms=220, drag_ms=340, step_ms=42, end_hold_ms=220)

        # Right-click ContextMenu box.
        r.right_click(r.lp(985, 375), ms=260, hold_ms=700)
        r.key("Escape", ms=240)

        # Scroll down to Stepper wizard, NumberInput, segmented PinInput & Rating.
        r.scroll_instant(r.lp(760, 420), 11)
        r.caption("Stepper wizard, auto-advancing PinInput (OTP) & star Rating")
        r.click(r.lp(1215, 465), ms=260, hold_ms=380)  # Step 2 -> 3
        r.click(r.lp(1215, 465), ms=140, hold_ms=420)  # Step 3 -> 4

        # Type 6-digit OTP into PinInput + click 5th star on Rating.
        r.click(r.lp(825, 695), ms=260, hold_ms=140)
        r.type("482916", per_char=85)
        r.pause(300)
        r.click(r.lp(925, 755), ms=240, hold_ms=450)

        # Switch to Desktop & Windows scrolled cleanly to ActivityBadge, FloatingToolbar & ConfirmButton.
        r.caption("GPU ActivityBadge (bell ring + spin), Swatches & ConfirmButton")
        r.click(r.lp(110, 382), ms=300, hold_ms=160)
        r.scroll_instant(r.lp(760, 420), -60)
        r.scroll_instant(r.lp(760, 420), 22)
        r.burst(650, step_ms=55)  # Capture GPU bell ring + spinning icons
        r.click_and_burst(r.lp(458, 170), move_ms=260, burst_ms=700, step_ms=55)  # 24px badges
        r.click(r.lp(348, 635), ms=260, hold_ms=320)  # ColorSwatchPopover swatch
        r.click(r.lp(595, 655), ms=240, hold_ms=850)  # ConfirmButton arming state

        r.save(width=880)
    finally:
        app.close()


ALL = {
    "theme-transitions": theme_transitions,
    "liquid-glass-blur": liquid_glass_blur,
    "analytics-charts": analytics_charts,
    "ai-components": ai_components,
    "freeform-canvas-dnd": freeform_canvas_dnd,
    "desktop-overlays": desktop_overlays,
    "pickers-trees-tables": pickers_trees_tables,
    "icons-palette": icons_palette,
    "inputs-autocomplete": inputs_autocomplete,
    "controls-selection": controls_selection,
    "media-tour-extras": media_tour_extras,
    "split-wizard-desktop": split_wizard_desktop,
}
