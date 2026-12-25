#!/bin/bash
set -eu
bin=${1:-$(find src/rust/target/debug/deps -name 'telematrix_protocol-*' -type f -executable -printf '%T@ %p\n' | sort -rn | head -1 | cut -d' ' -f2-)}
lib64=usr/lib
[[ -e /usr/lib64/ld-linux-x86-64.so.2 ]] && lib64=usr/lib64
test -n "$bin"
ulimit -c 0
exec bwrap --unshare-all --die-with-parent --new-session --cap-drop ALL \
 --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib --symlink "$lib64" /lib64 \
 --proc /proc --dev /dev --tmpfs /tmp --tmpfs /home --dir /home/test \
 --ro-bind /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt --ro-bind "$PWD/$bin" /test --ro-bind "$PWD/tools/lib" /libs \
 --clearenv --setenv HOME /home/test --setenv PATH /usr/bin --setenv LANG C.UTF-8 \
 --setenv RUST_MIN_STACK 16777216 --setenv LD_LIBRARY_PATH /libs --chdir /home/test /test
