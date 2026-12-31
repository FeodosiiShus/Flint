// While a job of the workflow "Agent task" runs, GitHub shows its log only to a browser: the API
// answers 404 until the job has ended. This makes the job readable and writable meanwhile: every few
// seconds it uploads what the job has said so far as an artifact, and puts the messages that the owner
// sent with the workflow "Message to an agent task" into the inbox that script/agent-task reads.
import { existsSync, renameSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

/**
 * @param github the client of actions/github-script
 * @param artifact the client of @actions/artifact
 * @param options.name the artifact
 * @param options.work the work folder of script/agent-task, with live.log and inbox
 * @param options.done this file exists once the work has ended
 * @param options.prefix how the title of a message for this job begins
 * @param options.since messages before this time were for somebody else
 */
export async function live(github, artifact, options) {
  const { owner, repo, name, work, done, prefix, since, seconds = 10, log = console.log } = options;
  const file = join(work, "live.log");
  const delivered = new Set();
  let uploaded = 0;
  let exists = false;
  let etag;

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

  async function receive() {
    let answer;
    try {
      answer = await github.request("GET /repos/{owner}/{repo}/actions/workflows/agent-message.yml/runs", {
        owner,
        repo,
        event: "workflow_dispatch",
        // Only the owner spends the model's limits, see agent-task-round.yml.
        actor: owner,
        per_page: 30,
        // An answer that didn't change isn't counted by the limit of 1000 requests an hour.
        headers: etag ? { "if-none-match": etag } : {},
      });
    } catch (error) {
      if (error.status === 304) return;
      throw error;
    }
    etag = answer.headers.etag;
    for (const run of answer.data.workflow_runs.reverse()) {
      if (delivered.has(run.id) || run.created_at < since || !run.display_title.startsWith(prefix)) continue;
      delivered.add(run.id);
      // Not visible in the inbox before it is complete.
      const draft = join(work, `message-${run.id}`);
      writeFileSync(draft, run.display_title.slice(prefix.length));
      renameSync(draft, join(work, "inbox", String(run.id)));
    }
  }

  for (;;) {
    // Before the upload, so that the last one has everything.
    const ended = existsSync(done);
    for (const step of [upload, receive]) {
      // The work matters more than looking at it.
      await step().catch((error) => log(`${step.name}: ${error.message}`));
    }
    if (ended) return;
    await sleep(seconds * 1000);
  }
}
