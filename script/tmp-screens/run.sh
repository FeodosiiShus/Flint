#!/usr/bin/env bash
set -euo pipefail

dmg="$1"
output="$2"
mkdir -p "${output}"
work="$(mktemp -d)"

report="${output}/reduce-transparency.txt"
app_sees() {
  swift -e 'import AppKit; print(NSWorkspace.shared.accessibilityDisplayShouldReduceTransparency)'
}
{
  echo "before, defaults: $(defaults read com.apple.universalaccess reduceTransparency 2>&1)"
  echo "before, NSWorkspace: $(app_sees)"
  echo "write: $(defaults write com.apple.universalaccess reduceTransparency -bool false 2>&1 && echo done)"
  killall cfprefsd 2>/dev/null || true
  sleep 3
  echo "after, defaults: $(defaults read com.apple.universalaccess reduceTransparency 2>&1)"
  echo "after, NSWorkspace: $(app_sees)"
} | tee "${report}"
sw_vers | tee -a "${report}"

python3 script/tmp-screens/picture.py "${output}/background.png"

mount_point="${work}/image"
hdiutil attach -quiet -nobrowse -readonly -mountpoint "${mount_point}" "${dmg}"
ditto "${mount_point}/"*.app "${work}/Flint.app"
hdiutil detach -quiet "${mount_point}"

export GIT_AUTHOR_NAME=Demo GIT_AUTHOR_EMAIL=demo@example.com GIT_COMMITTER_NAME=Demo GIT_COMMITTER_EMAIL=demo@example.com

for variant in with-picture without-picture; do
  directory="${output}/${variant}"
  mkdir -p "${directory}/screen" "${work}/${variant}/data/config"
  project="${work}/${variant}/fixture"
  cp -R script/ui-scripts/fixture "${project}"
  git init -q -b main "${project}"
  git -C "${project}" add .
  git -C "${project}" commit -qm "Add the forecast"
  git init -q --bare "${work}/${variant}/remote.git"
  git -C "${project}" remote add origin "${work}/${variant}/remote.git"
  git -C "${project}" push -qu origin main
  echo "// one more line" >>"${project}/sparse.rs"
  git -C "${project}" commit -qam "Say one more thing"

  if [[ "${variant}" == with-picture ]]; then
    printf '{"background_image": {"editor_and_tools": {"path": "%s"}}}\n' "${output}/background.png" \
      >"${work}/${variant}/data/config/settings.json"
  fi

  FLINT_UI_SCRIPT="${PWD}/script/tmp-screens/steps.json" FLINT_UI_SCRIPT_OUTPUT="${directory}" \
    "${work}/Flint.app/Contents/MacOS/flint" --user-data-dir "${work}/${variant}/data" "${project}" \
    >"${directory}/app.log" 2>&1 &
  app=$!
  for number in $(seq -w 1 80); do
    kill -0 "${app}" 2>/dev/null || break
    screencapture -x "${directory}/screen/${number}.png" || echo "screencapture failed"
    sleep 1.5
  done
  kill -9 "${app}" 2>/dev/null || true
  wait "${app}" || true
  [[ ! -e "${directory}/error.txt" ]] || cat "${directory}/error.txt"
  ls "${directory}"
done
