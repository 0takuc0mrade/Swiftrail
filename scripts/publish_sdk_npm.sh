#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

if [[ $# -lt 1 ]]; then
  echo "Usage: $0 <scope> [package_name]"
  echo "Example: $0 @my-username swiftrail-sdk"
  echo "Example: $0 @my-org sdk"
  exit 1
fi

SCOPE="$1"
PACKAGE_BASENAME="${2:-swiftrail-sdk}"

if [[ "${SCOPE}" != @* ]]; then
  echo "Scope must start with '@' (for example: @my-username)."
  exit 1
fi

if [[ ! -f "frontend/pkg/sdk.js" ]] || [[ ! -f "frontend/pkg/sdk_bg.wasm" ]]; then
  echo "Missing SDK artifacts in frontend/pkg."
  echo "Build SDK first (example): wasm-pack build sdk --target web --out-dir ./frontend/pkg"
  exit 1
fi

if ! command -v npm >/dev/null 2>&1; then
  echo "npm is required but not installed."
  exit 1
fi

VERSION="$(awk -F ' *= *' '
  $1=="[package]" { in_pkg=1; next }
  /^\[/ && $0!="[package]" { in_pkg=0 }
  in_pkg && $1=="version" {
    gsub(/"/, "", $2)
    print $2
    exit
  }
' sdk/Cargo.toml)"

if [[ -z "${VERSION}" ]]; then
  echo "Could not determine SDK version from sdk/Cargo.toml."
  exit 1
fi

OUT_DIR="dist/npm-sdk"
rm -rf "${OUT_DIR}"
mkdir -p "${OUT_DIR}"

cp frontend/pkg/sdk.js "${OUT_DIR}/sdk.js"
cp frontend/pkg/sdk.d.ts "${OUT_DIR}/sdk.d.ts"
cp frontend/pkg/sdk_bg.wasm "${OUT_DIR}/sdk_bg.wasm"
cp frontend/pkg/sdk_bg.wasm.d.ts "${OUT_DIR}/sdk_bg.wasm.d.ts"
cp docs/sdk-integration.md "${OUT_DIR}/README.md"

cat > "${OUT_DIR}/package.json" <<JSON
{
  "name": "${SCOPE}/${PACKAGE_BASENAME}",
  "version": "${VERSION}",
  "description": "SwiftRail gasless checkout SDK for Arbitrum",
  "license": "MIT",
  "type": "module",
  "main": "sdk.js",
  "module": "sdk.js",
  "types": "sdk.d.ts",
  "files": [
    "sdk.js",
    "sdk.d.ts",
    "sdk_bg.wasm",
    "sdk_bg.wasm.d.ts",
    "README.md"
  ],
  "exports": {
    ".": {
      "types": "./sdk.d.ts",
      "import": "./sdk.js"
    }
  },
  "keywords": [
    "arbitrum",
    "gasless",
    "checkout",
    "usdc",
    "sdk"
  ]
}
JSON

echo "Prepared package in ${OUT_DIR}"
echo "Package: ${SCOPE}/${PACKAGE_BASENAME}@${VERSION}"

pushd "${OUT_DIR}" >/dev/null
echo
echo "npm pack --dry-run output:"
npm pack --dry-run
echo
echo "If the file list looks good, publish with:"
echo "  npm publish --access public"
popd >/dev/null
