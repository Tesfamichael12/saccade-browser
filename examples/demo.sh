#!/usr/bin/env bash
# The live demo. Works without internet. Press Enter to go to the next part.
# Usage: examples/demo.sh          DEMO_PAUSE=0 examples/demo.sh   (no waiting, for a test)
set -euo pipefail
cd "$(dirname "$0")/.."
saccade=${SACCADE:-target/release/saccade}
folder=$(mktemp -d)
export SACCADE_RUNTIME_DIR="$folder/run"
mkdir -m 700 "$SACCADE_RUNTIME_DIR"
python3 -u -m http.server 0 --bind 127.0.0.1 --directory bench/pages >"$folder/server.txt" 2>&1 &
server=$!
finish() {
    "$saccade" close >/dev/null 2>&1 || true
    kill "$server" 2>/dev/null || true
    rm -r "$folder"
}
trap finish EXIT
until port=$(grep -oP 'port \K[0-9]+' "$folder/server.txt"); do sleep 0.1; done
shop="http://127.0.0.1:$port/shop-en.html"

say() { printf '\n\033[1;33m== %s\033[0m\n' "$1"; }
show() { printf '\033[1m$ saccade %s\033[0m\n' "$*"; "$saccade" "$@" || echo "(exit code $?)"; }
next() { [ "${DEMO_PAUSE:-1}" = 0 ] || read -rsp $'\n[Enter]'; }

say "1. A shop page, in at most 200 tokens"
show open "$shop" --max-tokens 200 --goal "Notebook 1"
next
say "2. Three checked steps in one call"
show run examples/shop.json
next
say "3. A wrong result: we expect a payment page that never comes"
echo '[{"click": "button:Checkout", "expect": {"role": "heading", "name": "Payment"}}, {"click": "button:Confirm order"}]' \
    | tee "$folder/wrong.json"
show run "$folder/wrong.json"
next
say "4. What did it cost?"
show receipt
next
say "5. Record the order, switch the shop off, and repeat it"
show trace record "$folder/shop.trace" "$shop" examples/shop.json
kill "$server"
echo "(the shop is now off)"
show trace replay "$folder/shop.trace"
