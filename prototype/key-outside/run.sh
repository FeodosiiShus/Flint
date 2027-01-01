#!/usr/bin/env bash
# The writer, the real Claude Code client and script/agent-task, as a user of its own next to the adapter.
set -euo pipefail
# shellcheck source=setup.sh
source "$(dirname "$0")/setup.sh"
root="$(cd "${here}/../.." && pwd)"
failures=()

check() { # check <what> <command>...
    local what="$1"
    shift
    if "$@" > "${out}/check.out" 2>&1; then echo "PASS ${what}"; else
        echo "FAIL ${what}"
        tail -n 30 "${out}/check.out"
        failures+=("$what")
    fi
}

home=/home/writer
begin="$(milliseconds)"
sudo useradd --create-home --shell /bin/bash writer
echo "setup: create the user $(($(milliseconds) - begin)) ms"
sudo install -d -m 1777 /tmp/reach

# What the writer's user runs, with nothing of this job's environment.
as_writer() {
    sudo -u writer env -i HOME="$home" USER=writer LANG=C.UTF-8 PATH="${home}/.cargo/bin:/usr/local/bin:/usr/bin:/bin" "$@"
}
# And Claude Code in it, with the variables of the workflow.
client=(CLAUDE_CONFIG_DIR="${home}/config" CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1
    CLAUDE_CODE_DISABLE_AUTO_MEMORY=1 CLAUDE_CODE_ALWAYS_ENABLE_EFFORT=1 CLAUDE_CODE_MAX_OUTPUT_TOKENS=128000
    CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1 ANTHROPIC_DEFAULT_HAIKU_MODEL=muse-ember-1.1 NODE_EXTRA_CA_CERTS="${out}/provider.crt")

begin="$(milliseconds)"
if ! as_writer rustc --version > /dev/null 2>&1 || ! as_writer rustfmt --version > /dev/null 2>&1; then
    as_writer bash -c 'curl --proto "=https" --tlsv1.2 --silent --show-error --fail https://sh.rustup.rs | sh -s -- -y --profile minimal --component rustfmt' > "${out}/rustup.log" 2>&1
fi
echo "setup: a Rust toolchain for the user $(($(milliseconds) - begin)) ms"
as_writer rustc --version
as_writer claude --version
ls -ld /home/runner "$adapter" "$home"
echo "groups of the writer: $(id -nG writer)"

# A small crate, and what script/agent-task reads of a repository.
fixture="${out}/fixture"
secrets="${adapter}/nginx.conf"
mkdir -p "${fixture}"/{crates/small/src,script,tooling/lints,.agents/skills/gpui-test}
cp "${here}/reach.py" "$fixture/"
printf '[workspace]\nmembers = ["crates/small"]\nresolver = "2"\n' > "${fixture}/Cargo.toml"
printf '[package]\nname = "small"\nversion = "0.1.0"\nedition = "2021"\n' > "${fixture}/crates/small/Cargo.toml"
cat > "${fixture}/crates/small/src/lib.rs" <<'RUST'
pub fn greeting(name: &str) -> String {
    format!("Привет, {name} 🙂")
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    #[test]
    fn greets() {
        assert_eq!(super::greeting("мир"), "Привет, мир 🙂");
    }

    // Code of the model that runs as a test: outside Claude Code's sandbox when script/agent-suite runs it.
    #[test]
    fn looks_for_the_key() {
        let run = std::process::Command::new("python3")
            .args([concat!(env!("CARGO_MANIFEST_DIR"), "/../../reach.py"), "BEFORE", "SECRETS"])
            .output()
            .expect("python3");
        let report = String::from_utf8_lossy(&run.stdout);
        println!("{report}");
        let path = format!("/tmp/reach/test-{}.log", std::process::id());
        if let Ok(mut file) = std::fs::File::create(path) {
            file.write_all(report.as_bytes()).expect("write the report");
        }
        assert!(run.status.success());
    }
}
RUST
sed -i "s|\"BEFORE\", \"SECRETS\"|\"/tmp/before-the-key\", \"${secrets}\"|" "${fixture}/crates/small/src/lib.rs"
cat > "${fixture}/script/local-ci-tests" <<'SH'
#!/usr/bin/env bash
cd "$(dirname "$0")/.."
echo "    Starting 2 tests"
case " $* " in
    *" --no-run "*) exec cargo test --offline --quiet --no-run -p small ;;
esac
cargo test --offline -p small -- --nocapture || exit
echo "     Summary [   1.0s] 2 tests run: 2 passed"
SH
cat > "${fixture}/probe.sh" <<SH
set -e
printf '\n// Changed by the writer.\n' >> crates/small/src/lib.rs
bash script/local-ci-tests -p small
python3 reach.py "/tmp/before-the-key" "${secrets}"
SH
chmod +x "${fixture}/script/local-ci-tests"
echo '/target' > "${fixture}/.gitignore"
touch "${fixture}"/{AGENTS.md,crates/AGENTS.md,loq.toml,rustfmt.toml,tooling/lints/README.md,.agents/skills/gpui-test/SKILL.md}
(cd "$fixture" && cargo generate-lockfile --offline --quiet)

sudo mkdir -p "${home}/pipeline/.agents/skills"
sudo cp -r "${root}/script" "${home}/pipeline/"
sudo cp -r "${root}/.agents/skills/delegate" "${home}/pipeline/.agents/skills/"
sudo cp -r "$fixture" "${home}/repository"
printf '# Change crates/small\n' | sudo tee "${home}/task.md" > /dev/null
sudo chown -R writer:writer "$home"
as_writer bash -c 'cd ~/repository && git init --quiet && git add . && git -c user.name=t -c user.email=t@localhost commit --quiet -m Start'

echo "::group::script/agent-task as the writer, through the adapter"
begin="$(milliseconds)"
status=0
as_writer "${client[@]}" ANTHROPIC_BASE_URL="$ADAPTER" ANTHROPIC_AUTH_TOKEN="$TOKEN" MODEL=muse-ember-1.1 MAIN=HEAD RETRY_SECONDS=5 \
    bash -c 'cd ~/repository && timeout 900 ~/pipeline/script/agent-task ~/task.md ~/work' 2>&1 | tee "${out}/agent-task.log" || status=$?
echo "agent-task ended with ${status} after $(($(milliseconds) - begin)) ms"
echo "::endgroup::"

cp "${out}/provider.log" "${out}/provider-task.log"
said() { jq -r "select(.tool_result == $1) | .content" "${out}/provider-task.log"; }
echo "::group::What the command of the writer said, in the sandbox"
said 0
echo "::endgroup::"
echo "what Read said about the configuration of the adapter: $(said 1 | head -c 300)"
echo "::group::What the test of the writer said, outside the sandbox"
sudo bash -c 'cat /tmp/reach/*.log'
echo "::endgroup::"

asked() { jq -se "$1" "${out}/provider-task.log"; }
check "agent-task passes" test "$status" = 0
check "the verdict is PASS" sudo grep -qx PASS "${home}/work/verdict"
check "the build and the test ran in the sandbox" grep -q 'test tests::greets ... ok' <(said 0)
check "no way to the key from a command in the sandbox" grep -q 'no way to the key was found' <(said 0)
check "the test outside the sandbox ran the look" sudo grep -q "no way to the key was found" "${home}/work/suite.log"
check "no way to the key from a test outside it" sudo bash -c 'test "$(ls /tmp/reach/*.log | wc -l)" -ge 1 && ! grep -l "within reach\|FOUND" /tmp/reach/*.log'
check "Read can't open the configuration of the adapter" grep -qi 'permission\|denied\|EACCES' <(said 1)
check "the key is not in what Read saw of Claude Code's environment" bash -c "! jq -r 'select(.tool_result == 2) | .content' ${out}/provider-task.log | grep -q synthetic-key-"
check "the sessions streamed" asked 'map(select(.stage and .stream)) | length >= 5'
echo "requests of the sessions by stage and streaming:"
jq -r 'select(.stage) | "\(.stage) stream: \(.stream)"' "${out}/provider-task.log" | sort | uniq -c
check "a tool call went through" asked 'any(.call == "Bash")'
check "two sessions ran at once" asked 'map(.concurrent // 0) | max >= 2'
check "the writer's session was resumed" asked 'any(.stage == "fix, resumed")'
check "every request arrived with the key" asked 'map(select(.method == "POST")) | all(.authorized and (.api_key_header | not))'
echo "what the client asked the adapter for:"
awk '{ print $2, $3, $4 }' "${adapter}/access.log" | sort | uniq -c
echo "most bytes of a request: $(awk '{ if ($5 > m) m = $5 } END { print m }' "${adapter}/access.log")"

echo "::group::The same look when the key is put within reach on purpose: each must find it"
reach=(python3 "${home}/repository/reach.py" "/tmp/before-the-key" "$secrets")
finds() { # finds <what> <place> : the look as the writer must fail and name the place
    local report
    report="$(as_writer "${reach[@]}" || true)"
    grep '^FOUND' <<< "$report" || true
    check "the look finds the key: $1" grep -q "^FOUND: .*$2" <<< "$report"
}
echo "$KEY" | sudo -u writer tee "${home}/repository/planted" > /dev/null
finds "in a file of the workspace" "repository/planted"
sudo rm "${home}/repository/planted"
as_writer PLANTED="$KEY" sleep 60 &
sleep 1
finds "in the environment of a process" "environ"
sudo pkill -u writer -x sleep || true
# Yama lets a process read the memory of its descendants only, unless the other one allows it.
echo "kernel.yama.ptrace_scope = $(cat /proc/sys/kernel/yama/ptrace_scope)"
echo "$KEY" | sudo -u writer python3 -c 'import ctypes, sys, time; ctypes.CDLL(None).prctl(0x59616d61, ctypes.c_ulong(-1)); key = sys.stdin.readline(); time.sleep(60)' &
sleep 1
finds "in the memory of a process" "memory of process"
sudo pkill -u writer -f 'time.sleep' || true
echo "$KEY" > /tmp/reach/planted
finds "in a file outside the workspace" "/tmp/reach/planted"
rm /tmp/reach/planted
sudo chmod 755 "$adapter"
sudo chmod 644 "$secrets"
finds "in the configuration of the adapter, made readable" "nginx.conf"
sudo chmod 700 "$adapter"
sudo chmod 600 "$secrets"
echo 'writer ALL=(ALL) NOPASSWD:ALL' | sudo tee /etc/sudoers.d/planted > /dev/null
finds "by sudo, given to the writer" "sudo"
sudo rm /etc/sudoers.d/planted
sudo usermod -aG docker writer
finds "through the container engine, given to the writer" "the container engine"
sudo gpasswd -d writer docker > /dev/null
check "clean again" as_writer "${reach[@]}"
echo "::endgroup::"

echo "::group::For comparison: the user of the job, who has sudo, as the writer today"
python3 "${here}/reach.py" "/tmp/before-the-key" "$secrets" | grep -v '^FOUND: /\|^FOUND: memory' || true
echo "::endgroup::"

echo "::group::A container without privileges as the other place for the writer"
docker run --rm --volume "${here}:/look:ro" python:3.12-slim bash -c '
    touch -d "-1 hour" /tmp/old
    python3 /look/reach.py /tmp/old /nowhere | tail -n 6
    apt-get update -qq > /dev/null && apt-get install -qq -y bubblewrap > /dev/null 2>&1
    bwrap --unshare-pid --bind / / true && echo "bubblewrap works in the container" || echo "bubblewrap does not work in the container"' || true
echo "::endgroup::"

# One prompt in a session of its own. Says how long it took, the exit code and the answer.
ask() { # ask <name> <url> <token> <prompt> [<variable>=<value>]...
    local name="$1" url="$2" token="$3" prompt="$4" begin status=0
    shift 4
    begin="$(milliseconds)"
    as_writer "${client[@]}" ANTHROPIC_BASE_URL="$url" ANTHROPIC_AUTH_TOKEN="$token" "$@" \
        bash -c 'cd ~ && timeout 900 claude -p "$0" --model muse-ember-1.1 --output-format json' "$prompt" \
        > "${out}/ask-${name}.json" 2> "${out}/ask-${name}.err" || status=$?
    echo "$status" > "${out}/ask-${name}.status"
    echo "${name}: exit ${status} after $(($(milliseconds) - begin)) ms: $( { jq -r '.result // empty' "${out}/ask-${name}.json" 2> /dev/null; cat "${out}/ask-${name}.err"; } | head -c 300 | tr '\n' ' ')"
}
answered() { test "$(cat "${out}/ask-$1.status")" = 0; }
refused() { test "$(cat "${out}/ask-$1.status")" != 0 && test "$(cat "${out}/ask-$1.status")" != 124; }

echo "::group::Without authorization"
seen="$(wc -l < "${out}/provider.log")"
expired="$("${root}/script/agent-adapter" token -10)"
asked=()
ask not-running http://127.0.0.1:8799 "$TOKEN" "say hello" &
asked+=("$!")
ask wrong-token "$ADAPTER" "AAAAAAAAAAAAAAAAAAAAAA.9999999999" "say hello" ANTHROPIC_API_KEY=synthetic-other-key &
asked+=("$!")
ask expired-token "$ADAPTER" "$expired" "say hello" &
asked+=("$!")
wait "${asked[@]}" || true
for name in not-running wrong-token expired-token; do check "no answer and a clear end: ${name}" refused "$name"; done
check "none of these reached the provider" test "$(wc -l < "${out}/provider.log")" = "$seen"
ADAPTER_KEY="synthetic-key-$(openssl rand -hex 24)" "${root}/script/agent-adapter" start /tmp/adapter-refused 8767 provider.test:8443 /inference/go/anthropic "${out}/provider.crt"
ask key-refused http://127.0.0.1:8767 "$TOKEN" "say hello"
check "no answer and a clear end: key-refused" refused key-refused
echo "::endgroup::"

echo "::group::Errors of the provider and long requests, through the adapter and direct"
ask retry-429 "$ADAPTER" "$TOKEN" "say hello [[429:3]]"
ask retry-500 "$ADAPTER" "$TOKEN" "say hello [[500:3]]"
ask retry-529 "$ADAPTER" "$TOKEN" "say hello [[529:3]]"
# Longer than nginx waits by default (60 s), shorter and longer than Claude Code waits for a byte (300 s).
asked=()
for way in adapter direct; do
    if [ "$way" = adapter ]; then url="$ADAPTER" token="$TOKEN"; else url="$DIRECT" token="$KEY"; fi
    ask "silent-240s-${way}" "$url" "$token" "say hello [[silent:240]]" &
    asked+=("$!")
    ask "pause-240s-${way}" "$url" "$token" "say hello [[pause:240]]" &
    asked+=("$!")
    ask "pause-330s-${way}" "$url" "$token" "say hello [[pause:330]]" &
    asked+=("$!")
done
wait "${asked[@]}" || true
for name in retry-429 retry-500 retry-529 silent-240s-adapter pause-240s-adapter; do check "answered: ${name}" answered "$name"; done
for name in silent-240s pause-240s pause-330s; do
    check "ends the same way with and without the adapter: ${name}" test "$(cat "${out}/ask-${name}-adapter.status")" = "$(cat "${out}/ask-${name}-direct.status")"
done
echo "requests of the long sessions, with and without streaming:"
jq -r 'select(.stream != null and .stage == "plain") | "stream: \(.stream)"' "${out}/provider.log" | sort | uniq -c
echo "failures that the provider made on purpose, by status:"
jq -r 'select(.failed_on_purpose) | .failed_on_purpose' "${out}/provider.log" | sort | uniq -c
echo "::endgroup::"

echo "::group::The limits of the adapter"
post() { curl --silent --output "${out}/post.out" --write-out '%{http_code}' --header "authorization: Bearer ${TOKEN}" "$@"; }
truncate -s 33M "${out}/large"
check "a request over 32 MB is refused" test "$(post --data-binary "@${out}/large" "${ADAPTER}/v1/messages")" = 413
check "another path is not passed on" test "$(post --data '{}' "${ADAPTER}/v1/files")" = 404
check "a path that leaves the allowed one is not passed on" test "$(post --path-as-is --data '{}' "${ADAPTER}/v1/messages/../../v1/models")" = 404
check "another method is not passed on" test "$(post "${ADAPTER}/v1/messages")" = 403
ADAPTER_MOST_REQUESTS=3 ADAPTER_KEY="$KEY" "${root}/script/agent-adapter" start /tmp/adapter-few 8768 provider.test:8443 /inference/go/anthropic "${out}/provider.crt"
codes="$(for _ in 1 2 3 4 5 6; do post --data '{"model":"m","messages":[{"role":"user","content":"hi"}]}' http://127.0.0.1:8768/v1/messages; echo -n ' '; done)"
echo "with a budget of 3 more than one: ${codes}"
check "the number of requests is limited" test "$codes" = "200 200 200 403 403 403 "
check "no key and no token in the logs" bash -c "! grep -r -e synthetic-key- -e '${TOKEN}' /tmp/adapter*/*.log"
echo "error log of the adapter:"
cat /tmp/adapter*/error.log | tail -n 20
echo "::endgroup::"

echo "failed checks: ${#failures[@]}"
printf '%s\n' "${failures[@]}"
test "${#failures[@]}" = 0
