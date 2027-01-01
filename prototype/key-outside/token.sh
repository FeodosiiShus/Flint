#!/usr/bin/env bash
# The token of a run. Usage: ADAPTER_SECRET=... token.sh <seconds that it is valid>
set -euo pipefail
end=$(($(date +%s) + $1))
hash="$(printf '%s' "${end} ${ADAPTER_SECRET}" | openssl md5 -binary | openssl base64 | tr '+/' '-_' | tr -d '=')"
echo "${hash}.${end}"
