# shellcheck shell=bash
# Sourced by the jobs: a synthetic key, the stand-in for the provider and the adapter, all owned by the
# user of the job, whom the writer is not.
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# Outside /home/runner, so that only the modes of the files say what the writer can read.
out=/tmp/prototype
mkdir -p "$out"
chmod 755 "$out"

milliseconds() { echo $(($(date +%s%N) / 1000000)); }

begin="$(milliseconds)"
if ! command -v nginx > /dev/null; then
    sudo apt-get install --yes --quiet nginx > /dev/null || { sudo apt-get update --quiet > /dev/null && sudo apt-get install --yes --quiet nginx > /dev/null; }
fi
echo "setup: install nginx $(($(milliseconds) - begin)) ms"
nginx -V 2>&1 | grep -o 'nginx/[0-9.]*\|--with-http_secure_link_module'

# Older than the key: everything written after it is searched.
touch "/tmp/before-the-key"
KEY="synthetic-key-$(openssl rand -hex 24)"
ADAPTER_SECRET="$(openssl rand -hex 32)"
export ADAPTER_SECRET

openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=provider.test -addext subjectAltName=DNS:provider.test \
    -keyout "${out}/provider.key" -out "${out}/provider.crt" 2> /dev/null
echo "127.0.0.1 provider.test" | sudo tee -a /etc/hosts > /dev/null
STANDIN_KEY="$KEY" STANDIN_SECRET_FILE=/tmp/adapter/nginx.conf python3 "${here}/provider.py" 8443 "${out}/provider.crt" "${out}/provider.key" "${out}/provider.log" \
    > "${out}/provider.out" 2>&1 &
sleep 1

begin="$(milliseconds)"
adapter=/tmp/adapter
ADAPTER_KEY="$KEY" "${here}/../../script/agent-adapter" start "$adapter" 8766 provider.test:8443 /inference/go/anthropic "${out}/provider.crt"
TOKEN="$("${here}/../../script/agent-adapter" token 7200)"
echo "setup: configure and start the adapter, make a token $(($(milliseconds) - begin)) ms"
DIRECT=https://provider.test:8443/inference/go/anthropic
ADAPTER=http://127.0.0.1:8766
# A broken setup ends here and says why, not after the timeouts of the client.
if ! curl --silent --fail --max-time 20 --header "authorization: Bearer ${TOKEN}" --data '{"model":"m","messages":[{"role":"user","content":"hi"}]}' "${ADAPTER}/v1/messages" > /dev/null; then
    tail -n 20 "${out}/provider.out" "${adapter}/error.log" "${out}/provider.log"
    exit 1
fi
