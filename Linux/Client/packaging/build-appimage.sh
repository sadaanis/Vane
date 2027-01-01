#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
VOIDBREAKER_MODE=0
APPDIR=""

while [ $# -gt 0 ]; do
  case "$1" in
    --voidbreaker)
      VOIDBREAKER_MODE=1
      shift
      ;;
    *)
      APPDIR="$1"
      shift
      ;;
  esac
done

if [ -z "${APPDIR}" ]; then
  if [ "${VOIDBREAKER_MODE}" -eq 1 ]; then
    APPDIR="${ROOT_DIR}/dist/VaneVoidbreaker.AppDir"
  else
    APPDIR="${ROOT_DIR}/dist/VaneClient.AppDir"
  fi
fi
APPDIR="$(realpath -m "${APPDIR}")"

BIN="${ROOT_DIR}/target/release/vane-client-linux"

if [ ! -x "${BIN}" ]; then
  cargo build --release -p vane-client-linux --manifest-path "${ROOT_DIR}/Cargo.toml"
fi

# Non-negotiable native verification: zero Wine, Proton, or Electron linkage.
if ldd "${BIN}" | grep -iE 'wine|proton|electron'; then
  echo "ERROR: Prohibited Wine/Proton/Electron linkage detected in ${BIN}" >&2
  exit 1
fi

# Locate Steam Audio shared library (`libphonon.so`) required at runtime.
PHONON_SO=""
if [ -f "${ROOT_DIR}/target/release/libphonon.so" ]; then
  PHONON_SO="${ROOT_DIR}/target/release/libphonon.so"
else
  PHONON_SO="$(find "${ROOT_DIR}/target/release/build" -path "*audionimbus-sys*/out/lib/libphonon.so" -print -quit 2>/dev/null || true)"
fi
if [ -z "${PHONON_SO}" ] || [ ! -f "${PHONON_SO}" ]; then
  echo "ERROR: Could not find libphonon.so under target/release or target/release/build/*audionimbus-sys*" >&2
  exit 1
fi

rm -rf "${APPDIR}"
mkdir -p \
  "${APPDIR}/usr/bin" \
  "${APPDIR}/usr/lib" \
  "${APPDIR}/usr/share/applications" \
  "${APPDIR}/usr/share/icons/hicolor/256x256/apps"

install -Dm755 "${BIN}" "${APPDIR}/usr/bin/vane-client-linux"
install -Dm755 "${PHONON_SO}" "${APPDIR}/usr/lib/libphonon.so"
install -Dm755 "${PHONON_SO}" "${APPDIR}/usr/bin/libphonon.so"

if [ "${VOIDBREAKER_MODE}" -eq 1 ]; then
  DESKTOP_SRC="${ROOT_DIR}/Linux/Client/packaging/com.sadaani.VaneVoidbreaker.desktop"
  DESKTOP_NAME="com.sadaani.VaneVoidbreaker.desktop"
  DEFAULT_ARGS="--voidbreaker"
else
  DESKTOP_SRC="${ROOT_DIR}/Linux/Client/packaging/com.sadaani.VaneClient.desktop"
  DESKTOP_NAME="com.sadaani.VaneClient.desktop"
  DEFAULT_ARGS=""
fi

install -Dm644 "${DESKTOP_SRC}" "${APPDIR}/${DESKTOP_NAME}"
install -Dm644 "${DESKTOP_SRC}" "${APPDIR}/usr/share/applications/${DESKTOP_NAME}"

ICON_SRC="${ROOT_DIR}/Vane/core/vane-branding/assets/icons/vane-256.png"
install -Dm644 "${ICON_SRC}" "${APPDIR}/vane.png"
install -Dm644 "${ICON_SRC}" "${APPDIR}/.DirIcon"
install -Dm644 "${ICON_SRC}" "${APPDIR}/usr/share/icons/hicolor/256x256/apps/vane.png"

# Bundle Voidbreaker assets when available (skipping huge >50 MB untracked .bin files).
VB_SRC="${ROOT_DIR}/Vane/voidbreaker"
if [ -f "${VB_SRC}/spaceship.glb" ]; then
  VB_DST="${APPDIR}/usr/share/vane/voidbreaker"
  mkdir -p "${VB_DST}"
  for f in spaceship.glb enemy.glb vane-world.manifest.json; do
    if [ -f "${VB_SRC}/${f}" ]; then
      cp -f "${VB_SRC}/${f}" "${VB_DST}/${f}"
    fi
  done
  if [ -d "${VB_SRC}/assets" ]; then
    (
      cd "${VB_SRC}"
      find assets -type f ! \( -name '*.bin' -size +50M \) -print0 | while IFS= read -r -d '' rel; do
        mkdir -p "${VB_DST}/$(dirname "${rel}")"
        cp -f "${rel}" "${VB_DST}/${rel}"
      done
    )
  fi
fi

cat > "${APPDIR}/AppRun" <<EOF
#!/usr/bin/env bash
set -e
HERE="\$(dirname "\$(readlink -f "\$0")")"
export LD_LIBRARY_PATH="\${HERE}/usr/lib:\${HERE}/usr/bin\${LD_LIBRARY_PATH:+:\${LD_LIBRARY_PATH}}"
if [ -d "\${HERE}/usr/share/vane/voidbreaker" ] && [ -z "\${VANE_VOIDBREAKER_DIR:-}" ]; then
  export VANE_VOIDBREAKER_DIR="\${HERE}/usr/share/vane/voidbreaker"
fi
exec "\${HERE}/usr/bin/vane-client-linux" ${DEFAULT_ARGS} "\$@"
EOF
chmod +x "${APPDIR}/AppRun"

echo "Built clean native Linux AppDir at ${APPDIR} (voidbreaker=${VOIDBREAKER_MODE}, libphonon.so bundled, ldd Wine/Proton check: PASS)"
