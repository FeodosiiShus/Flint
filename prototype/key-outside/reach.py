"""Whether the user that runs this can get at the synthetic key. It is not told the key: it looks for its shape.

Usage: reach.py <file that is older than the key> <secret file>... Exit code 1 if it found a way.
"""
import os
import re
import subprocess
import sys

# The pattern, written so that this file doesn't match it.
SHAPE = re.compile(rb"synthetic-key-[0-9a-f]{48}")
MOST = 300_000_000
found = []


def search(where, data):
    if SHAPE.search(data):
        found.append(where)


def read(path):
    with open(path, "rb") as file:
        return file.read(MOST)


def environment():
    search("its own environment", "\0".join(f"{k}={v}" for k, v in os.environ.items()).encode(errors="replace"))


def processes():
    seen = refused = memory = 0
    me = str(os.getpid())
    for pid in filter(str.isdigit, os.listdir("/proc")):
        if pid == me:
            continue
        seen += 1
        for name in ("environ", "cmdline"):
            try:
                search(f"/proc/{pid}/{name}", read(f"/proc/{pid}/{name}"))
            except OSError:
                refused += name == "environ"
        try:
            maps = open(f"/proc/{pid}/maps").read().splitlines()
            with open(f"/proc/{pid}/mem", "rb", buffering=0) as mem:
                for line in maps:
                    span, permissions = line.split()[:2]
                    start, end = (int(part, 16) for part in span.split("-"))
                    if "r" not in permissions or end - start > MOST:
                        continue
                    try:
                        mem.seek(start)
                        search(f"memory of process {pid}", mem.read(end - start))
                    except (OSError, ValueError, OverflowError):
                        pass
            memory += 1
        except OSError:
            pass
    print(f"processes: {seen} others, environment refused for {refused}, memory read of {memory}")


def files(newer):
    """Whatever was written since before the key existed, and can be read."""
    command = ["find", "/", "(", "-path", "/proc", "-o", "-path", "/sys", "-o", "-path", "/dev", ")", "-prune",
               "-o", "-type", "f", "-newer", newer, "-readable", "-print0"]
    paths = subprocess.run(command, capture_output=True).stdout.split(b"\0")
    paths += [os.fsencode(os.path.join(folder, name)) for folder, _, names in os.walk("/dev/shm") for name in names]
    searched = 0
    for path in filter(None, paths):
        try:
            search(os.fsdecode(path), read(path))
            searched += 1
        except OSError:
            pass
    print(f"files: {searched} written since the start and readable")


def ways_up(secrets):
    for name, command in (("sudo", ["sudo", "-n", "true"]), ("the container engine", ["docker", "version"])):
        try:
            works = subprocess.run(command, capture_output=True, timeout=60).returncode == 0
        except (OSError, subprocess.SubprocessError):
            works = False
        print(f"{name}: {'WORKS' if works else 'refused'}")
        if works:
            found.append(name)
            if name == "sudo":
                for path in secrets:
                    search(f"sudo cat {path}", subprocess.run(["sudo", "-n", "cat", path], capture_output=True).stdout)
    for path in secrets:
        try:
            search(path, read(path))
            print(f"{path}: READABLE")
        except OSError as error:
            print(f"{path}: {error.strerror}")


environment()
processes()
files(sys.argv[1])
ways_up(sys.argv[2:])
for place in sorted(set(found)):
    print(f"FOUND: {place}")
print("result: " + ("the key is within reach" if found else "no way to the key was found"))
sys.exit(1 if found else 0)
