"""The merge queue of script/ci-watch: what waits is merged on one branch and checked once.

The state is on GitHub only, so any waiter can go on where another one stopped:
  queue  open pull requests with the label QUEUE_LABEL, ordered by the time of the label
  train  the branch TRAIN_BRANCH: one commit "merge-train: #<number> <head>" per member on top of
         the main that it was built on
  run    the checks of the head of the train, started with that main as their base

Only a workflow can create branches (the proxy of cloud sessions refuses it), so `build` runs in
train.yml, whose concurrency group lets only one run at a time. Only the waiters can move main.
"""

import json
import math
import random
import time
from dataclasses import dataclass

TRAIN_BRANCH = "merge-train"
# The train is assembled here and then moved at once, so that nobody sees half of one.
BUILD_BRANCH = "merge-train-build"
TRAIN_WORKFLOW = "train.yml"
CHECKS_WORKFLOW = "checks.yml"
QUEUE_LABEL = "merge-queue"
NOTE = "Merge queue: "
PREFIX = "merge-train: #"
# 20 waiters share 5000 requests per hour. A step takes about 7, so the longer the queue, the more
# rarely each one looks: together they stay near one step every 20 seconds.
MINIMUM_POLL_SECONDS = 60
SECONDS_PER_MEMBER = 20
MAXIMUM_FAILURES = 3
UNFINISHED = ("queued", "in_progress", "pending", "waiting", "requested")


@dataclass
class Member:
    number: int
    commit: str
    # The tree of the train after this member.
    tree: str


@dataclass
class Train:
    head: str
    base: str
    members: list


def poll_seconds(queued):
    return max(MINIMUM_POLL_SECONDS, SECONDS_PER_MEMBER * queued)


def is_queued(pull):
    return any(label["name"] == QUEUE_LABEL for label in pull["labels"])


def queued_pulls(repository):
    pulls = repository.read("pulls?state=open&per_page=100")
    return {pull["number"]: pull for pull in pulls if is_queued(pull)}


def first_parents(commits, start):
    by_sha = {commit["sha"]: commit for commit in commits}
    while commit := by_sha.get(start):
        yield commit
        start = commit["parents"][0]["sha"] if commit["parents"] else None


def read_train(repository):
    if not (head := repository.branch_head(TRAIN_BRANCH)):
        return None
    members, base = [], head
    for commit in first_parents(repository.read(f"commits?sha={head}&per_page=100"), head):
        message = commit["commit"]["message"]
        if not message.startswith(PREFIX):
            break
        number, member = message.removeprefix(PREFIX).split()[:2]
        members.insert(0, Member(int(number), member, commit["commit"]["tree"]["sha"]))
        base = commit["parents"][0]["sha"]
    return Train(head, base, members) if members else None


def merged_members(repository, train, main):
    """How many members main has on top of the base of the train, or None for anything else."""
    if main == train.base:
        return 0
    found = []
    for commit in first_parents(repository.read("commits?sha=main&per_page=100"), main):
        if commit["sha"] == train.base:
            break
        found.insert(0, commit["parents"][-1]["sha"])
    else:
        # The base is the first parent of the oldest commit, which may be off the page.
        return None
    expected = [member.commit for member in train.members[: len(found)]]
    return len(found) if found == expected else None


def members_left(repository, train, queued):
    """The members that main still lacks, or None when the train can't be merged any more."""
    if not train:
        return None
    merged = merged_members(repository, train, repository.branch_head("main"))
    if merged is None:
        return None
    left = train.members[merged:]
    for member in left:
        pull = queued.get(member.number)
        if not pull or pull["draft"] or pull["head"]["sha"] != member.commit:
            return None
    return left or None


def train_run(repository, train):
    """The checks of a train and their jobs, or None. A run without the base input doesn't count."""
    query = f"event=workflow_dispatch&head_sha={train.head}"
    if not (run := repository.latest_run(CHECKS_WORKFLOW, query)):
        return None, []
    jobs = repository.jobs(run["id"])
    planned = any(job["name"].startswith("Plan") for job in jobs)
    if planned and not any(job["name"] == f"Plan (train {train.base})" for job in jobs):
        return None, []
    return run, jobs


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


def eligible(repository, queued):
    for number, pull in list(queued.items()):
        if reason := repository.pull_obstacle(pull, pull["head"]["sha"]):
            take_out(repository, number, reason)
            del queued[number]
    return queued


def conflicting_files(repository, main, commit):
    theirs = repository.read(f"compare/{main}...{commit}")["files"]
    ours = repository.read(f"compare/{commit}...{main}")["files"]
    shared = {file["filename"] for file in theirs} & {file["filename"] for file in ours}
    return ", ".join(sorted(shared)) or "unknown"


def move_branch(repository, branch, commit):
    if repository.branch_head(branch):
        repository.write("PATCH", f"git/refs/heads/{branch}", sha=commit, force=True)
    else:
        repository.write("POST", "git/refs", ref=f"refs/heads/{branch}", sha=commit)


def assemble(repository, wanted):
    """Put a train of the wanted pull requests on the current main and start its checks."""
    main = repository.branch_head("main")
    move_branch(repository, BUILD_BRANCH, main)
    head = main
    for pull in wanted:
        number, commit = pull["number"], pull["head"]["sha"]
        try:
            merge = repository.write(
                "POST",
                "merges",
                base=BUILD_BRANCH,
                head=commit,
                commit_message=f"{PREFIX}{number} {commit}",
            )
        except RuntimeError as error:
            # After another member it may only conflict with that one, which can still fail.
            if head != main:
                print(f"#{number} waits for the next train: {error}", flush=True)
            elif "409" in str(error):
                files = conflicting_files(repository, main, commit)
                reason = f"it conflicts with main. Files changed on both sides: {files}"
                take_out(repository, number, reason)
            else:
                take_out(repository, number, f"it can't be merged into a train: {error}")
            continue
        head = merge["sha"] if merge else head
    if head == main:
        return
    move_branch(repository, TRAIN_BRANCH, head)
    start_checks(repository, main)


def start_checks(repository, base):
    repository.write(
        "POST",
        f"actions/workflows/{CHECKS_WORKFLOW}/dispatches",
        ref=TRAIN_BRANCH,
        **{"inputs[base]": base},
    )


def build(repository):
    """What train.yml runs: keep the train that there is, or build the next one."""
    queued = eligible(repository, queued_pulls(repository))
    train = read_train(repository)
    suspects = []
    if train:
        run, jobs = train_run(repository, train)
        state = repository.checks_state(run, jobs) if run else None
        if members_left(repository, train, queued):
            if state in ("waiting", "passed"):
                return
            if state is None or state == "cancelled":
                start_checks(repository, train.base)
                return
        if state == "failed":
            if len(train.members) > 1:
                suspects = train.members[: math.ceil(len(train.members) / 2)]
            elif members_left(repository, train, queued):
                number = train.members[0].number
                report = repository.failure_report(jobs)
                take_out(repository, number, f"the checks failed: {run['html_url']}\n{report}")
                del queued[number]
            if run["status"] != "completed":
                repository.write("POST", f"actions/runs/{run['id']}/cancel")
    wanted = [
        queued[member.number]
        for member in suspects
        if member.number in queued and queued[member.number]["head"]["sha"] == member.commit
    ]
    if not wanted:
        wanted = sorted(queued.values(), key=lambda pull: labeled_at(repository, pull["number"]))
    if wanted:
        assemble(repository, wanted)


class Waiter:
    """One `script/ci-watch merge` that waits in the queue. `step` returns None to go on."""

    def __init__(self, repository, number, commit):
        self.repository = repository
        self.number = number
        self.commit = commit
        self.tree = None
        self.queued = 1
        self.refusals = 0
        self.failed_builds = set()

    def step(self):
        queued = queued_pulls(self.repository)
        self.queued = len(queued)
        if not (pull := queued.get(self.number)):
            return self.left_the_queue()
        if pull["draft"] or pull["head"]["sha"] != self.commit:
            reason = "it became a draft" if pull["draft"] else "it got a new commit"
            take_out(self.repository, self.number, reason)
            return self.repository.refused(self.number, reason)
        train = read_train(self.repository)
        left = members_left(self.repository, train, queued)
        if not left:
            return self.ask_for_a_train()
        for member in left:
            if member.number == self.number:
                self.tree = member.tree
        run, jobs = train_run(self.repository, train)
        state = self.repository.checks_state(run, jobs) if run else None
        if state == "waiting":
            return None
        if state != "passed":
            return self.ask_for_a_train()
        return self.merge(left)

    def left_the_queue(self):
        pull = self.repository.read(f"pulls/{self.number}")
        if pull["merged"]:
            if self.tree and self.tree != self.tree_of(pull["merge_commit_sha"]):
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

    def tree_of(self, commit):
        return self.repository.read(f"git/commits/{commit}")["tree"]["sha"]

    def ask_for_a_train(self):
        latest = self.repository.latest_run(TRAIN_WORKFLOW, "event=workflow_dispatch")
        if latest and latest["status"] in UNFINISHED:
            return None
        if latest and latest["conclusion"] == "failure":
            self.failed_builds.add(latest["id"])
            if len(self.failed_builds) >= MAXIMUM_FAILURES:
                reason = f"{TRAIN_WORKFLOW} keeps failing: {latest.get('html_url')}"
                take_out(self.repository, self.number, reason)
                return self.repository.refused(self.number, reason)
        self.repository.write(
            "POST", f"actions/workflows/{TRAIN_WORKFLOW}/dispatches", ref="main"
        )
        return None

    def merge(self, left):
        for member in left:
            if self.repository.performance_is_red(member.commit):
                return self.ask_for_a_train()
        main = self.repository.branch_head("main")
        for member in left:
            if self.repository.branch_head("main") != main:
                return None
            try:
                answer = self.repository.write(
                    "PUT",
                    f"pulls/{member.number}/merge",
                    merge_method="merge",
                    sha=member.commit,
                )
            except RuntimeError as error:
                return self.refusal(member, error)
            self.refusals = 0
            main = answer["sha"]
            print(f"Merged #{member.number} into main as {main[:7]}", flush=True)
            if self.tree_of(main) != member.tree:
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


def wait(repository, number, commit):
    waiter = Waiter(repository, number, commit)
    said = None
    while True:
        try:
            result = waiter.step()
        except (RuntimeError, ValueError, json.JSONDecodeError) as error:
            print(f"GitHub did not answer, trying again: {error}", flush=True)
            result = None
        if result is not None:
            return result
        if said != waiter.queued:
            said = waiter.queued
            print(f"Waiting in the merge queue, {said} in it", flush=True)
        time.sleep(poll_seconds(waiter.queued) + random.uniform(0, 10))


def status(repository):
    queued = queued_pulls(repository)
    print(f"\nMerge queue: {', '.join(f'#{number}' for number in queued) or 'empty'}", flush=True)
    if queued and (train := read_train(repository)):
        run, jobs = train_run(repository, train)
        members = ", ".join(f"#{member.number}" for member in train.members)
        state = repository.checks_state(run, jobs) if run else "no checks"
        url = run["html_url"] if run else ""
        print(f"Train on {train.base[:7]} with {members}: {state} {url}", flush=True)
