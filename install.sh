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
  --version <tag>   Release tag to install (default: latest, e.g. v0.11.0)
  --tarball <path>  Install from a local winboat-linux-*.tar.gz archive
  --deps            Install Arch/CachyOS runtime packages via pacman (includes samba, tigervnc, vulkan-tools, p7zip)
  --shared-gpu      Install the minimal Guesthouse GPU-PV runtime (user-local) for shared dynamic GPU without VFIO locking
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
            pciutils usbutils samba tigervnc vulkan-tools zstd p7zip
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
    echo "==> Installing minimal Guesthouse GPU-PV runtime (from ruxnlabs/guesthouse)..."
    GH_TAG="${WINBOAT_GH_TAG:-v0.25.0}"
    GH_ARCHIVE="$TMP_DIR/guesthouse-${GH_TAG#v}-x86_64.tar.xz"
    GH_URL="https://github.com/ruxnlabs/guesthouse/releases/download/${GH_TAG}/guesthouse-${GH_TAG#v}-x86_64.tar.xz"
    GH_SUMS="$TMP_DIR/SHA256SUMS"
    GH_SUMS_URL="https://github.com/ruxnlabs/guesthouse/releases/download/${GH_TAG}/SHA256SUMS"
    curl -fSL --retry 2 "$GH_URL" -o "$GH_ARCHIVE"
    curl -fsSL "$GH_SUMS_URL" -o "$GH_SUMS" 2>/dev/null || true
    if [[ -f "$GH_SUMS" ]] && command -v sha256sum >/dev/null 2>&1; then
        EXP_SHA="$(awk -v name="guesthouse-${GH_TAG#v}-x86_64.tar.xz" '$2 == name || $2 == "*"name {print $1; exit}' "$GH_SUMS")"
        if [[ -n "$EXP_SHA" ]]; then
            ACT_SHA="$(sha256sum "$GH_ARCHIVE" | awk '{print $1}')"
            if [[ "$EXP_SHA" != "$ACT_SHA" ]]; then
                echo "SHA-256 mismatch for Guesthouse GPU-PV runtime!" >&2
                exit 1
            fi
        fi
    fi
    RT_STAGE="$TMP_DIR/guesthouse-runtime-stage"
    RT_DIR="$WB_APP_DIR/guesthouse-runtime"
    mkdir -p "$RT_STAGE" "$WB_APP_DIR"
    tar -xJf "$GH_ARCHIVE" --strip-components=1 -C "$RT_STAGE"
    # Prune unused Guesthouse app/CLI binaries and scripts; keep only the minimal GPU-PV engine.
    find "$RT_STAGE" -mindepth 1 -maxdepth 1 \
        ! -name guesthouse-daemon \
        ! -name guesthouse-screen \
        ! -name qemu \
        ! -name display-driver \
        ! -name guest \
        ! -name VERSION \
        ! -name LICENSE \
        ! -name THIRD-PARTY.md \
        ! -name RELEASE \
        ! -name LIBRARIES.txt \
        -exec rm -rf {} +
    if [[ -d "$RT_STAGE/guest" ]]; then
        find "$RT_STAGE/guest" -mindepth 1 -maxdepth 1 \
            ! -name nv-files.ps1 \
            ! -name nv-profiles.ps1 \
            ! -name nv-media-foundation.ps1 \
            ! -name nvapi64.dll \
            ! -name guesthouse-guest.exe \
            ! -name console.ps1 \
            ! -name setmode.ps1 \
            ! -name gpu-identity.ps1 \
            ! -name session.ps1 \
            ! -name helper-link.ps1 \
            ! -name handover.ps1 \
            ! -name uninstall.ps1 \
            ! -name guest-rights.ps1 \
            ! -name guest-tools.ps1 \
            ! -name helper-start.ps1 \
            ! -name helper-stop.ps1 \
            ! -name clipboard-ask.ps1 \
            -exec rm -rf {} +
    fi
    echo "$GH_TAG" > "$RT_STAGE/VERSION"
    rm -rf "$RT_DIR"
    mv "$RT_STAGE" "$RT_DIR"
    echo "==> Minimal Guesthouse GPU-PV runtime installed to $RT_DIR"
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
Keywords=windows;desktop;vm;qemu;kvm;dynamic;gpu;gpupv;rdp;vnc;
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
if ! command -v sdl-freerdp3 >/dev/null 2>&1 && ! command -v xfreerdp3 >/dev/null 2>&1 && ! command -v xfreerdp >/dev/null 2>&1; then
    MISSING_RT+=("freerdp3")
fi
if [[ ${#MISSING_RT[@]} -gt 0 ]]; then
    echo "  Missing runtime tools: ${MISSING_RT[*]} (re-run with --deps on Arch/CachyOS)."
fi
