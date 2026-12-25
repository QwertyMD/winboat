#!/usr/bin/env bash
set -euo pipefail

REPO="${WINBOAT_REPO:-QwertyMD/winboat}"
VERSION="${WINBOAT_VERSION:-latest}"
TARBALL_PATH=""
INSTALL_DEPS=false
INSTALL_SHARED_GPU=false

while [[ $# -gt 0 ]]; do
    case "$1" in
        --version)
            VERSION="${2:?--version requires a value (e.g. v0.9.5)}"
            shift 2
            ;;
        --tarball)
            TARBALL_PATH="${2:?--tarball requires a file path}"
            shift 2
            ;;
        --deps)
            INSTALL_DEPS=true
            shift
            ;;
        --shared-gpu)
            INSTALL_SHARED_GPU=true
            shift
            ;;
        -h|--help)
            cat <<'EOF'
Usage: install.sh [OPTIONS]

Installs the precompiled WinBoat Linux binary release (no compilation required).

Options:
  --version <tag>   Release tag to install (default: latest, e.g. v0.10.0)
  --tarball <path>  Install from a local winboat-linux-*.tar.gz archive
  --deps            Install Arch/CachyOS runtime packages via pacman (includes samba, tigervnc, vulkan-tools, zstd)
  --shared-gpu      Install the Apache-2.0 accel-virt runtime (user-local) for shared dynamic GPU without VFIO locking
  -h, --help        Show this help message
EOF
            exit 0
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 1
            ;;
    esac
done

UNAME_M="$(uname -m)"
case "$UNAME_M" in
    x86_64|amd64)
        ARCH="x86_64"
        ;;
    aarch64|arm64)
        ARCH="aarch64"
        ;;
    *)
        echo "Unsupported CPU architecture: $UNAME_M" >&2
        exit 1
        ;;
esac

if $INSTALL_DEPS; then
    if command -v pacman >/dev/null 2>&1; then
        echo "==> Installing Arch/CachyOS runtime dependencies..."
        sudo pacman -S --needed \
            webkit2gtk-4.1 gtk3 libsoup3 \
            qemu-desktop edk2-ovmf swtpm freerdp \
            pciutils usbutils samba tigervnc vulkan-tools zstd
        if getent group kvm >/dev/null 2>&1 && ! id -nG "$USER" | grep -qw kvm; then
            echo "==> Adding $USER to kvm group..."
            sudo usermod -aG kvm "$USER"
        fi
    else
        echo "Warning: --deps currently supports Arch/CachyOS (pacman) only. Install runtime deps manually." >&2
    fi
fi

command -v tar >/dev/null 2>&1 || { echo "Missing required tool: tar" >&2; exit 1; }

DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
INSTALL_DIR="$DATA_HOME/winboat"
WB_APP_DIR="$DATA_HOME/winboat-app"
BIN_DIR="$HOME/.local/bin"
APPS_DIR="$DATA_HOME/applications"
ICON_PNG_DIR="$DATA_HOME/icons/hicolor/128x128/apps"
ICON_SVG_DIR="$DATA_HOME/icons/hicolor/scalable/apps"

TMP_DIR="$(mktemp -d)"
cleanup() {
    rm -rf "$TMP_DIR"
}
trap cleanup EXIT

if $INSTALL_SHARED_GPU; then
    echo "==> Installing Apache-2.0 accel-virt Shared GPU runtime (from acceleration3/linux-subsystem-windows)..."
    LSW_TAG="${WINBOAT_LSW_TAG:-v0.3.5}"
    LSW_ARCHIVE="$TMP_DIR/lsw-${LSW_TAG}-x86_64.tar.zst"
    LSW_URL="https://github.com/acceleration3/linux-subsystem-windows/releases/download/${LSW_TAG}/lsw-${LSW_TAG#v}-x86_64.tar.zst"
    curl -fSL --retry 2 "$LSW_URL" -o "$LSW_ARCHIVE"
    curl -fsSL "${LSW_URL}.sha256" -o "${LSW_ARCHIVE}.sha256" 2>/dev/null || true
    if [[ -f "${LSW_ARCHIVE}.sha256" ]] && command -v sha256sum >/dev/null 2>&1; then
        EXP_SHA="$(awk '{print $1}' "${LSW_ARCHIVE}.sha256")"
        ACT_SHA="$(sha256sum "$LSW_ARCHIVE" | awk '{print $1}')"
        if [[ "$EXP_SHA" != "$ACT_SHA" ]]; then
            echo "SHA-256 mismatch for accel-virt runtime!" >&2
            exit 1
        fi
    fi
    RT_STAGE="$TMP_DIR/gpu-runtime-stage"
    RT_DIR="$WB_APP_DIR/gpu-runtime"
    mkdir -p "$RT_STAGE" "$WB_APP_DIR"
    tar --zstd -xf "$LSW_ARCHIVE" --strip-components=1 -C "$RT_STAGE" \
        usr/bin/lsw-qemu-system-x86_64 \
        usr/lib/lsw/accel-virt \
        usr/share/lsw/guest/av-drivers \
        usr/share/lsw/guest/balloon \
        usr/share/lsw/guest/loaders \
        usr/share/licenses/lsw
    echo "$LSW_TAG" > "$RT_STAGE/VERSION"
    rm -rf "$RT_DIR"
    mv "$RT_STAGE" "$RT_DIR"
    echo "==> Shared GPU runtime installed to $RT_DIR"
fi

ASSET_NAME="winboat-linux-${ARCH}.tar.gz"
ARCHIVE="$TMP_DIR/$ASSET_NAME"
SHA_FILE="$TMP_DIR/${ASSET_NAME}.sha256"

if [[ -n "$TARBALL_PATH" ]]; then
    if [[ ! -f "$TARBALL_PATH" ]]; then
        echo "Tarball not found: $TARBALL_PATH" >&2
        exit 1
    fi
    cp "$TARBALL_PATH" "$ARCHIVE"
    if [[ -f "${TARBALL_PATH}.sha256" ]]; then
        cp "${TARBALL_PATH}.sha256" "$SHA_FILE"
    fi
else
    command -v curl >/dev/null 2>&1 || { echo "Missing required tool: curl" >&2; exit 1; }
    if [[ "$VERSION" == "latest" ]]; then
        BASE_URL="https://github.com/${REPO}/releases/latest/download"
    else
        BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"
    fi
    ARCHIVE_URL="${BASE_URL}/${ASSET_NAME}"
    SHA_URL="${BASE_URL}/${ASSET_NAME}.sha256"

    echo "==> Downloading precompiled WinBoat ($VERSION, $ARCH) from $ARCHIVE_URL..."
    if ! curl -fSL --retry 2 "$ARCHIVE_URL" -o "$ARCHIVE"; then
        echo "Failed to download $ARCHIVE_URL" >&2
        echo "Ensure a release for $VERSION ($ASSET_NAME) is published on GitHub or pass --tarball <path>." >&2
        exit 1
    fi
    curl -fsSL "$SHA_URL" -o "$SHA_FILE" 2>/dev/null || true
fi

if [[ -f "$SHA_FILE" ]] && command -v sha256sum >/dev/null 2>&1; then
    echo "==> Verifying SHA-256 checksum..."
    (cd "$TMP_DIR" && sha256sum -c "$(basename "$SHA_FILE")")
fi

ARCHIVE_HAS_GUEST_SERVER=false
if tar -tzf "$ARCHIVE" | grep -qE '^(\./)?guest_server/'; then
    ARCHIVE_HAS_GUEST_SERVER=true
fi
SAVED_GUEST_SERVER=""
if ! $ARCHIVE_HAS_GUEST_SERVER && [[ -d "$INSTALL_DIR/guest_server" ]]; then
    SAVED_GUEST_SERVER="$TMP_DIR/saved_guest_server"
    cp -a "$INSTALL_DIR/guest_server" "$SAVED_GUEST_SERVER"
fi

rm -rf "$INSTALL_DIR"
mkdir -p "$INSTALL_DIR" "$BIN_DIR" "$APPS_DIR" "$ICON_PNG_DIR" "$ICON_SVG_DIR"

echo "==> Extracting WinBoat to $INSTALL_DIR..."
tar -xzf "$ARCHIVE" -C "$INSTALL_DIR"
if [[ -n "$SAVED_GUEST_SERVER" ]] && [[ ! -d "$INSTALL_DIR/guest_server" ]]; then
    cp -a "$SAVED_GUEST_SERVER" "$INSTALL_DIR/guest_server"
fi
chmod 0755 "$INSTALL_DIR/winboat"
ln -sf "$INSTALL_DIR/winboat" "$BIN_DIR/winboat"

if [[ -f "$INSTALL_DIR/icons/winboat.png" ]]; then
    install -m 0644 "$INSTALL_DIR/icons/winboat.png" "$ICON_PNG_DIR/winboat.png"
fi
if [[ -f "$INSTALL_DIR/icons/winboat.svg" ]]; then
    install -m 0644 "$INSTALL_DIR/icons/winboat.svg" "$ICON_SVG_DIR/winboat.svg"
fi

cat > "$APPS_DIR/winboat.desktop" <<EOF
[Desktop Entry]
Name=WinBoat
Comment=Run a direct Windows Desktop on Linux with dynamic host-shared CPU, RAM, storage, and GPU
Exec=$BIN_DIR/winboat
Icon=winboat
Terminal=false
Type=Application
Categories=Utility;System;
Keywords=windows;desktop;vm;qemu;kvm;dynamic;gpu;accel-virt;rdp;vnc;
EOF

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APPS_DIR" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$DATA_HOME/icons/hicolor" >/dev/null 2>&1 || true
fi

echo ""
echo "WinBoat installed."
echo "  Binary:  $BIN_DIR/winboat"
echo "  App dir: $INSTALL_DIR"
if [[ ":$PATH:" != *":$BIN_DIR:"* ]]; then
    echo "  Note: Add $BIN_DIR to your PATH (e.g. export PATH=\"\$HOME/.local/bin:\$PATH\")."
fi

MISSING_RT=()
for rt in qemu-system-x86_64 qemu-img swtpm; do
    command -v "$rt" >/dev/null 2>&1 || MISSING_RT+=("$rt")
done
if ! command -v xfreerdp3 >/dev/null 2>&1 && ! command -v xfreerdp >/dev/null 2>&1; then
    MISSING_RT+=("freerdp3")
fi
if [[ ${#MISSING_RT[@]} -gt 0 ]]; then
    echo "  Missing runtime tools: ${MISSING_RT[*]} (re-run with --deps on Arch/CachyOS)."
fi
