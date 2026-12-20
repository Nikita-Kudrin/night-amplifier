#!/usr/bin/env bash
# Check dependency licences against deny.toml and generate the third-party notice (licenses.txt)
# for what a release ships: the Rust crates of build-dist.sh's features on every release target,
# the C libraries their -sys crates compile in, and the npm packages the web UI and the manual
# bundle. Pro runs this through its own scripts/licenses.sh, which sets PROJECT_ROOT.
#
# Usage:
#   ./scripts/licenses.sh           # check licences, rewrite licenses.txt
#   ./scripts/licenses.sh --check   # check licences, fail if licenses.txt is not current (CI)
#
# The npm sections come from web/ and manual/third-party-licenses.txt, which `npm run build`
# and `npm run docs:build` rewrite: build those first after changing npm dependencies.
# Needs cargo-deny and cargo-about (`cargo install --locked cargo-about --features cli`).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
COMMUNITY_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
PROJECT_ROOT="${PROJECT_ROOT:-${COMMUNITY_ROOT}}"
NOTICE="${PROJECT_ROOT}/licenses.txt"

CHECK=false
case "${1:-}" in
    --check) CHECK=true ;;
    "") ;;
    *) echo "Usage: $0 [--check]" >&2; exit 1 ;;
esac

for tool in cargo-deny cargo-about; do
    if ! command -v "${tool}" >/dev/null 2>&1; then
        echo "Error: ${tool} is not installed (see the header of $0)." >&2
        exit 1
    fi
done

# The features build-dist.sh ships, read from the line tests/distribution_features.rs holds to
# every default feature, plus the bundled CFITSIO every non-Windows release compiles in.
FEATURES=$(sed -n 's/^EXTRA_FEATURES="\(.*\)"$/\1/p' "${COMMUNITY_ROOT}/scripts/build-dist.sh")
if [[ -z "${FEATURES}" ]]; then
    echo "Error: no EXTRA_FEATURES line in scripts/build-dist.sh" >&2
    exit 1
fi
PACKAGE_NAME=$(grep '^name' "${PROJECT_ROOT}/Cargo.toml" | head -1 | sed 's/.*"\(.*\)".*/\1/')
if [[ "${PACKAGE_NAME}" == *"_pro"* ]]; then
    FEATURES="${FEATURES},night_amplifier/bundled-cfitsio"
else
    FEATURES="${FEATURES},bundled-cfitsio"
fi

cd "${PROJECT_ROOT}"

echo "── cargo deny check licenses ──"
cargo deny --locked check --config "${COMMUNITY_ROOT}/deny.toml" licenses

echo "── cargo about generate (features: ${FEATURES}) ──"
cargo fetch --locked --quiet
RUST_SECTION=$(mktemp)
ABOUT_LOG=$(mktemp)
OUTPUT=$(mktemp)
trap 'rm -f "${RUST_SECTION}" "${ABOUT_LOG}" "${OUTPUT}"' EXIT

# --offline: licence files come from the crates themselves, so a run never depends on what a
# git host answers. A clarification whose checksum fails is only a warning to cargo-about (it
# falls back to the manifest's licence): here it means a bundled C library's licence changed.
if ! cargo about generate --offline --locked --fail \
    -c "${COMMUNITY_ROOT}/about.toml" \
    --no-default-features --features "${FEATURES//,/ }" \
    -o "${RUST_SECTION}" "${COMMUNITY_ROOT}/about.hbs" 2>"${ABOUT_LOG}"; then
    cat "${ABOUT_LOG}" >&2
    exit 1
fi
if grep -q "failed to validate" "${ABOUT_LOG}"; then
    grep "failed to validate" "${ABOUT_LOG}" >&2
    echo "Error: a bundled licence changed. Read it again, then update the checksum in" \
        "about.toml and the hash in deny.toml." >&2
    exit 1
fi

WEB_NOTICES=("${COMMUNITY_ROOT}/web/third-party-licenses.txt" "${COMMUNITY_ROOT}/manual/third-party-licenses.txt")
for notice in "${WEB_NOTICES[@]}"; do
    if [[ ! -f "${notice}" ]]; then
        echo "Error: ${notice} is missing; build the web UI and the manual first." >&2
        exit 1
    fi
done
PROJECT_NOTICES="${PROJECT_ROOT}/licenses-extra.txt"

# Splice the npm and project sections into the template's placeholders; trailing blanks and
# CRLFs from licence files are dropped and blank runs squeezed, so the file diffs cleanly.
awk -v project="${PROJECT_NOTICES}" -v web1="${WEB_NOTICES[0]}" -v web2="${WEB_NOTICES[1]}" '
    function include(path,  line) {
        while ((getline line < path) > 0) print line
        close(path)
    }
    $0 == "@@PROJECT_NOTICES@@" {
        print ""
        if ((getline probe < project) > 0) { close(project); include(project); print "" }
        next
    }
    $0 == "@@WEB_NOTICES@@" { print ""; include(web1); print ""; include(web2); next }
    { print }
' "${RUST_SECTION}" | sed -e 's/\r$//' -e 's/[[:space:]]*$//' | cat -s > "${OUTPUT}"

if [[ "${CHECK}" == "true" ]]; then
    if ! diff -u "${NOTICE}" "${OUTPUT}" > /dev/null; then
        diff -u "${NOTICE}" "${OUTPUT}" | head -40 >&2 || true
        echo "Error: ${NOTICE} is not current; run scripts/licenses.sh and commit it." >&2
        exit 1
    fi
    echo "licenses.txt is current"
else
    cp "${OUTPUT}" "${NOTICE}"
    echo "Wrote ${NOTICE} ($(wc -l < "${NOTICE}") lines)"
fi
