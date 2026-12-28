#!/usr/bin/env bash
# Assemble from the Linux Mint build. No client invocation or installation.
set -euo pipefail
cd "$(dirname "$0")/../.."
source scripts/qt/env.sh
: "${QT_ROOT:?Linux Mint Qt SDK required}"
QT_ROOT="$ROOT/tools/qt-kde"
test -f "$QT_ROOT/lib/libQt6Core.so.6.12.1"
name=TMTX-CachyOS-KDE-x86_64
mkdir -p release
stage=$(mktemp -d "$ROOT/deps/kde.XXXXXX")
dest=$stage/$name
mkdir -p "$dest"/{lib,plugins,licenses}
strip --strip-unneeded -o "$dest/TMTX" build/TeleMatrix
patchelf --set-rpath '$ORIGIN/lib' "$dest/TMTX"
printf '[Paths]\nPrefix=.\nLibraries=lib\nPlugins=plugins\n' >"$dest/qt.conf"
for group in wayland-decoration-client wayland-graphics-integration-client wayland-shell-integration tls iconengines; do
    cp -r "$QT_ROOT/plugins/$group" "$dest/plugins/"
done
for file in platforms/libqwayland.so multimedia/libffmpegmediaplugin.so \
    platformthemes/libqxdgdesktopportal.so imageformats/libq{gif,ico,jpeg,svg,webp}.so; do
    install -Dm755 "$QT_ROOT/plugins/$file" "$dest/plugins/$file"
done
cp -L tools/lib/lib{avcodec.so.61,avformat.so.61,avutil.so.59,swscale.so.8,swresample.so.5} "$dest/lib/"
cp -L "$QT_ROOT"/lib/libQt6FFmpegStub-*.so.* "$dest/lib/"
cp -L "$QT_ROOT"/lib/lib{avcodec.so.63,avformat.so.63,avutil.so.61,swscale.so.10,swresample.so.7} "$dest/lib/"
cp -L "$QT_ROOT"/libicu{uc,i18n,data}.so.73 /usr/lib/x86_64-linux-gnu/lib{crypto,ssl}.so.3 "$dest/lib/"
cp src/{LICENSE,LEGAL,THIRD_PARTY_NOTICES.md} "$dest/licenses/"
cp /usr/share/doc/libssl3t64/copyright "$dest/licenses/OpenSSL"
cp deps/ffmpeg-7.1.6/COPYING.LGPLv2.1 "$dest/licenses/FFmpeg"
cp /usr/share/common-licenses/LGPL-3 "$dest/licenses/Qt"
cp docs/qt/KDE.md docs/qt/KDE.ru.md scripts/qt/power-check.py "$dest/"
# Walk DT_NEEDED without executing the client. Never import system Qt plugins.
python3 - "$dest" "$QT_ROOT" <<'PY'
from pathlib import Path
import re,shutil,subprocess,sys
dest,qt=map(Path,sys.argv[1:])
queue=[dest/'TMTX',*dest.glob('plugins/*/*.so')]
while queue:
    elf=queue.pop()
    data=subprocess.check_output(['readelf','-d',elf],text=True)
    for name in re.findall(r'NEEDED.*?\[(libQt6\w+\.so\.6)\]',data):
        lib=dest/'lib'/name
        if not lib.exists():
            shutil.copy2(qt/'lib'/name,lib)
            queue.append(lib)
PY
# Plugins also resolve their dependencies inside this package.
for file in "$dest"/lib/lib{av*,sw*}; do
    patchelf --set-rpath '$ORIGIN' "$file"
done
for file in "$dest"/plugins/*/*.so; do
    patchelf --set-rpath '$ORIGIN/../../lib' "$file"
done
# Remove absolute workspace prefixes from Rust panic locations and
# FFmpeg configuration strings without changing offsets in the ELF.
python3 - "$dest" <<'REMAP'
from pathlib import Path
import sys
dest = Path(sys.argv[1])
root = bytes(Path.cwd())
if len(root) > 10:
    alias = b"/build/" + b"_" * (len(root) - 10) + b"src"
    for binary in [dest/'TMTX', *dest.glob('lib/libav*.so.??'), *dest.glob('lib/libsw*.so.?')]:
        data = binary.read_bytes()
        if root in data:
            binary.write_bytes(data.replace(root, alias))
REMAP
unset LD_LIBRARY_PATH
for file in "$dest"/TMTX "$dest"/plugins/*/*.so; do
    /lib64/ld-linux-x86-64.so.2 --list "$file" || exit 1
done >artifacts/kde-libraries.txt
if grep -E 'not found|=> /usr/lib/.*libQt6|/tools/' artifacts/kde-libraries.txt; then exit 1; fi
readelf -d "$dest/TMTX" >artifacts/kde-dynamic.txt
test "$(patchelf --print-rpath "$dest/TMTX")" = '$ORIGIN/lib'
cat >"$dest/wayland.sh" <<'RUN'
#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")"
: "${WAYLAND_DISPLAY:?Wayland session required}"
unset QT_PLUGIN_PATH QT_QPA_PLATFORM_PLUGIN_PATH QML2_IMPORT_PATH LD_LIBRARY_PATH
export QT_QPA_PLATFORM=wayland QT_MEDIA_BACKEND=ffmpeg
exec ./TMTX "$@"
RUN
chmod +x "$dest/wayland.sh"
(cd "$dest"; find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS; sha256sum --quiet -c SHA256SUMS)
tar --mode=go-w --owner=0 --group=0 -C "$stage" -czf "release/$name.tar.gz" "$name"
(cd release; sha256sum "$name.tar.gz" >"$name.tar.gz.sha256")
echo "$dest"
