#!/usr/bin/env bash
# The time that the adapter adds, on one runner: raw requests and whole calls of Claude Code.
set -euo pipefail
# shellcheck source=setup.sh
source "$(dirname "$0")/setup.sh"
nproc
DIRECT_TOKEN="$KEY" ADAPTER_TOKEN="$TOKEN" python3 "${here}/latency.py" "$DIRECT" "$ADAPTER" "${out}/provider.crt" 200 "${out}/latency.json"
export CLAUDE_CONFIG_DIR="${out}/config" CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 NODE_EXTRA_CA_CERTS="${out}/provider.crt"
: > "${out}/claude-direct"
: > "${out}/claude-adapter"
cd "$out"
call() { # call <way> <url> <token>
    ANTHROPIC_BASE_URL="$2" ANTHROPIC_AUTH_TOKEN="$3" claude -p "say hello" --model muse-ember-1.1 --output-format json |
        jq '.duration_api_ms' >> "${out}/claude-$1"
}
for number in $(seq 1 30); do
    if ((number % 2)); then call direct "$DIRECT" "$KEY"; call adapter "$ADAPTER" "$TOKEN"; else call adapter "$ADAPTER" "$TOKEN"; call direct "$DIRECT" "$KEY"; fi
done
for way in direct adapter; do
    python3 -c 'import statistics, sys; v = sorted(float(line) for line in open(sys.argv[1])); q = statistics.quantiles(v, n=4); print("claude -p, time in the API,", sys.argv[2], {"median": statistics.median(v), "p25": q[0], "p75": q[2], "n": len(v)})' "${out}/claude-${way}" "$way"
done
