#!/usr/bin/env bash
set -euo pipefail

OFFLINE=false
OUT_DIR="dist-release"

while [[ $# -gt 0 ]]; do
    case "$1" in
        --offline)
            OFFLINE=true
            shift
            ;;
        --out)
            OUT_DIR="${2:?--out requires a directory}"
            shift 2
            ;;
        -h|--help)
            cat <<'EOF'
Usage: package-release.sh [OPTIONS]

Builds the WinBoat frontend, optional guest_server, and release Rust binary,
then packages them into dist-release/winboat-linux-<arch>.tar.gz + .sha256.

Options:
  --offline       Pass --offline to cargo build
  --out <dir>     Output directory (default: dist-release)
  -h, --help      Show this help message
EOF
            exit 0
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 1
            ;;
    esac
done

ARCH="$(uname -m)"
case "$ARCH" in
    x86_64|amd64) ARCH="x86_64" ;;
    aarch64|arm64) ARCH="aarch64" ;;
esac

echo "==> Building frontend..."
./node_modules/.bin/vite build

if command -v go >/dev/null 2>&1 && [[ -f build-guest-server.sh ]]; then
    echo "==> Building guest_server..."
    bash build-guest-server.sh
else
    echo "==> Skipping guest_server build (go not found)."
fi

echo "==> Building Rust release binary..."
CARGO_ARGS=(build --release --manifest-path src-tauri/Cargo.toml --features custom-protocol)
if $OFFLINE; then
    CARGO_ARGS+=(--offline)
fi
cargo "${CARGO_ARGS[@]}"

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

mkdir -p "$STAGE/data" "$STAGE/icons" "$OUT_DIR"
install -m 0755 src-tauri/target/release/winboat "$STAGE/winboat"
install -m 0644 data/usb.ids "$STAGE/data/usb.ids"
if [[ -d guest_server/dist ]]; then
    cp -r guest_server/dist "$STAGE/guest_server"
fi
if [[ -f src-tauri/icons/128x128.png ]]; then
    install -m 0644 src-tauri/icons/128x128.png "$STAGE/icons/winboat.png"
fi
if [[ -f icons/winboat_logo.svg ]]; then
    install -m 0644 icons/winboat_logo.svg "$STAGE/icons/winboat.svg"
fi

ASSET="winboat-linux-${ARCH}.tar.gz"
tar -C "$STAGE" -czf "$OUT_DIR/$ASSET" .
(cd "$OUT_DIR" && sha256sum "$ASSET" > "${ASSET}.sha256")

echo "Packaged:"
ls -lh "$OUT_DIR/$ASSET" "$OUT_DIR/${ASSET}.sha256"
