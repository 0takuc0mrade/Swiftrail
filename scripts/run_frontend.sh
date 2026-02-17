#!/bin/bash
set -e

GREEN='\033[0;32m'
RED='\033[0;31m'
NC='\033[0m'

if [ ! -d frontend ]; then
    echo -e "${RED}Error: frontend directory not found.${NC}"
    exit 1
fi

if ! command -v python3 >/dev/null 2>&1; then
    echo -e "${RED}Error: python3 is required to serve the frontend.${NC}"
    exit 1
fi

echo -e "${GREEN}Starting frontend at http://127.0.0.1:4173${NC}"
cd frontend
python3 -m http.server 4173
