#!/usr/bin/env bash
set -euo pipefail

REPO="MoonZx1/lyric-studio-rs"
INSTALL_DIR="${HOME}/.local/share/lyric-studio-rs"
BIN_PATH="${INSTALL_DIR}/lyric-studio-rs"
ENV_PATH="${INSTALL_DIR}/.env"

echo ""
echo "=========================================="
echo "  Lyric Studio RS — macOS / Linux Setup   "
echo "=========================================="
echo ""

mkdir -p "${INSTALL_DIR}"

OS="$(uname -s | tr '[:upper:]' '[:lower:]')"
ARCH="$(uname -m)"

ASSET_HINT=""
if [[ "${OS}" == "darwin" ]]; then
  if [[ "${ARCH}" == "arm64" ]]; then
    ASSET_HINT="macos-arm64"
  else
    ASSET_HINT="macos-x86_64"
  fi
elif [[ "${OS}" == "linux" ]]; then
  ASSET_HINT="linux-x86_64"
fi

DOWNLOADED=0
if [[ -n "${ASSET_HINT}" ]] && command -v curl >/dev/null 2>&1; then
  echo "[1/3] Checking latest GitHub Release (${ASSET_HINT})..."
  URL="$(curl -fsSL "https://api.github.com/repos/${REPO}/releases/latest" 2>/dev/null \
    | grep -Eo "https://[^\"]*${ASSET_HINT}[^\"]*" | head -n 1 || true)"
  if [[ -n "${URL}" ]]; then
    echo "Downloading ${URL}..."
    curl -fSL "${URL}" -o "${BIN_PATH}"
    chmod +x "${BIN_PATH}"
    DOWNLOADED=1
    echo "Downloaded -> ${BIN_PATH}"
  fi
fi

if [[ "${DOWNLOADED}" -eq 0 ]]; then
  echo "[1/3] No prebuilt release found yet — building from source..."
  if ! command -v cargo >/dev/null 2>&1; then
    echo "Rust (cargo) is required to build from source. Install from https://rustup.rs"
    exit 1
  fi
  SRC_DIR="${INSTALL_DIR}/src"
  if [[ -d "${SRC_DIR}/.git" ]]; then
    git -C "${SRC_DIR}" pull
  else
    git clone "https://github.com/${REPO}.git" "${SRC_DIR}"
  fi
  (cd "${SRC_DIR}" && cargo build --release)
  cp "${SRC_DIR}/target/release/lyric-studio-rs" "${BIN_PATH}"
  chmod +x "${BIN_PATH}"
  echo "Built -> ${BIN_PATH}"
fi

echo ""
echo "[2/3] Configuring .env..."
if [[ -f "${ENV_PATH}" ]]; then
  echo "Existing .env found at ${ENV_PATH} (keeping your settings)."
else
  echo "Press Enter to skip DISCORD_TOKEN for safe LOCAL RPC mode (no token needed)."
  read -r -p "DISCORD_TOKEN (optional): " TOKEN || true
  read -r -p "GENIUS_ACCESS_TOKEN (optional): " GENIUS || true
  read -r -p "WEB_PORT (default 3000): " PORT || true
  PORT="${PORT:-3000}"
  cat > "${ENV_PATH}" <<EOF
DISCORD_TOKEN=${TOKEN}
DISCORD_APP_ID=1584533572256268310
GENIUS_ACCESS_TOKEN=${GENIUS}
LYRIC_OFFSET=0
WEB_PORT=${PORT}
EOF
  chmod 600 "${ENV_PATH}"
  echo "Saved config -> ${ENV_PATH}"
fi

echo ""
echo "[3/3] Creating command symlink..."
mkdir -p "${HOME}/.local/bin"
cat > "${HOME}/.local/bin/lyric-studio-rs" <<EOF
#!/usr/bin/env bash
cd "${INSTALL_DIR}"
exec "${BIN_PATH}" "\$@"
EOF
chmod +x "${HOME}/.local/bin/lyric-studio-rs"

echo ""
echo "Setup complete!"
echo "  Run: lyric-studio-rs (or ${BIN_PATH})"
echo "  Web Dashboard: http://localhost:3000"
echo ""
