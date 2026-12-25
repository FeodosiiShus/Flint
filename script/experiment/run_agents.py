"""Runs six tests of agents_window with the feature they are about broken: first as they are on
main, then as the patch changes them."""
import subprocess, sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parent))
from run_git_ui import apply, restore, outcomes

T = "crates/agents_window/src/thread.rs"
GROUPS = [
    [("no changed files", 0, ["thread_updates_share_the_threads_diffs_instead_of_copying_them"], T,
      "    pub fn changed_diffs(&self) -> &[ComputedDiff] {\n        &self.changed_files\n", "    pub fn changed_diffs(&self) -> &[ComputedDiff] {\n        &self.changed_files[..0]\n"),
     ("no keywords", 0, ["keyword_letters_come_in_text_order"], "crates/agents_window/src/thread/keywords.rs",
      "        Harness::Omp => omp_letters(text),\n        Harness::ClaudeCode => claude_letters(text),\n", "        Harness::Omp => omp_letters(\"\"),\n        Harness::ClaudeCode => claude_letters(\"\"),\n"),
     ("typing goes nowhere", 0, ["typing_in_a_session_does_not_draw_its_transcript"], "crates/agents_window/src/thread_view/composer.rs",
      "impl Focusable for ComposerArea {\n    fn focus_handle(&self, cx: &App) -> FocusHandle {\n        self.composer.focus_handle(cx)", "impl Focusable for ComposerArea {\n    fn focus_handle(&self, cx: &App) -> FocusHandle {\n        cx.focus_handle()")],
    [("no replayed message", 0, ["an_empty_replayed_user_chunk_adds_no_message"], T,
      "SessionUpdate::UserMessageChunk(chunk) => self.apply_user_message(chunk),", "SessionUpdate::UserMessageChunk(chunk) => drop(chunk),"),
     ("plan ignored", 0, ["an_empty_todo_list_clears_the_plan"], T,
      "                self.plan = plan\n                    .entries\n                    .into_iter()\n", "                self.plan = plan\n                    .entries\n                    .into_iter()\n                    .take(0)\n")],
    [("title ignored", 0, ["only_claude_codes_words_and_tools_start_work_without_a_prompt"], T, "                    self.title = title.into();\n                    self.has_agent_title = true;", "                    drop(title);")],
]

def run(names):
    command = ["cargo", "nextest", "run", "--locked", "--profile", "ci", "--no-fail-fast", "-p", "agents_window",
               "--tests", "-E", " or ".join(f"test({name})" for name in names)]
    process = subprocess.run(command, capture_output=True, text=True)
    output = process.stdout + process.stderr
    if "Summary" not in output:
        print(output[-6000:], flush=True)
    seen = outcomes(output, names)
    if "NOT RUN" in seen.values():
        print(output[-6000:], flush=True)
        sys.exit(f"AGENTS ERROR: {seen}")
    return seen

if __name__ == "__main__":
    for version in ["old", "new"]:
        if version == "new":
            subprocess.run(["git", "apply", str(Path(__file__).parent / "agents.patch")], check=True)
        untouched = run([name for group in GROUPS for case in group for name in case[2]])
        print("AGENTS", version, "untouched", untouched, flush=True)
        if set(untouched.values()) != {"PASS"}:
            sys.exit("AGENTS ERROR: the tests have to pass before anything is broken")
        for group in GROUPS:
            originals = apply(group)
            seen = run([name for case in group for name in case[2]])
            restore(originals)
            for case in group:
                print("AGENTS", version, case[0], {name: seen[name] for name in case[2]}, flush=True)
