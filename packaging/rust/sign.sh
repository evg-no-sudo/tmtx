#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
rev=${1:?revision}
[[ $rev =~ ^[1-9][0-9]*$ ]]
key=B0087791464AF8BD10BB8F571BD49CAAD78228ED
export GNUPGHOME="${TMTX_SIGN_HOME:-$PWD/.env.telematrix/sign}"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
gpg --batch --dearmor <packaging/arch/tmtx.asc >"$tmp/key.gpg"
cd release/rust
packages=(tmtx-rust-preview-0.1.0-"$rev"-x86_64.pkg.tar.zst tmtx-rust-preview_0.1.0-"$rev"-ubuntu{24.04,26.04}_amd64.deb)
if (( 10#$rev >= 25 )); then
    packages+=(tmtx-rust-preview_0.1.0-"$rev"-debian{10,11,12,13}_amd64.deb)
fi
for pkg in "${packages[@]}"; do
    test -s "$pkg"
done
for pkg in "${packages[@]}"; do
    gpg --batch --local-user "$key" --detach-sign -o "$tmp/$pkg.sig" "$pkg"
    gpgv --keyring "$tmp/key.gpg" "$tmp/$pkg.sig" "$pkg"
    mv "$tmp/$pkg.sig" .
done
