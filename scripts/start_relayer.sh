#!/bin/bash
set -e

# Colors
GREEN='\033[0;32m'
RED='\033[0;31m'
NC='\033[0m' # No Color

echo -e "${GREEN}== Starting Relayer Service ==${NC}"

if [ ! -f .env ]; then
    echo -e "${RED}Error: .env file not found.${NC}"
    echo "Please configure .env with RPC_URL, CONTRACT_ADDRESS, USDC_ADDRESS, and KEYSTORE_PATH."
    exit 1
fi

if grep -q "<" .env; then
    echo -e "${RED}Error: .env still contains placeholder values like <...>.${NC}"
    echo "Fill all required values before starting the relayer."
    exit 1
fi

echo "Running Relayer..."
cargo run --manifest-path relayer/Cargo.toml --bin relayer
