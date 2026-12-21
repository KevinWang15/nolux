"""Package the release executable and reproducible Rust/GPUI source tree for Nolux."""
from pathlib import Path
import shutil
import zipfile

root = Path(__file__).resolve().parent.parent
workspace = root.parent
gpui = workspace / "third_party" / "gpui-src"
dist = root / "dist"
dist.mkdir(exist_ok=True)

exe_candidates = [
    root / "target" / "x86_64-pc-windows-gnu" / "release" / "Nolux.exe",
    root / "target" / "release" / "Nolux.exe",
]
exe_src = next((p for p in exe_candidates if p.exists()), None)
if exe_src is None:
    raise SystemExit("Nolux.exe release binary not found; run cargo build --release first")

exe_out = dist / "Nolux-v3.0-windows.exe"
shutil.copy2(exe_src, exe_out)

files = [
    root / "Cargo.toml",
    root / "Cargo.lock",
    root / "build.rs",
    root / "MACOS_HANDOVER.md",
    root / ".cargo" / "config.toml",
]
files += sorted(p for p in (root / "assets").glob("*") if p.is_file())
files += sorted((root / "src").rglob("*.rs"))
files += sorted(p for p in (root / "tools").glob("*") if p.is_file())
fork_files = sorted(
    path
    for path in gpui.rglob("*")
    if path.is_file() and not {".git", "target"}.intersection(path.parts)
)

archive_path = dist / "Nolux-v3.0-source.zip"
with zipfile.ZipFile(archive_path, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as archive:
    for path in files:
        archive.write(path, Path("Nolux-v3.0/nolux") / path.relative_to(root))
    for path in fork_files:
        archive.write(
            path,
            Path("Nolux-v3.0/third_party/gpui-src") / path.relative_to(gpui),
        )

print(f"Packaged {len(files)} app files and {len(fork_files)} GPUI fork files")
for path in [exe_out, archive_path]:
    print(f"{path.name}: {path.stat().st_size:,} bytes")
