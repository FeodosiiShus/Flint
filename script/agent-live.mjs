// While a job of the workflow "Agent task" runs, GitHub shows its log only to a browser: the API
// answers 404 until the job has ended. This connects the job with the rest of GitHub meanwhile. Every few
// seconds it
// - uploads what the job has said so far as an artifact,
// - puts the messages that the owner sent with the workflow "Message to an agent task" into the inbox that
//   script/agent-task reads,
// - uploads each candidate of script/agent-task as an artifact, for script/agent-publish,
// - and writes down for script/agent-task what the checks of the last candidate say.
import { existsSync, mkdirSync, readdirSync, renameSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

// The tests of a deep crate take ten minutes longer than the linters. When one of these fails, the fix
// doesn't wait for the tests: they have to start again after it anyway.
const SLOW = /^Checks \/ (Tests|Record)|^Checks result/;

/**
 * @param github the client of actions/github-script
 * @param artifact the client of @actions/artifact
 * @param options.name the artifact
 * @param options.work the work folder of script/agent-task, with live.log, inbox, candidate and ci
 * @param options.done this file exists once the work has ended
 * @param options.prefix how the title of a message for this job begins
 * @param options.since messages before this time were for somebody else
 * @param options.candidate what the names of the candidates begin with, before their number
 * @param options.branch the branch that they are pushed to
 */
export async function live(github, artifact, options) {
  const { owner, repo, name, work, done, prefix, since, candidate, branch } = options;
  const { seconds = 10, patience = 300, log = console.log } = options;
  const file = join(work, "live.log");
  const candidates = join(work, "candidate");
  const delivered = new Set();
  const etags = new Map();
  let uploaded = 0;
  let exists = false;
  let offered = 0;
  let offeredAt = 0;
  let run;
  let looks = 0;

  async function upload() {
    const size = existsSync(file) ? statSync(file).size : 0;
    if (size === uploaded) return;
    // An artifact can't be changed, only replaced.
    if (exists) await artifact.deleteArtifact(name);
    exists = false;
    await artifact.uploadArtifact(name, [file], work, { retentionDays: 1 });
    exists = true;
    uploaded = size;
  }

  // The runs of a workflow, or nothing if they are the same as the last time: GitHub doesn't count such an
  // answer by its limit of 1000 requests an hour.
  async function runsOf(workflow, query) {
    try {
      const answer = await github.request(`GET /repos/{owner}/{repo}/actions/workflows/${workflow}/runs`, {
        owner,
        repo,
        event: "workflow_dispatch",
        ...query,
        headers: etags.has(workflow) ? { "if-none-match": etags.get(workflow) } : {},
      });
      etags.set(workflow, answer.headers.etag);
      return answer.data.workflow_runs;
    } catch (error) {
      if (error.status === 304) return [];
      throw error;
    }
  }

  async function receive() {
    // Only the owner spends the model's limits, see agent-task-round.yml.
    const runs = await runsOf("agent-message.yml", { actor: owner, per_page: 30 });
    for (const run of runs.reverse()) {
      if (delivered.has(run.id) || run.created_at < since || !run.display_title.startsWith(prefix)) continue;
      delivered.add(run.id);
      // Not visible in the inbox before it is complete.
      const draft = join(work, `message-${run.id}`);
      writeFileSync(draft, run.display_title.slice(prefix.length));
      renameSync(draft, join(work, "inbox", String(run.id)));
    }
  }

  async function offer() {
    const folder = join(candidates, String(offered + 1));
    if (!existsSync(folder)) return;
    const files = readdirSync(folder).map((name) => join(folder, name));
    await artifact.uploadArtifact(`${candidate}${offered + 1}`, files, folder, { retentionDays: 1 });
    offered += 1;
    offeredAt = Date.now();
    run = undefined;
  }

  async function check() {
    const folder = join(work, "ci", String(offered));
    if (offered === 0 || existsSync(join(folder, "result"))) return;
    mkdirSync(folder, { recursive: true });
    const say = (answer) => writeFileSync(join(folder, "result"), `${answer}\n`);
    if (!run) {
      // script/agent-publish writes the name of the candidate into the last line of the commit.
      const line = `Agent-Task: ${candidate.replace(/^candidate-/, "")}${offered}`;
      const runs = await runsOf("checks.yml", { branch, per_page: 10 });
      run = runs.find((run) => run.head_commit.message.trimEnd().endsWith(line));
      if (!run) {
        // Such as a candidate that can't be pushed. The session doesn't wait for what never comes.
        if (Date.now() - offeredAt > patience * 1000) say("never started");
        return;
      }
    }
    // Each of these is counted, and the checks take minutes.
    looks += 1;
    if (looks % 4 !== 1) return;
    const { data } = await github.request("GET /repos/{owner}/{repo}/actions/runs/{run_id}/jobs", {
      owner,
      repo,
      run_id: run.id,
      per_page: 100,
    });
    const failed = data.jobs.filter((job) => job.conclusion === "failure" && job.name !== "Checks result");
    for (const job of failed) {
      const path = join(folder, `${job.name.replaceAll("/", "-")}.log`);
      if (existsSync(path)) continue;
      const answer = await github.request("GET /repos/{owner}/{repo}/actions/jobs/{job_id}/logs", {
        owner,
        repo,
        job_id: job.id,
      });
      const text = typeof answer.data === "string" ? answer.data : Buffer.from(answer.data).toString();
      writeFileSync(path, text.replace(/^\uFEFF?\d{4}-\S+Z /gm, ""));
    }
    const result = data.jobs.find((job) => job.name === "Checks result");
    const others = data.jobs.filter((job) => !SLOW.test(job.name));
    if (result?.status === "completed") say(result.conclusion);
    else if (failed.some((job) => !SLOW.test(job.name)) && others.every((job) => job.status === "completed")) say("failure");
  }

  for (;;) {
    // Before the upload, so that the last one has everything.
    const ended = existsSync(done);
    for (const step of [upload, receive, offer, check]) {
      // The work matters more than looking at it.
      await step().catch((error) => log(`${step.name}: ${error.message}`));
    }
    if (ended) return;
    await sleep(seconds * 1000);
  }
}
