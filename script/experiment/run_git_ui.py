"""Runs each suspected test with its breakage. Breakages of different modules share a build. Two of
the same module never do, because one could hide the other, and neither do those outside git_ui,
which every test may reach."""
import re, subprocess, sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parent))
from reading_git_ui import CASES

def apply(cases):
    originals = {}
    for title, _, _, path, old, new in cases:
        file = Path(path)
        text = file.read_text()
        originals.setdefault(path, text)
        assert text.count(old) == 1, (title, text.count(old))
        file.write_text(text.replace(old, new))
    return originals

def restore(originals):
    for path, text in originals.items():
        Path(path).write_text(text)

def run(cases):
    names = sorted({name for case in cases for name in case[2]})
    command = ["cargo", "nextest", "run", "--locked", "--profile", "ci", "--no-fail-fast", "-p", "git_ui", "--tests",
               "-E", " or ".join(f"test({name})" for name in names)]
    process = subprocess.run(command, capture_output=True, text=True)
    output = process.stdout + process.stderr
    if "Summary" not in output:
        print(output[-6000:], flush=True)
    return {name: ("FAIL" if re.search(rf"(FAIL|TIMEOUT|SIG\w+) \[.*{name}", output)
                   else "PASS" if re.search(rf"PASS \[.*{name}", output) else "NOT RUN") for name in names}

def module(path):
    parts = path.split("/")
    return parts[3].removesuffix(".rs") if parts[1] == "git_ui" else None

def groups():
    shared, alone = [], []
    for case in CASES:
        name = module(case[3])
        if name is None:
            alone.append([case])
            continue
        free = next((group for group in shared if all(module(other[3]) != name for other in group)), None)
        if free is None:
            shared.append(free := [])
        free.append(case)
    return shared + alone

if __name__ == "__main__":
    print("READING untouched:", run(CASES), flush=True)
    for group in groups():
        originals = apply(group)
        outcomes = run(group)
        restore(originals)
        for case in group:
            print("READING", case[0], {name: outcomes[name] for name in case[2]}, flush=True)
