"""Check Cinnamon menu icons independently of the themed panel icons."""
import os
import sys
import tempfile
import subprocess
from pathlib import Path

import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gio, Gtk

name = "tmtx"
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
        assert entry.get_startup_wm_class() == name
        icon = entry.get_icon()
        target = (share.parent / "lib" / name / "target").read_text().split()[0]
        if target in {"24.04", "26.04"}:
            # A FileIcon bypasses Cinnamon's lookup by name even on first install.
            assert isinstance(icon, Gio.FileIcon)
            path = icon.get_file().get_path()
            assert path == f"/usr/share/pixmaps/{name}.png"
            staged = Gio.FileIcon.new(Gio.File.new_for_path(work + path))
            empty = Gtk.IconTheme.new()
            empty.set_search_path([])
            for size in (32, 48, 64):
                info = empty.lookup_by_gicon(staged, size, Gtk.IconLookupFlags.FORCE_SIZE)
                assert info and info.get_filename() == work + path
                pixbuf = info.load_icon()
                assert pixbuf.get_width() == pixbuf.get_height() == size
                assert pixbuf.get_has_alpha()
        else:
            assert icon.to_string() == name
        icons = share / "icons"
        subprocess.run(["gtk-update-icon-cache", "--quiet", "--ignore-theme-index", icons / "hicolor"], check=True)
        theme = Gtk.IconTheme.new()
        theme.set_search_path([str(icons), "/usr/share/icons"])
        theme.set_custom_theme("Mint-Y")
        for size in (16, 22, 24, 32, 48, 64, 96, 128, 256):
            info = theme.lookup_icon(name, size, Gtk.IconLookupFlags.FORCE_SIZE)
            assert info and Path(info.get_filename()).is_relative_to(icons / "hicolor"), size
            pixbuf = info.load_icon()
            assert pixbuf.get_width() == pixbuf.get_height() == size
            assert pixbuf.get_has_alpha()
        print(package, "Mint-Y launcher OK")
