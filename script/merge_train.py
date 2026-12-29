#!/usr/bin/env python3
"""The merge queue of script/ci-watch: what waits is merged locally and checked once.

  script/merge_train.py BASE PULLS
      What the jobs of checks.yml run for a train: merge the pull requests into the checked out BASE.

Nothing is written to a branch. The state is on GitHub only, so any waiter can go on where another
one stopped:
  queue  open pull requests with the label QUEUE_LABEL, ordered by the time of the label
  train  a run of checks.yml started by hand on the branch of one of its members, with the inputs
         "base" and "pulls". Its title is "Train <base> <number>@<head>@<tree> ...", where the tree
         is the one after merging that member.
Every job of that run merges the same heads into the same base and fails if a tree differs.
"""

import math
import os
import random
import subprocess
import sys
import time
from dataclasses import dataclass
from pathlib import Path

DIRECTORY = Path(__file__).resolve().parent.parent
CHECKS_WORKFLOW = "checks.yml"
# A run uses these files of the branch that it was started on, so that branch needs the same ones
# as the tree that is tested.
TRAIN_WORKFLOWS = (".github/workflows/checks.yml", ".github/workflows/run-checks.yml")
QUEUE_LABEL = "merge-queue"
NOTE = "Merge queue: "
TITLE = "Train "
RESULT_JOBS = ("Checks result", "Draft checks result")
FAILED_CONCLUSIONS = ("failure", "timed_out", "startup_failure")
TREE_LENGTH = 12
# 20 waiters share 5000 requests per hour. A step takes about 5, so the longer the queue, the more
# rarely each one looks: together they stay near one step every 20 seconds.
MINIMUM_POLL_SECONDS = 60
SECONDS_PER_MEMBER = 20
MAXIMUM_FAILURES = 3
# How far back a shallow checkout fetches main and the heads. Without a depth it would get the whole
# history of the upstream project below the branch point.
HISTORY_STEP = 1000
# Every job and every waiter makes the same commits.
IDENTITY = {
    f"GIT_{role}_{key}": value
    for role in ("AUTHOR", "COMMITTER")
    for key, value in (
        ("NAME", "merge train"),
        ("EMAIL", "merge-train@localhost"),
        ("DATE", "2000-01-01T00:00:00Z"),
    )
}


@dataclass
class Member:
    number: int
    head: str
    # The first characters of the tree after this member.
    tree: str


@dataclass
class Train:
    run: dict
    base: str
    members: list


def git(*arguments, check=True):
    completed = subprocess.run(
        ["git", *arguments],
        cwd=DIRECTORY,
        env={**os.environ, **IDENTITY},
        capture_output=True,
        text=True,
        check=False,
    )
    if check and completed.returncode != 0:
        raise RuntimeError(f"git {' '.join(arguments)}: {completed.stderr.strip()}")
    return completed


def has(commit):
    return git("cat-file", "-e", f"{commit}^{{commit}}", check=False).returncode == 0


def fetch(*references):
    git("fetch", "--quiet", "--no-tags", "origin", *references)


def is_shallow():
    return git("rev-parse", "--is-shallow-repository").stdout.strip() == "true"


def has_history(main, head):
    return git("merge-base", main, head, check=False).returncode == 0


def ensure(main, pulls=()):
    """Have a commit of main and the heads of pull requests, as (number, head), with enough history
    to merge them."""
    references = [f"refs/pull/{number}/head" for number, head in pulls if not has(head)]
    if not references and has(main) and all(has_history(main, head) for _, head in pulls):
        return
    if is_shallow():
        # Without the files of the history: git fetches the few that a merge reads.
        fetch(f"--depth={HISTORY_STEP}", "--filter=blob:none", main, *references)
    else:
        fetch(*references, *([] if has(main) else [main]))
    for _, head in pulls:
        for _ in range(MAXIMUM_FAILURES * 2):
            if has_history(main, head):
                break
            fetch(f"--deepen={HISTORY_STEP}", main, head)


def merge_commit(onto, head):
    """The commit that merges `head` into `onto` and no files, or None and the conflicting files.
    Touches no branch and no checkout."""
    merged = git("merge-tree", "--write-tree", "--name-only", "--no-messages", onto, head, check=False)
    tree, *files = merged.stdout.split("\n")
    if merged.returncode == 1:
        return None, [name for name in files if name]
    if merged.returncode != 0:
        raise RuntimeError(f"git merge-tree {onto} {head}: {merged.stderr.strip()}")
    commit = git("commit-tree", tree, "-p", onto, "-p", head, "-m", "Merge train")
    return commit.stdout.strip(), []


def tree_of(commit):
    return git("rev-parse", f"{commit}^{{tree}}").stdout.strip()


def differs(first, second, *paths):
    return git("diff", "--quiet", first, second, "--", *paths, check=False).returncode != 0


def parse_pulls(text):
    members = [entry.split("@") for entry in text.split()]
    return [Member(int(number), head, tree) for number, head, tree in members]


def check_out_train(base, text):
    members = parse_pulls(text)
    ensure(base, [(member.number, member.head) for member in members])
    commit = base
    for member in members:
        commit, files = merge_commit(commit, member.head)
        if not commit:
            raise RuntimeError(f"#{member.number} conflicts: {', '.join(files)}")
        if not tree_of(commit).startswith(member.tree):
            raise RuntimeError(f"#{member.number} gives another tree than {member.tree}")
        print(f"Merged #{member.number} at {member.head[:7]}, tree {member.tree}", flush=True)
    git("checkout", "--quiet", "--detach", commit)


def poll_seconds(queued):
    return max(MINIMUM_POLL_SECONDS, SECONDS_PER_MEMBER * queued)


def is_queued(pull):
    return any(label["name"] == QUEUE_LABEL for label in pull["labels"])


def queued_pulls(repository):
    pulls = repository.read("pulls?state=open&per_page=100")
    return {pull["number"]: pull for pull in pulls if is_queued(pull)}


def train_runs(repository):
    """The trains, newest first."""
    path = f"actions/workflows/{CHECKS_WORKFLOW}/runs?event=workflow_dispatch&per_page=30"
    trains = []
    for run in repository.read(path)["workflow_runs"]:
        if run["display_title"].startswith(TITLE):
            base, pulls = run["display_title"].removeprefix(TITLE).split(" ", 1)
            trains.append(Train(run, base, parse_pulls(pulls)))
    return sorted(trains, key=lambda train: train.run["id"], reverse=True)


def state_of(train, jobs):
    """"failed" from the first failed job on, also in a run that was cancelled afterwards."""
    run = train.run
    if any(j["conclusion"] in FAILED_CONCLUSIONS and j["name"] not in RESULT_JOBS for j in jobs):
        return "failed"
    if run["status"] != "completed":
        return "waiting"
    if run["conclusion"] == "cancelled":
        return "cancelled"
    passed = any(j["name"] == RESULT_JOBS[0] and j["conclusion"] == "success" for j in jobs)
    return "passed" if run["conclusion"] == "success" and passed else "failed"


def merged_members(train, main):
    """How many members main has on top of the base of the train, or None for anything else."""
    if main == train.base:
        return 0
    ensure(main)
    listing = git("log", "--first-parent", "--format=%P", f"{train.base}..{main}", check=False)
    parents = [line.split() for line in reversed(listing.stdout.splitlines())]
    if listing.returncode != 0 or not parents or parents[0][0] != train.base:
        return None
    heads = [commits[-1] for commits in parents]
    expected = [member.head for member in train.members[: len(heads)]]
    return len(heads) if heads == expected else None


def members_left(train, queued, main):
    """The members that main still lacks, or None when the train can't be merged any more."""
    merged = merged_members(train, main)
    if merged is None:
        return None
    left = train.members[merged:]
    for member in left:
        pull = queued.get(member.number)
        if not pull or pull["draft"] or pull["head"]["sha"] != member.head:
            return None
    return left or None


def take_out(repository, number, reason):
    print(f"Taken out of the queue: #{number}, {reason}", flush=True)
    repository.write("POST", f"issues/{number}/comments", body=NOTE + reason)
    try:
        repository.write("DELETE", f"issues/{number}/labels/{QUEUE_LABEL}")
    except RuntimeError as error:
        # Someone else was faster.
        print(error, flush=True)


def labeled_at(repository, number):
    events = repository.read(f"issues/{number}/events?per_page=100")
    times = [
        event["created_at"]
        for event in events
        if event["event"] == "labeled" and event["label"]["name"] == QUEUE_LABEL
    ]
    return (max(times, default=""), number)


def obstacle(repository, pull, main):
    """Why a queued pull request can't be part of a train, or None."""
    head = pull["head"]["sha"]
    if pull["head"]["repo"]["full_name"].lower() != repository.name.lower():
        return "it comes from a fork"
    if reason := repository.pull_obstacle(pull, head):
        return reason
    ensure(main, [(pull["number"], head)])
    return None


def changes_workflows(main, head):
    start = git("merge-base", main, head).stdout.strip()
    return differs(start, head, *TRAIN_WORKFLOWS)


def assemble(repository, wanted, main):
    """Merge the wanted pull requests into main locally. Returns those that fit together, the
    commit with all of them, and the one that changes the workflows of a train, if any."""
    members, commit, changer = [], main, None
    for pull in wanted:
        number, head = pull["number"], pull["head"]["sha"]
        changes = changes_workflows(main, head)
        if changes and changer:
            # A run has the workflows of one branch only.
            print(f"#{number} waits for the next train: #{changer} changes the workflows")
            continue
        merged, files = merge_commit(commit, head)
        if merged:
            changer = number if changes else changer
            commit = merged
            members.append((pull, Member(number, head, tree_of(merged)[:TREE_LENGTH])))
        elif commit == main:
            reason = f"it conflicts with main. Conflicting files: {', '.join(files)}"
            take_out(repository, number, reason)
        else:
            # It may only conflict with a member before it, which can still fail.
            print(f"#{number} waits for the next train: {', '.join(files)}", flush=True)
    return members, commit, changer


def start_train(repository, wanted, main):
    members, commit, changer = assemble(repository, wanted, main)
    if not members:
        return
    for pull, _ in members:
        if not differs(commit, pull["head"]["sha"], *TRAIN_WORKFLOWS):
            break
    else:
        take_out(
            repository,
            changer or members[0][0]["number"],
            "no branch in the train has the workflows that it would test. Merge origin/main into "
            "the branch, push, and wait for script/ci-watch checks",
        )
        return
    pulls = " ".join(f"{m.number}@{m.head}@{m.tree}" for _, m in members)
    repository.write(
        "POST",
        f"actions/workflows/{CHECKS_WORKFLOW}/dispatches",
        ref=pull["head"]["ref"],
        **{"inputs[base]": main, "inputs[pulls]": pulls},
    )
    print(f"Started a train on {main[:7]} with {pulls}", flush=True)


def build(repository, queued, last, state, jobs, main):
    """Replace the last train, which can't be merged, by the next one."""
    for number, pull in list(queued.items()):
        if reason := obstacle(repository, pull, main):
            take_out(repository, number, reason)
            del queued[number]
    suspects = []
    if state == "failed":
        if len(last.members) > 1:
            suspects = last.members[: math.ceil(len(last.members) / 2)]
        elif members_left(last, queued, main):
            number = last.members[0].number
            report = repository.failure_report(jobs)
            take_out(repository, number, f"the checks failed: {last.run['html_url']}\n{report}")
            del queued[number]
    wanted = [
        queued[member.number]
        for member in suspects
        if member.number in queued and queued[member.number]["head"]["sha"] == member.head
    ]
    if not wanted:
        wanted = sorted(queued.values(), key=lambda pull: labeled_at(repository, pull["number"]))
    if wanted:
        start_train(repository, wanted, main)


def cancel(repository, trains):
    for train in trains:
        try:
            repository.write("POST", f"actions/runs/{train.run['id']}/cancel")
        except RuntimeError as error:
            # It has ended, or someone else was faster.
            print(error, flush=True)


def current_train(repository, queued, main):
    """The train to wait for or to merge, or None after starting the next one. Returns the train,
    the members that main lacks and its state."""
    trains = train_runs(repository)
    running = [train for train in reversed(trains) if train.run["status"] != "completed"]
    # Of two that were started at the same moment the earlier one goes on.
    for train in running:
        jobs = repository.jobs(train.run["id"])
        state = state_of(train, jobs)
        if state in ("waiting", "passed") and (left := members_left(train, queued, main)):
            cancel(repository, [other for other in running if other is not train])
            return train, left, state
    last, state, jobs = None, None, []
    for train in trains:
        jobs = repository.jobs(train.run["id"])
        state = state_of(train, jobs)
        if state != "cancelled":
            last = train
            break
    if state == "passed" and (left := members_left(last, queued, main)):
        return last, left, state
    build(repository, queued, last, state if last else None, jobs, main)
    cancel(repository, running)
    return None


class Waiter:
    """One `script/ci-watch merge` that waits in the queue. `step` returns None to go on."""

    def __init__(self, repository, number, commit):
        self.repository = repository
        self.number = number
        self.commit = commit
        self.tree = None
        self.queued = 1
        self.refusals = 0
        self.failures = 0

    def step(self):
        queued = queued_pulls(self.repository)
        self.queued = len(queued)
        if not (pull := queued.get(self.number)):
            return self.left_the_queue()
        if pull["draft"] or pull["head"]["sha"] != self.commit:
            reason = "it became a draft" if pull["draft"] else "it got a new commit"
            take_out(self.repository, self.number, reason)
            return self.repository.refused(self.number, reason)
        main = self.repository.branch_head("main")
        if not (current := current_train(self.repository, queued, main)):
            return None
        _, left, state = current
        for member in left:
            if member.number == self.number:
                self.tree = member.tree
        return self.merge(left, main) if state == "passed" else None

    def left_the_queue(self):
        pull = self.repository.read(f"pulls/{self.number}")
        if pull["merged"]:
            if self.tree and not self.tree_on_github(pull["merge_commit_sha"]).startswith(self.tree):
                return self.repository.another_main(self.number)
            print(f"Result: merged #{self.number}, commit {self.commit[:7]}, into main", flush=True)
            return self.repository.merged(self.commit)
        # The list of open pull requests can lag behind a label that was just added.
        if pull["state"] == "open" and is_queued(pull):
            return None
        comments = self.repository.read(f"issues/{self.number}/comments?per_page=100")
        notes = [c["body"] for c in comments if c["body"].startswith(NOTE)]
        reason = notes[-1].removeprefix(NOTE) if notes else "someone removed the label, or closed it"
        return self.repository.refused(self.number, reason)

    def tree_on_github(self, commit):
        return self.repository.read(f"git/commits/{commit}")["tree"]["sha"]

    def merge(self, left, main):
        for member in left:
            if self.repository.performance_is_red(member.head):
                take_out(self.repository, member.number, "its performance check failed")
                return None
        for member in left:
            if self.repository.branch_head("main") != main:
                return None
            try:
                answer = self.repository.write(
                    "PUT", f"pulls/{member.number}/merge", merge_method="merge", sha=member.head
                )
            except RuntimeError as error:
                return self.refusal(member, error)
            self.refusals = 0
            main = answer["sha"]
            print(f"Merged #{member.number} into main as {main[:7]}", flush=True)
            if not self.tree_on_github(main).startswith(member.tree):
                return self.repository.another_main(member.number)
        return self.left_the_queue() if self.tree else None

    def refusal(self, member, error):
        """Another waiter may have merged it just now, so only a lasting refusal counts."""
        print(f"GitHub did not merge #{member.number}: {error}", flush=True)
        self.refusals += 1
        if self.refusals >= MAXIMUM_FAILURES:
            take_out(self.repository, member.number, f"GitHub refuses to merge it: {error}")
            self.refusals = 0
        return None

    def failed(self, error):
        """A step that did not work. Gives up when several in a row don't."""
        print(f"The step failed, trying again: {error}", flush=True)
        self.failures += 1
        if self.failures < MAXIMUM_FAILURES * 2:
            return None
        take_out(self.repository, self.number, f"the merge queue keeps failing: {error}")
        return self.repository.refused(self.number, str(error))


def wait(repository, number, commit):
    waiter = Waiter(repository, number, commit)
    said = None
    while True:
        try:
            result = waiter.step()
            waiter.failures = 0
        except (RuntimeError, ValueError) as error:
            result = waiter.failed(error)
        if result is not None:
            return result
        if said != waiter.queued:
            said = waiter.queued
            print(f"Waiting in the merge queue, {said} in it", flush=True)
        time.sleep(poll_seconds(waiter.queued) + random.uniform(0, 10))


def status(repository):
    queued = queued_pulls(repository)
    print(f"\nMerge queue: {', '.join(f'#{number}' for number in queued) or 'empty'}", flush=True)
    if queued and (trains := train_runs(repository)):
        train = trains[0]
        members = ", ".join(f"#{member.number}" for member in train.members)
        state = state_of(train, repository.jobs(train.run["id"]))
        print(f"Train on {train.base[:7]} with {members}: {state} {train.run['html_url']}")


if __name__ == "__main__":
    try:
        check_out_train(*sys.argv[1:])
    except RuntimeError as error:
        sys.exit(str(error))
