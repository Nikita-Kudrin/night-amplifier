#!/usr/bin/env bash
# Build an AppImage from an already-compiled Night Amplifier binary.
#
# Called by build-dist.sh --appimage or standalone:
#   ./scripts/build-appimage.sh --binary dist/night-amplifier --version 0.1.0 --arch x86_64-unknown-linux-gnu
#   PROJECT_ROOT (environment) names the repo whose dist/ gets the AppImage, as in build-dist.sh.
#   --doc <file> (repeatable) installs a file under usr/share/doc/<app-id>/ (licences, notices).
#
# Requires: appimagetool (downloaded automatically if not on PATH)

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
COMMUNITY_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
PROJECT_ROOT="${PROJECT_ROOT:-${COMMUNITY_ROOT}}"

BINARY=""
VERSION="0.0.0"
ARCH_TRIPLE=""
CPU_SUFFIX=""
APP_NAME="Night Amplifier"
APP_ID="night-amplifier"
ICON_SRC=""
DOCS=()

while [[ $# -gt 0 ]]; do
    case "$1" in
        --binary)     BINARY="$2"; shift 2 ;;
        --version)    VERSION="$2"; shift 2 ;;
        --arch)       ARCH_TRIPLE="$2"; shift 2 ;;
        --cpu-suffix) CPU_SUFFIX="$2"; shift 2 ;;
        --app-name)   APP_NAME="$2"; shift 2 ;;
        --app-id)     APP_ID="$2"; shift 2 ;;
        --icon)       ICON_SRC="$2"; shift 2 ;;
        --doc)        DOCS+=("$2"); shift 2 ;;
        *) echo "Unknown argument: $1" >&2; exit 1 ;;
    esac
done

if [[ -z "${BINARY}" || ! -f "${BINARY}" ]]; then
    echo "Error: --binary must point to an existing file" >&2
    exit 1
fi

# Map Rust target triple to AppImage arch label
case "${ARCH_TRIPLE}" in
    x86_64*)  ARCH="x86_64" ;;
    aarch64*) ARCH="aarch64" ;;
    *)        ARCH="$(uname -m)" ;;
esac

APPDIR="${PROJECT_ROOT}/dist/${APP_ID}.AppDir"
SAFE_APP_NAME=$(echo "${APP_NAME}" | tr ' ' '_')
APPIMAGE_NAME="${SAFE_APP_NAME}-${VERSION}-${ARCH}${CPU_SUFFIX}.AppImage"

rm -rf "${APPDIR}"
mkdir -p "${APPDIR}/usr/bin"

# ── Binary ───────────────────────────────────────────────────────────
cp "${BINARY}" "${APPDIR}/usr/bin/${APP_ID}"
chmod +x "${APPDIR}/usr/bin/${APP_ID}"

# ── Licences and notices ─────────────────────────────────────────────
if [[ ${#DOCS[@]} -gt 0 ]]; then
    mkdir -p "${APPDIR}/usr/share/doc/${APP_ID}"
    cp "${DOCS[@]}" "${APPDIR}/usr/share/doc/${APP_ID}/"
fi

# ── Desktop entry ────────────────────────────────────────────────────
cat > "${APPDIR}/${APP_ID}.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=${APP_NAME}
Comment=EAA Live Stacking Server for Astronomy
Exec=${APP_ID}
Icon=${APP_ID}
Categories=Science;Astronomy;
Terminal=true
EOF

# ── Icon ─────────────────────────────────────────────────────────────
if [[ -z "${ICON_SRC}" ]]; then
    ICON_SRC="${COMMUNITY_ROOT}/web/src/assets/night_amplifier_logo_256.png"
fi

if [[ -f "${ICON_SRC}" ]]; then
    cp "${ICON_SRC}" "${APPDIR}/${APP_ID}.png"
else
    echo "WARNING: Logo not found at ${ICON_SRC}. AppImage will have no icon." >&2
fi

# ── AppRun launcher ─────────────────────────────────────────────────
sed "s/@APP_ID@/${APP_ID}/g" "${SCRIPT_DIR}/AppRun" > "${APPDIR}/AppRun"
chmod +x "${APPDIR}/AppRun"

# ── Build AppImage ───────────────────────────────────────────────────
APPIMAGETOOL=""
if command -v appimagetool &>/dev/null; then
    APPIMAGETOOL="appimagetool"
else
    # Download appimagetool
    TOOL_PATH="${PROJECT_ROOT}/dist/appimagetool"
    if [[ ! -x "${TOOL_PATH}" ]]; then
        echo "Downloading appimagetool..."
        TOOL_ARCH="$(uname -m)"
        curl -fsSL -o "${TOOL_PATH}" \
            "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-${TOOL_ARCH}.AppImage"
        chmod +x "${TOOL_PATH}"
    fi
    APPIMAGETOOL="${TOOL_PATH}"
fi

cd "${PROJECT_ROOT}/dist"
# A failure fails the build: a release went out without its AppImage and nobody was told. The
# tool is an AppImage itself, and a build machine may have no FUSE to mount it with.
APPIMAGE_EXTRACT_AND_RUN=1 ARCH="${ARCH}" "${APPIMAGETOOL}" "${APPDIR}" "${APPIMAGE_NAME}"

APPIMAGE_PATH="${PROJECT_ROOT}/dist/${APPIMAGE_NAME}"
if [[ -f "${APPIMAGE_PATH}" ]]; then
    SIZE=$(du -h "${APPIMAGE_PATH}" | awk '{print $1}')
    SHA256=$(sha256sum "${APPIMAGE_PATH}" | awk '{print $1}')
    echo ""
    echo "── AppImage created ──"
    echo "  File:   dist/${APPIMAGE_NAME}"
    echo "  Size:   ${SIZE}"
    echo "  SHA256: ${SHA256}"
fi

# Cleanup
rm -rf "${APPDIR}"
