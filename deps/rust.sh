set -eu
cd deps
for part in cargo rust-std rustc; do
 f=$part-1.96.0-x86_64-unknown-linux-gnu.tar.xz
 for obj in "$f.sha256" "$f"; do curl -fsSL "https://static.rust-lang.org/dist/$obj" -o "$obj"; done
 sha256sum -c "$f.sha256"
done
