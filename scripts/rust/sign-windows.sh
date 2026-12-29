#!/usr/bin/env bash
# The Windows updater verifies a signature on one canonical sha256sum line.
set -euo pipefail
cd "$(dirname "$0")/../.."
v=${1:?version}
[[ $v =~ ^[0-9]+\.[0-9]+\.[0-9]+-[1-9][0-9]*$ ]]
export GNUPGHOME="${TMTX_SIGN_HOME:-$PWD/.env.tmtx/sign}"
key=B0087791464AF8BD10BB8F571BD49CAAD78228ED
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
gpg --batch --dearmor <packaging/arch/tmtx.asc >"$work/key.gpg"
cd release/windows
name=tmtx-$v-windows-x64.exe
sha256sum "$name" >"$work/manifest"
gpg --batch --local-user "$key" --detach-sign -o "$work/$name.sig" "$work/manifest"
gpgv --keyring "$work/key.gpg" "$work/$name.sig" "$work/manifest"
mv "$work/$name.sig" .
