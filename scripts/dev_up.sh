#!/bin/bash
set -euo pipefail

GREEN='\033[0;32m'
YELLOW='\033[1;33m'
RED='\033[0;31m'
NC='\033[0m'

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FRONTEND_PID=""

cleanup() {
  if [ -n "${FRONTEND_PID}" ] && kill -0 "${FRONTEND_PID}" 2>/dev/null; then
    echo -e "${YELLOW}Stopping frontend server (pid ${FRONTEND_PID})...${NC}"
    kill "${FRONTEND_PID}" 2>/dev/null || true
    wait "${FRONTEND_PID}" 2>/dev/null || true
  fi
}

trap cleanup EXIT INT TERM

cd "${ROOT_DIR}"

echo -e "${GREEN}== Gasless MVP Dev Up ==${NC}"

if [ ! -f .env ]; then
  echo -e "${RED}Error: .env not found.${NC}"
  echo "Create one from .env.example first: cp .env.example .env"
  exit 1
fi

if grep -q "<" .env; then
  echo -e "${RED}Error: .env still contains placeholder values like <...>.${NC}"
  echo "Fill CONTRACT_ADDRESS/USDC_ADDRESS and other required values first."
  exit 1
fi

if ! command -v python3 >/dev/null 2>&1; then
  echo -e "${RED}Error: python3 is required for frontend server.${NC}"
  exit 1
fi

echo -e "${GREEN}Starting frontend at http://127.0.0.1:4173 ...${NC}"
./scripts/run_frontend.sh > /tmp/gasless_frontend.log 2>&1 &
FRONTEND_PID=$!
sleep 1

if ! kill -0 "${FRONTEND_PID}" 2>/dev/null; then
  if grep -q "Address already in use" /tmp/gasless_frontend.log; then
    echo -e "${YELLOW}Port 4173 is already in use; trying to reuse existing frontend...${NC}"
    if curl -fsS --max-time 2 "http://127.0.0.1:4173" >/dev/null 2>&1; then
      echo -e "${GREEN}Using existing frontend at http://127.0.0.1:4173${NC}"
      FRONTEND_PID=""
    else
      echo -e "${RED}Port 4173 is in use but not serving frontend HTTP.${NC}"
      echo "Check /tmp/gasless_frontend.log and stop the conflicting process."
      exit 1
    fi
  else
    if grep -q "PermissionError: \\[Errno 1\\] Operation not permitted" /tmp/gasless_frontend.log; then
      echo -e "${RED}Frontend could not open port 4173 due local permission restrictions.${NC}"
      echo "Run from a normal shell session (not a restricted sandbox/container), or use another environment."
      exit 1
    fi
    echo -e "${RED}Frontend failed to start. Check /tmp/gasless_frontend.log${NC}"
    exit 1
  fi
fi

echo "Frontend log: /tmp/gasless_frontend.log"
echo -e "${GREEN}Starting relayer (will prompt for keystore password)...${NC}"

echo
./scripts/start_relayer.sh
