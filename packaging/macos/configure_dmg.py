#!/usr/bin/env python3
"""Write a Finder .DS_Store for the Nolux macOS DMG volume without requiring Finder GUI.

Sets the 660x400 content window geometry (660x428 including Finder titlebar), forces
icon view, hides toolbar/sidebar/status/path bars, attaches the HiDPI
.background/background.tiff alias, and positions `Nolux.app` and `Applications` to
align with `dmg-background.svg`.

Usage:
  configure_dmg.py <mount_dir> <app_name> <background_relpath>
"""
import sys
from pathlib import Path

from ds_store import DSStore
from mac_alias import Alias


WINDOW_X = 160
WINDOW_Y = 140
CONTENT_W = 660
CONTENT_H = 400
TITLEBAR_H = 28

APP_POS = (185, 190)
APPS_POS = (475, 190)
HIDDEN_POS = (185, 620)


def configure_dmg(mount_dir: Path, app_name: str, bg_relpath: str) -> None:
    bg_path = mount_dir / bg_relpath
    if not bg_path.is_file():
        raise FileNotFoundError(f"DMG background image not found on mounted volume: {bg_path}")

    bg_alias = Alias.for_file(str(bg_path)).to_bytes()
    ds_path = mount_dir / ".DS_Store"

    with DSStore.open(str(ds_path), "w+") as d:
        d["."]["vSrn"] = ("long", 1)
        d["."]["icvl"] = (b"type", b"icnv")
        d["."]["vstl"] = (b"type", b"icnv")
        d["."]["bwsp"] = {
            "ContainerShowSidebar": False,
            "PreviewPaneVisibility": False,
            "ShowPathbar": False,
            "ShowSidebar": False,
            "ShowStatusBar": False,
            "ShowTabView": False,
            "ShowToolbar": False,
            "SidebarWidth": 180,
            "WindowBounds": (
                f"{{{{{WINDOW_X}, {WINDOW_Y}}}, {{{CONTENT_W}, {CONTENT_H + TITLEBAR_H}}}}}"
            ),
        }
        d["."]["icvp"] = {
            "arrangeBy": "none",
            "backgroundColorBlue": 0.067,
            "backgroundColorGreen": 0.047,
            "backgroundColorRed": 0.031,
            "backgroundImageAlias": bg_alias,
            "backgroundType": 2,
            "gridOffsetX": 0.0,
            "gridOffsetY": 0.0,
            "gridSpacing": 100.0,
            "iconSize": 128.0,
            "labelOnBottom": True,
            "scrollPositionX": 0.0,
            "scrollPositionY": 0.0,
            "showIconPreview": True,
            "showItemInfo": False,
            "textSize": 13.0,
            "viewOptionsVersion": 1,
        }

        d[f"{app_name}.app"]["Iloc"] = APP_POS
        d["Applications"]["Iloc"] = APPS_POS

        for hidden in (".background", ".VolumeIcon.icns", ".fseventsd", ".Trashes"):
            if (mount_dir / hidden).exists():
                d[hidden]["Iloc"] = HIDDEN_POS


def main() -> None:
    if len(sys.argv) != 4:
        sys.exit(f"Usage: {sys.argv[0]} <mount_dir> <app_name> <background_relpath>")
    configure_dmg(Path(sys.argv[1]), sys.argv[2], sys.argv[3])


if __name__ == "__main__":
    main()
