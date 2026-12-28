"""Resolve a packaged launcher with Mint-Y, without a pixmaps or desktop session fallback."""
import os
import sys
import tempfile
import subprocess
from pathlib import Path

import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gio, Gtk

name = "tmtx-rust-preview"
for package in sys.argv[1:]:
    with tempfile.TemporaryDirectory() as work:
        subprocess.run(["dpkg-deb", "-x", package, work], check=True)
        share = Path(work) / "usr/share"
        desktop = share / "applications" / (name + ".desktop")
        subprocess.run(["desktop-file-validate", desktop], check=True)
        os.environ["PATH"] = str(share.parent / "bin") + os.pathsep + os.environ["PATH"]
        entry = Gio.DesktopAppInfo.new_from_filename(str(desktop))
        assert entry.get_name() == "TMTX"
        assert entry.get_executable() == name
        assert entry.get_icon().to_string() == name
        assert entry.get_startup_wm_class() == name
        icons = share / "icons"
        subprocess.run(["gtk-update-icon-cache", "-qt", icons / "hicolor"], check=True)
        theme = Gtk.IconTheme.new()
        theme.set_search_path([str(icons), "/usr/share/icons"])
        theme.set_custom_theme("Mint-Y")
        for size in (16, 22, 24, 32, 48, 64, 96, 128, 256):
            info = theme.lookup_by_gicon(entry.get_icon(), size, Gtk.IconLookupFlags.FORCE_SIZE)
            assert info and Path(info.get_filename()).is_relative_to(icons / "hicolor"), size
            pixbuf = info.load_icon()
            assert pixbuf.get_width() == pixbuf.get_height() == size
            assert pixbuf.get_has_alpha()
        print(package, "Mint-Y launcher OK")
