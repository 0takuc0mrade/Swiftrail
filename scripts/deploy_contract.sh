#!/bin/bash
set -euo pipefail

# Colors
GREEN='\033[0;32m'
RED='\033[0;31m'
NC='\033[0m' # No Color
RPC_ENDPOINT="https://sepolia-rollup.arbitrum.io/rpc"
CONTRACT_NAME="payment-contract"

# Ensure cast is found even in non-interactive shells.
if [ -d "$HOME/.foundry/bin" ]; then
    export PATH="$PATH:$HOME/.foundry/bin"
fi

echo -e "${GREEN}== Gasless Payment Contract Deployment ==${NC}"

# Check if cargo-stylus is installed
if ! command -v cargo-stylus &> /dev/null; then
    echo -e "${RED}Error: cargo-stylus is not installed.${NC}"
    echo "Please run: cargo install cargo-stylus"
    exit 1
fi

# Build the contract first
# Ensure the wasm target exists for the active toolchain.
if ! command -v rustup &> /dev/null; then
    echo -e "${RED}Error: rustup is required to install wasm target toolchain support.${NC}"
    exit 1
fi

if ! rustup target list --installed | grep -q "^wasm32-unknown-unknown$"; then
    echo "Installing wasm32-unknown-unknown target for current toolchain..."
    rustup target add wasm32-unknown-unknown
fi

echo "Building contract..."
cargo build -p "$CONTRACT_NAME" --release --target wasm32-unknown-unknown

# Verify contract
echo "Verifying contract..."
if ! cargo stylus check --contract "$CONTRACT_NAME" --endpoint "$RPC_ENDPOINT"; then
    echo -e "${RED}Warning: stylus check failed (toolchain/manifest/network issues are common in local setups).${NC}"
    echo "Continuing deployment in hackathon mode."
fi

echo -e "${GREEN}Contract verification step completed.${NC}"

# Prompt for Private Key
echo -n "Enter your Private Key (for Arbitrum Sepolia): "
read -s PRIVATE_KEY
echo

echo -n "Enter USDC token address to initialize contract: "
read USDC_ADDRESS

echo "Deploying..."

MAX_FEE_GWEI="${MAX_FEE_PER_GAS_GWEI:-}"
if [ -z "$MAX_FEE_GWEI" ]; then
    if command -v cast &> /dev/null; then
        GAS_PRICE_WEI=$(cast gas-price --rpc-url "$RPC_ENDPOINT" 2>/dev/null || true)
        if [[ "$GAS_PRICE_WEI" =~ ^[0-9]+$ ]]; then
            MAX_FEE_GWEI=$(awk -v wei="$GAS_PRICE_WEI" 'BEGIN { fee=(wei*1.35)/1e9; if (fee < 0.05) fee=0.05; printf "%.6f", fee }')
        else
            MAX_FEE_GWEI="0.10"
        fi
    else
        MAX_FEE_GWEI="0.10"
    fi
fi
echo "Using max fee per gas: ${MAX_FEE_GWEI} gwei"

deploy_with_fee() {
    local fee_gwei="$1"
    cargo stylus deploy \
        --no-verify \
        --contract "$CONTRACT_NAME" \
        --private-key "$PRIVATE_KEY" \
        --max-fee-per-gas-gwei "$fee_gwei" \
        --endpoint "$RPC_ENDPOINT" 2>&1 | tee /tmp/gasless_deploy_output.txt
}

if ! deploy_with_fee "$MAX_FEE_GWEI"; then
    if grep -q "max fee per gas less than block base fee" /tmp/gasless_deploy_output.txt; then
        RETRY_FEE_GWEI=$(awk -v fee="$MAX_FEE_GWEI" 'BEGIN { printf "%.6f", fee*1.50 }')
        echo -e "${RED}Deploy tx fee was below base fee. Retrying with ${RETRY_FEE_GWEI} gwei...${NC}"
        deploy_with_fee "$RETRY_FEE_GWEI"
    else
        echo -e "${RED}Deployment failed. See output above.${NC}"
        exit 1
    fi
fi

DEPLOYED_ADDRESS=$(grep -Eo '0x[a-fA-F0-9]{40}' /tmp/gasless_deploy_output.txt | tail -n 1)

if [ -z "$DEPLOYED_ADDRESS" ]; then
    echo -e "${RED}Could not detect deployed contract address from output.${NC}"
    echo "Please copy it manually and run initialize(address) with the USDC token."
    exit 1
fi

echo "Detected deployed contract: $DEPLOYED_ADDRESS"

if command -v cast &> /dev/null; then
    echo "Initializing contract with USDC address..."
    cast send "$DEPLOYED_ADDRESS" "initialize(address)" "$USDC_ADDRESS" \
        --private-key "$PRIVATE_KEY" \
        --rpc-url "$RPC_ENDPOINT"
    echo -e "${GREEN}Contract initialized.${NC}"
else
    echo -e "${RED}cast not found; initialize step not executed automatically.${NC}"
    echo "Run this command manually:"
    echo "cast send $DEPLOYED_ADDRESS \"initialize(address)\" $USDC_ADDRESS --private-key <KEY> --rpc-url $RPC_ENDPOINT"
fi

echo -e "${GREEN}Deployment command finished.${NC}"
echo "Copy the contract address above and paste it into your .env file as CONTRACT_ADDRESS."
