#!/usr/bin/env bash
# Starts both servers on this computer, with small limits, and really uses each one.
# Usage: ./test.sh [vm|cloudflare]
set -euo pipefail
cd "$(dirname "$0")"
here=$PWD
export SEGREDO=segredo-de-teste-123
folder=$(mktemp -d)
processes=()
finish() {
    for p in "${processes[@]}"; do kill "$p" 2>/dev/null || true; done
    wait 2>/dev/null || true
    rm -rf "$folder"
}
trap finish EXIT

wait_for() {
    for _ in $(seq 60); do
        curl -fsS --noproxy '*' "$1/v1/saude" >/dev/null 2>&1 && return
        sleep 0.5
    done
    echo "The server didn't start at $1"; cat "$folder"/*.log; exit 1
}

run_tests() {
    echo "== $1"
    (cd client && NUVEM=$2 cargo test --quiet)
}

if [[ ${1:-all} != cloudflare ]]; then
    (cd vm && cargo build --quiet)
    DADOS=$folder/vm ENDERECO=127.0.0.1:8091 CONTA_MB=10 ARQUIVO_MB=5 COPIAS_POR_JOGO=3 \
        "${CARGO_TARGET_DIR:-$here/vm/target}/debug/saveplus-nuvem" >"$folder/vm.log" 2>&1 &
    processes+=($!)
    wait_for http://127.0.0.1:8091
    run_tests "VM" http://127.0.0.1:8091
fi

if [[ ${1:-all} != vm ]]; then
    cd cloudflare
    [[ -d node_modules ]] || npm ci --silent
    export WRANGLER_SEND_METRICS=false
    echo "== Login"
    node --test tests/login.test.js
    npx wrangler d1 migrations apply NUVEM_DB --local --persist-to "$folder/cf" >"$folder/migrate.log" 2>&1
    node node_modules/wrangler/bin/wrangler.js dev --port 8092 --persist-to "$folder/cf" --var "SEGREDO:$SEGREDO" \
        --var CONTA_MB:10 --var ARQUIVO_MB:5 --var COPIAS_POR_JOGO:3 >"$folder/cf.log" 2>&1 </dev/null &
    processes+=($!)
    cd ..
    wait_for http://127.0.0.1:8092
    run_tests "Cloudflare" http://127.0.0.1:8092
fi
