#!/usr/bin/env bash
set -euo pipefail

KEEP_VM=false
PURGE_SYSTEM=false

while [[ $# -gt 0 ]]; do
    case "$1" in
        --keep-vm)
            KEEP_VM=true
            shift
            ;;
        --purge-system)
            PURGE_SYSTEM=true
            shift
            ;;
        -h|--help)
            cat <<'EOF'
Usage: uninstall.sh [OPTIONS]

Completely removes WinBoat, its desktop entries, icons, configs, caches, logs,
and Windows VM data by default.

Options:
  --keep-vm        Keep the Windows VM folder / disk image
  --purge-system   Also remove system-level /etc/udev, /etc/security/limits.d, and /usr/local/bin files (uses sudo)
  -h, --help       Show this help message
EOF
            exit 0
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 1
            ;;
    esac
done

DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
CACHE_HOME="${XDG_CACHE_HOME:-$HOME/.cache}"
STATE_HOME="${XDG_STATE_HOME:-$HOME/.local/state}"
WB_APP_DIR="$DATA_HOME/winboat-app"
CFG_FILE="$WB_APP_DIR/winboat.config.json"

stop_pid_file() {
    local pid_file="$1"
    if [[ -f "$pid_file" ]]; then
        local pid
        pid="$(tr -d '[:space:]' < "$pid_file" || true)"
        if [[ "$pid" =~ ^[0-9]+$ ]] && kill -0 "$pid" 2>/dev/null; then
            echo "==> Stopping process PID $pid ($pid_file)..."
            kill -TERM "$pid" 2>/dev/null || true
            for _ in {1..10}; do
                kill -0 "$pid" 2>/dev/null || break
                sleep 0.5
            done
            kill -0 "$pid" 2>/dev/null && kill -KILL "$pid" 2>/dev/null || true
        fi
    fi
}

if command -v pkill >/dev/null 2>&1; then
    pkill -x winboat 2>/dev/null || true
fi
stop_pid_file "$WB_APP_DIR/qemu.pid"
stop_pid_file "$WB_APP_DIR/swtpm.pid"

VM_INSTALL_FOLDER=""
VM_DISK_PATH=""
if [[ -f "$CFG_FILE" ]]; then
    if command -v python3 >/dev/null 2>&1; then
        VM_INSTALL_FOLDER="$(python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d.get("vm",{}).get("installFolder",""))' "$CFG_FILE" 2>/dev/null || true)"
        VM_DISK_PATH="$(python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d.get("vm",{}).get("diskPath",""))' "$CFG_FILE" 2>/dev/null || true)"
    elif command -v node >/dev/null 2>&1; then
        VM_INSTALL_FOLDER="$(node -e 'const d=JSON.parse(require("fs").readFileSync(process.argv[1],"utf8")); console.log((d.vm&&d.vm.installFolder)||"")' "$CFG_FILE" 2>/dev/null || true)"
        VM_DISK_PATH="$(node -e 'const d=JSON.parse(require("fs").readFileSync(process.argv[1],"utf8")); console.log((d.vm&&d.vm.diskPath)||"")' "$CFG_FILE" 2>/dev/null || true)"
    fi
fi

safe_rm() {
    local target="$1"
    if [[ -z "$target" || "$target" == "/" || "$target" == "$HOME" || "$target" == "/home" || "$target" == "/usr" ]]; then
        return 0
    fi
    if [[ -e "$target" || -L "$target" ]]; then
        rm -rf "$target"
        echo "  Removed: $target"
    fi
}

echo "==> Removing WinBoat binaries, desktop entries, icons, configs, caches, and logs..."

if ! $KEEP_VM; then
    if [[ -n "$VM_INSTALL_FOLDER" ]]; then
        safe_rm "$VM_INSTALL_FOLDER"
    fi
    if [[ -n "$VM_DISK_PATH" && ( "$VM_DISK_PATH" == *.qcow2 || "$VM_DISK_PATH" == *.img ) ]]; then
        safe_rm "$VM_DISK_PATH"
    fi
else
    echo "  Preserving VM files (--keep-vm)."
fi

TARGETS=(
    "$HOME/.local/bin/winboat"
    "$DATA_HOME/winboat"
    "$DATA_HOME/applications/winboat.desktop"
    "$DATA_HOME/icons/hicolor/128x128/apps/winboat.png"
    "$DATA_HOME/icons/hicolor/scalable/apps/winboat.svg"
    "$WB_APP_DIR"
    "$DATA_HOME/com.winboat.local"
    "$DATA_HOME/com.teabox.winboat"
    "$CONFIG_HOME/com.winboat.local"
    "$CONFIG_HOME/com.teabox.winboat"
    "$CONFIG_HOME/winboat"
    "$CONFIG_HOME/WinBoat"
    "$CACHE_HOME/com.winboat.local"
    "$CACHE_HOME/com.teabox.winboat"
    "$CACHE_HOME/winboat"
    "$CACHE_HOME/WinBoat"
    "$STATE_HOME/com.winboat.local"
    "$STATE_HOME/winboat"
)

for t in "${TARGETS[@]}"; do
    safe_rm "$t"
done

for tmp_item in /tmp/winboat-*; do
    [[ -e "$tmp_item" ]] && safe_rm "$tmp_item"
done

SYS_FILES=(
    "/etc/udev/rules.d/99-winboat-vfio.rules"
    "/etc/security/limits.d/99-winboat-memlock.conf"
    "/etc/modprobe.d/99-winboat-vfio-softdep.conf"
    "/etc/modprobe.d/99-vfio-softdep.conf"
    "/usr/local/bin/winboat"
    "/usr/bin/winboat"
    "/usr/share/applications/winboat.desktop"
    "/opt/WinBoat"
)

EXISTING_SYS=()
for sf in "${SYS_FILES[@]}"; do
    [[ -e "$sf" || -L "$sf" ]] && EXISTING_SYS+=("$sf")
done

if [[ ${#EXISTING_SYS[@]} -gt 0 ]]; then
    if $PURGE_SYSTEM || sudo -n true 2>/dev/null; then
        echo "==> Removing system-level WinBoat files..."
        for sf in "${EXISTING_SYS[@]}"; do
            sudo rm -rf "$sf"
            echo "  Removed (system): $sf"
        done
        sudo udevadm control --reload-rules 2>/dev/null || true
    else
        echo "  System files remain (re-run with --purge-system to remove):"
        printf '    sudo rm -rf %s\n' "${EXISTING_SYS[*]}"
    fi
fi

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$DATA_HOME/applications" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$DATA_HOME/icons/hicolor" >/dev/null 2>&1 || true
fi

echo ""
echo "WinBoat uninstall complete."
