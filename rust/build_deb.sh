#!/usr/bin/env bash
set -euo pipefail

APP_NAME="syspulse"
VERSION="0.5.6"
ARCH="$(dpkg --print-architecture)"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
BIN_SRC="${SCRIPT_DIR}/target/release/${APP_NAME}"
BUILD_ROOT="${SCRIPT_DIR}/build/deb_pkg"
PKG_DIR="${BUILD_ROOT}/${APP_NAME}_${VERSION}_${ARCH}"
OUT_DIR="${ROOT_DIR}/dist"
OUT_DEB="${OUT_DIR}/${APP_NAME}_${VERSION}_${ARCH}.deb"

# Rust writes source paths into the binary. Replace the home and project folders, so the package
# carries no login name or local path. The flags are \x1f separated because paths may hold spaces.
SEP=$'\x1f'
FLAGS="--remap-path-prefix=${HOME}=/build${SEP}--remap-path-prefix=${ROOT_DIR}=/build/syspulse"
(cd "${SCRIPT_DIR}" && CARGO_TARGET_DIR="${SCRIPT_DIR}/target" CARGO_ENCODED_RUSTFLAGS="${FLAGS}" cargo build --release)

for private in "${HOME}/" "${ROOT_DIR}/"; do
    if grep -a -q -F -- "${private}" "${BIN_SRC}"; then
        echo "Refusing to package: ${BIN_SRC} still contains ${private}" >&2
        exit 1
    fi
done

rm -rf "${BUILD_ROOT}"
mkdir -p "${PKG_DIR}/DEBIAN" "${PKG_DIR}/usr/bin" "${PKG_DIR}/usr/share/applications" \
    "${PKG_DIR}/usr/share/icons/hicolor/scalable/apps" "${PKG_DIR}/usr/share/metainfo" "${PKG_DIR}/usr/share/pixmaps" "${OUT_DIR}"

install -m 644 "${SCRIPT_DIR}/data/syspulse.svg" "${PKG_DIR}/usr/share/icons/hicolor/scalable/apps/${APP_NAME}.svg"
install -m 644 "${SCRIPT_DIR}/data/syspulse.svg" "${PKG_DIR}/usr/share/pixmaps/${APP_NAME}.svg"
install -m 644 "${SCRIPT_DIR}/data/syspulse.metainfo.xml" "${PKG_DIR}/usr/share/metainfo/io.github.syspulse.App.metainfo.xml"

cp "${BIN_SRC}" "${PKG_DIR}/usr/bin/${APP_NAME}"
chmod 755 "${PKG_DIR}/usr/bin/${APP_NAME}"

cat > "${PKG_DIR}/usr/share/applications/${APP_NAME}.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=SysPulse
Comment=Lightweight native GTK3 system monitor written in Rust
Exec=${APP_NAME}
Icon=syspulse
Terminal=false
Categories=System;Monitor;Utility;
Keywords=system;monitor;pulse;task;manager;cpu;memory;gpu;network;processes;services;startup;
StartupWMClass=io.github.syspulse.App
EOF
chmod 644 "${PKG_DIR}/usr/share/applications/${APP_NAME}.desktop"

cat > "${PKG_DIR}/DEBIAN/control" <<EOF
Package: ${APP_NAME}
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${ARCH}
Depends: libc6, libgtk-3-0, libcairo2, libglib2.0-0, policykit-1 | pkexec
Recommends: intel-gpu-tools, nethogs, libcap2-bin
Maintainer: SysPulse <noreply@example.invalid>
Description: Lightweight native GTK3 system monitor written in Rust
 Single-binary system monitor with grouped Processes (Disk I/O, Network,
 GPU/VRAM), Performance (CPU, Memory, Disk, Network, Multi-GPU),
 Startup Apps, systemd Services, and Details (Tree View, Renice, Pause/Resume).
 .
 Note: on install, the package grants file capabilities to the optional helper
 tools intel_gpu_top (cap_perfmon) and nethogs (cap_net_admin, cap_net_raw), if
 they are installed, so that GPU and per-process network figures work without
 root. These capabilities apply to every user of the machine and are removed
 again when SysPulse is removed.
 .
 Run "syspulse --install-shortcut" to bind Ctrl+Shift+Esc (Cinnamon).
EOF

cat > "${PKG_DIR}/DEBIAN/postinst" <<'EOF'
#!/usr/bin/env bash
set -e

if command -v setcap >/dev/null 2>&1; then
    if IGT_BIN="$(command -v intel_gpu_top 2>/dev/null)" && [ -n "${IGT_BIN}" ]; then
        setcap cap_perfmon+ep "${IGT_BIN}" 2>/dev/null || true
    fi
    if NH_BIN="$(command -v nethogs 2>/dev/null)" && [ -n "${NH_BIN}" ]; then
        setcap cap_net_admin,cap_net_raw+ep "${NH_BIN}" 2>/dev/null || true
    fi
fi

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database /usr/share/applications 2>/dev/null || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t /usr/share/icons/hicolor 2>/dev/null || true
fi

exit 0
EOF
chmod 755 "${PKG_DIR}/DEBIAN/postinst"

cat > "${PKG_DIR}/DEBIAN/postrm" <<'EOF'
#!/usr/bin/env bash
set -e
if [ "$1" = "remove" ] || [ "$1" = "purge" ]; then
    if command -v setcap >/dev/null 2>&1; then
        for tool in intel_gpu_top nethogs; do
            if BIN="$(command -v "$tool" 2>/dev/null)" && [ -n "${BIN}" ]; then
                setcap -r "${BIN}" 2>/dev/null || true
            fi
        done
    fi
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database /usr/share/applications 2>/dev/null || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t /usr/share/icons/hicolor 2>/dev/null || true
fi
exit 0
EOF
chmod 755 "${PKG_DIR}/DEBIAN/postrm"

find "${PKG_DIR}" -type d -exec chmod 755 {} +
chmod 644 "${PKG_DIR}/DEBIAN/control"

dpkg-deb --build --root-owner-group "${PKG_DIR}" "${OUT_DEB}"
rm -rf "${BUILD_ROOT}"

echo "Built Rust package: ${OUT_DEB}"
echo "Install with:"
echo "  sudo apt install \"${OUT_DEB}\""
