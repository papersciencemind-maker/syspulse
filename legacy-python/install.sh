#!/usr/bin/env bash
set -euo pipefail

APP_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DESKTOP_SRC="${APP_DIR}/data/mint-task-manager.desktop"
DESKTOP_DIR="${HOME}/.local/share/applications"
DESKTOP_DST="${DESKTOP_DIR}/mint-task-manager.desktop"

if [[ "${1:-}" == "--uninstall" ]]; then
    rm -f "${DESKTOP_DST}"
    echo "Removed launcher: ${DESKTOP_DST}"
    exit 0
fi

echo "Checking Python 3, GTK3, Cairo, and psutil..."
if ! python3 -c "import gi; gi.require_version('Gtk','3.0'); from gi.repository import Gtk; import cairo, psutil" 2>/dev/null; then
    echo "Missing required system packages."
    if command -v apt >/dev/null 2>&1; then
        echo "Install them with:"
        echo "  sudo apt update && sudo apt install -y python3-gi gir1.2-gtk-3.0 python3-cairo python3-psutil"
    else
        echo "Please install PyGObject (GTK3), pycairo, and psutil using your distro's package manager."
    fi
    exit 1
fi

mkdir -p "${DESKTOP_DIR}"
sed "s|@APP_DIR@|${APP_DIR}|g" "${DESKTOP_SRC}" > "${DESKTOP_DST}"
chmod 644 "${DESKTOP_DST}"
chmod +x "${APP_DIR}/run.py"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "${DESKTOP_DIR}" 2>/dev/null || true
fi

echo "Installed Mint Task Manager launcher to: ${DESKTOP_DST}"
echo "You can now launch it from your Application Menu, or bind Ctrl+Shift+Esc in Cinnamon Keyboard Shortcuts to:"
echo "  python3 \"${APP_DIR}/run.py\""
