#!/usr/bin/env bash
set -euo pipefail

APP_NAME="mint-task-manager"
VERSION="0.2.0"
ARCH="all"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BUILD_ROOT="${SCRIPT_DIR}/build/deb_pkg"
PKG_DIR="${BUILD_ROOT}/${APP_NAME}_${VERSION}_${ARCH}"
OUT_DIR="${SCRIPT_DIR}/dist"
OUT_DEB="${OUT_DIR}/${APP_NAME}_${VERSION}_${ARCH}.deb"

rm -rf "${BUILD_ROOT}"
mkdir -p "${PKG_DIR}/DEBIAN"
mkdir -p "${PKG_DIR}/opt/${APP_NAME}"
mkdir -p "${PKG_DIR}/usr/bin"
mkdir -p "${PKG_DIR}/usr/share/applications"
mkdir -p "${OUT_DIR}"

# Copy application source
cp -r "${SCRIPT_DIR}/run.py" "${SCRIPT_DIR}/src" "${SCRIPT_DIR}/README.md" "${PKG_DIR}/opt/${APP_NAME}/"
find "${PKG_DIR}/opt/${APP_NAME}" -name "__pycache__" -type d -exec rm -rf {} + 2>/dev/null || true
find "${PKG_DIR}/opt/${APP_NAME}" -name "*.pyc" -delete 2>/dev/null || true
chmod 755 "${PKG_DIR}/opt/${APP_NAME}/run.py"

# /usr/bin launcher
cat > "${PKG_DIR}/usr/bin/${APP_NAME}" <<'EOF'
#!/usr/bin/env bash
exec python3 /opt/mint-task-manager/run.py "$@"
EOF
chmod 755 "${PKG_DIR}/usr/bin/${APP_NAME}"

# Menu .desktop entry
cat > "${PKG_DIR}/usr/share/applications/${APP_NAME}.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Mint Task Manager
Comment=Monitor processes, CPU, memory, disk, network, GPUs, startup apps, and services
Exec=mint-task-manager
Icon=utilities-system-monitor
Terminal=false
Categories=System;Monitor;Utility;
Keywords=task;manager;monitor;cpu;memory;gpu;network;processes;services;startup;
StartupWMClass=org.mint.TaskManager
EOF
chmod 644 "${PKG_DIR}/usr/share/applications/${APP_NAME}.desktop"

# DEBIAN/control
cat > "${PKG_DIR}/DEBIAN/control" <<EOF
Package: ${APP_NAME}
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${ARCH}
Depends: python3 (>= 3.10), python3-gi, gir1.2-gtk-3.0, python3-cairo, python3-psutil, policykit-1 | pkexec
Recommends: intel-gpu-tools, nethogs, libcap2-bin
Maintainer: Local User <local@localhost>
Description: Native GTK3 Task Manager for Linux Mint / Ubuntu / Debian
 Windows Task Manager-inspired system monitor with grouped Processes,
 Performance (CPU, Memory, Disk, Network, Multi-GPU), Startup Apps,
 systemd Services, and Details (Tree View, Renice, Pause/Resume).
 Optionally uses intel_gpu_top (CAP_PERFMON) and nethogs (CAP_NET_ADMIN)
 for exact Intel GPU utilization and per-process network rates.
EOF

# DEBIAN/postinst (grants optional capabilities once during installation)
cat > "${PKG_DIR}/DEBIAN/postinst" <<'EOF'
#!/usr/bin/env bash
set -e

if command -v setcap >/dev/null 2>&1; then
    if IGT_BIN="$(command -v intel_gpu_top 2>/dev/null)" && [ -n "${IGT_BIN}" ]; then
        setcap cap_perfmon+ep "${IGT_BIN}" 2>/dev/null || echo "Note: could not set cap_perfmon on ${IGT_BIN}"
    fi
    if NH_BIN="$(command -v nethogs 2>/dev/null)" && [ -n "${NH_BIN}" ]; then
        setcap cap_net_admin,cap_net_raw+ep "${NH_BIN}" 2>/dev/null || echo "Note: could not set cap_net_admin,cap_net_raw on ${NH_BIN}"
    fi
fi

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database /usr/share/applications 2>/dev/null || true
fi

exit 0
EOF
chmod 755 "${PKG_DIR}/DEBIAN/postinst"

# DEBIAN/postrm
cat > "${PKG_DIR}/DEBIAN/postrm" <<'EOF'
#!/usr/bin/env bash
set -e

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database /usr/share/applications 2>/dev/null || true
fi

exit 0
EOF
chmod 755 "${PKG_DIR}" "${PKG_DIR}/opt" "${PKG_DIR}/opt/${APP_NAME}" "${PKG_DIR}/usr" "${PKG_DIR}/usr/bin" "${PKG_DIR}/usr/share" "${PKG_DIR}/usr/share/applications"
chmod 755 "${PKG_DIR}/DEBIAN/postrm"
chmod 755 "${PKG_DIR}/DEBIAN"
chmod 644 "${PKG_DIR}/DEBIAN/control"

dpkg-deb --build --root-owner-group "${PKG_DIR}" "${OUT_DEB}"
rm -rf "${BUILD_ROOT}"

echo "Built package: ${OUT_DEB}"
echo "Install with:"
echo "  sudo apt install \"${OUT_DEB}\""
