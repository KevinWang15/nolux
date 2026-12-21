"""Package the release executable and reproducible Rust/GPUI source tree for Nolux."""
from pathlib import Path
import re
import shutil
import zipfile

root = Path(__file__).resolve().parent.parent
workspace = root.parent
gpui = workspace / "third_party" / "gpui-src"
dist = root / "dist"
dist.mkdir(exist_ok=True)

match = re.search(r'^version\s*=\s*"([^"]+)"', (root / "Cargo.toml").read_text(), re.MULTILINE)
if not match:
    raise SystemExit("Could not read version from Cargo.toml")
version = match.group(1)
tag = f"Nolux-v{version}"

exe_candidates = [
    root / "target" / "x86_64-pc-windows-gnu" / "release" / "Nolux.exe",
    root / "target" / "release" / "Nolux.exe",
]
exe_src = next((p for p in exe_candidates if p.exists()), None)
if exe_src is None:
    raise SystemExit("Nolux.exe release binary not found; run cargo build --release first")

exe_out = dist / f"{tag}-windows.exe"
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

archive_path = dist / f"{tag}-source.zip"
with zipfile.ZipFile(archive_path, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as archive:
    for path in files:
        archive.write(path, Path(f"{tag}/nolux") / path.relative_to(root))
    for path in fork_files:
        archive.write(
            path,
            Path(f"{tag}/third_party/gpui-src") / path.relative_to(gpui),
        )

print(f"Packaged {len(files)} app files and {len(fork_files)} GPUI fork files")
for path in [exe_out, archive_path]:
    print(f"{path.name}: {path.stat().st_size:,} bytes")
