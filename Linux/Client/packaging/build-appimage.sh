#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
APPDIR="${1:-${ROOT_DIR}/dist/VaneClient.AppDir}"
BIN="${ROOT_DIR}/target/release/vane-client-linux"

if [ ! -x "${BIN}" ]; then
  cargo build --release -p vane-client-linux --manifest-path "${ROOT_DIR}/Cargo.toml"
fi

# Non-negotiable native verification: zero Wine, Proton, or Electron linkage.
if ldd "${BIN}" | grep -iE 'wine|proton|electron'; then
  echo "ERROR: Prohibited Wine/Proton/Electron linkage detected in ${BIN}" >&2
  exit 1
fi

rm -rf "${APPDIR}"
mkdir -p "${APPDIR}/usr/bin" "${APPDIR}/usr/share/applications" "${APPDIR}/usr/share/icons/hicolor/256x256/apps"
install -Dm755 "${BIN}" "${APPDIR}/usr/bin/vane-client-linux"
install -Dm644 "${ROOT_DIR}/Linux/Client/packaging/com.sadaani.VaneClient.desktop" \
  "${APPDIR}/com.sadaani.VaneClient.desktop"
install -Dm644 "${ROOT_DIR}/Vane/core/vane-branding/assets/icons/vane-256.png" \
  "${APPDIR}/vane.png"
install -Dm644 "${ROOT_DIR}/Vane/core/vane-branding/assets/icons/vane-256.png" \
  "${APPDIR}/usr/share/icons/hicolor/256x256/apps/vane.png"
ln -sf usr/bin/vane-client-linux "${APPDIR}/AppRun"
echo "Built clean native Linux AppDir at ${APPDIR} (ldd Wine/Proton check: PASS)"
