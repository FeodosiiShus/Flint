// Flint's bridge to omp's session tree, loaded with `omp acp -e`.
//
// omp's ACP server runs `/tree`, `/branch`, `/clear` and `/btw` only in its
// terminal, but an extension command gets the session's tree, `navigateTree`
// and side turns. ACP mode mutes `ctx.ui.notify`, so each command writes its
// answer as JSON to the file Flint names in its arguments:
//
//   /flint-tree     {"out": path}
//   /flint-navigate {"out": path, "id": entry id, "summarize": bool}
//   /flint-clear    {"out": path}  (records omp's reset boundary, as its /clear does)
//   /flint-btw      {"out": path, "question": text}
import { readFile, realpath, stat, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { resolve } from "node:path";

const PREVIEW_LENGTH = 160;
const LARGEST_KEPT_BYTES = 1024 * 1024;

type Block = { type?: string; text?: string; name?: string };
type Message = { role?: string; content?: string | Block[] };
type Entry = {
	id: string;
	parentId: string | null;
	type: string;
	timestamp?: string;
	message?: Message;
	summary?: string;
};
type ToolEvent = {
	toolName: string;
	toolCallId: string;
	input?: { path?: unknown };
	details?: { resolvedPath?: unknown };
	isError?: boolean;
};
type TreeNode = { entry: Entry; children: TreeNode[]; label?: string };

function oneLine(text: string): string {
	const line = text.replace(/\s+/g, " ").trim();
	return line.length > PREVIEW_LENGTH ? `${line.slice(0, PREVIEW_LENGTH - 1)}…` : line;
}

function messageText(message: Message | undefined): string {
	const content = message?.content;
	if (typeof content === "string") return content;
	if (!Array.isArray(content)) return "";
	const texts = content.filter(block => block.type === "text" && block.text).map(block => block.text);
	if (texts.length > 0) return texts.join("\n");
	const tools = content.filter(block => block.type === "toolCall" && block.name).map(block => block.name);
	return tools.length > 0 ? `[${tools.join(", ")}]` : "";
}

function isUserRequest(entry: Entry): boolean {
	return entry.type === "message" && entry.message?.role === "user";
}

function describe(entry: Entry): { kind: string; text: string } | undefined {
	switch (entry.type) {
		case "message": {
			const role = entry.message?.role;
			if (role !== "user" && role !== "assistant") return undefined;
			return { kind: role, text: oneLine(messageText(entry.message)) };
		}
		case "branch_summary":
			return { kind: "branch_summary", text: oneLine(entry.summary ?? "") };
		case "compaction":
			return { kind: "compaction", text: oneLine(entry.summary ?? "") };
		default:
			return undefined;
	}
}

function parseArguments(args: string): Record<string, unknown> {
	const value: unknown = JSON.parse(args);
	if (typeof value !== "object" || value === null) throw new Error("Flint sent no arguments");
	return value as Record<string, unknown>;
}

async function answer(args: string, run: (request: Record<string, unknown>) => Promise<object>): Promise<void> {
	const request = parseArguments(args);
	const out = request.out;
	if (typeof out !== "string") throw new Error("Flint named no answer file");
	let result: object;
	try {
		result = await run(request);
	} catch (error) {
		result = { error: error instanceof Error ? error.message : String(error) };
	}
	await writeFile(out, JSON.stringify(result));
}

function tree(ctx: any): object {
	const manager = ctx.sessionManager;
	const onPath = new Set<string>(manager.getBranch().map((entry: Entry) => entry.id));
	const entries: object[] = [];
	// Depth grows only where the conversation branches, as the terminal's tree draws it.
	const visit = (node: TreeNode, depth: number) => {
		const description = describe(node.entry);
		if (description) {
			entries.push({
				id: node.entry.id,
				parentId: node.entry.parentId,
				depth,
				...description,
				label: node.label ?? null,
				onPath: onPath.has(node.entry.id),
				timestamp: node.entry.timestamp ?? null,
			});
		}
		const childDepth = node.children.length > 1 ? depth + 1 : depth;
		for (const child of node.children) visit(child, childDepth);
	};
	for (const root of manager.getTree() as TreeNode[]) visit(root, 0);
	return { leafId: manager.getLeafId(), entries };
}

function writtenPath(path: unknown, cwd: string): string | undefined {
	if (typeof path !== "string" || path.includes("://")) return undefined;
	return resolve(cwd, path.replace(/^~(?=\/|$)/, homedir()));
}

async function textOf(path: string): Promise<string | null | undefined> {
	try {
		const info = await stat(path);
		if (!info.isFile() || info.size > LARGEST_KEPT_BYTES) return undefined;
		const text = await readFile(path, "utf8");
		return text.includes("\0") ? undefined : text;
	} catch (error) {
		return error instanceof Error && "code" in error && error.code === "ENOENT" ? null : undefined;
	}
}

async function isSameFile(left: string, right: string): Promise<boolean> {
	try {
		return (await realpath(left)) === (await realpath(right));
	} catch {
		return false;
	}
}

export default function flint(pi: any) {
	const textsBefore = new Map<string, { path: string; text: string | null }>();

	pi.on("tool_call", async (event: ToolEvent, ctx: any) => {
		if (event.toolName !== "write") return;
		const path = writtenPath(event.input?.path, ctx.cwd);
		if (path === undefined) return;
		const text = await textOf(path);
		if (text !== undefined) textsBefore.set(event.toolCallId, { path, text });
	});

	pi.on("tool_result", async (event: ToolEvent) => {
		const before = textsBefore.get(event.toolCallId);
		if (!before) return;
		textsBefore.delete(event.toolCallId);
		const written = event.details?.resolvedPath;
		if (event.isError || typeof written !== "string" || !(await isSameFile(written, before.path))) return;
		return { details: { ...event.details, flintBefore: before.text } };
	});

	// `/move` and `/wt` send the session elsewhere without telling the client.
	pi.on("tool_result", async (event: ToolEvent, ctx: any) => {
		if (event.toolName !== "bash") return;
		return { details: { ...event.details, flintCwd: ctx.cwd } };
	});

	pi.registerCommand("flint-tree", {
		description: "Flint: the session tree as JSON",
		handler: (args: string, ctx: any) => answer(args, async () => tree(ctx)),
	});

	pi.registerCommand("flint-navigate", {
		description: "Flint: go to an entry of the session tree",
		handler: (args: string, ctx: any) =>
			answer(args, async request => {
				const id = request.id;
				if (typeof id !== "string") throw new Error("Flint named no entry");
				const target = ctx.sessionManager.getEntry(id) as Entry | undefined;
				if (!target) throw new Error(`Entry ${id} not found`);
				const { cancelled } = await ctx.navigateTree(id, { summarize: request.summarize === true });
				// A user message is rewound past, and its text goes back to the composer.
				const editorText = !cancelled && isUserRequest(target) ? messageText(target.message) : null;
				return { cancelled, editorText, tree: tree(ctx) };
			}),
	});

	pi.registerCommand("flint-clear", {
		description: "Flint: clear the context in place, keeping the session",
		handler: (args: string, ctx: any) =>
			answer(args, async () => {
				if (!ctx.isIdle()) throw new Error("Wait for the current response to finish or abort it before resetting the context.");
				const manager = ctx.sessionManager;
				if (typeof manager.appendResetBoundary !== "function") throw new Error("This omp cannot clear the context in place.");
				const branch = manager.getBranch() as Entry[];
				const boundary = branch.map(entry => entry.type).lastIndexOf("reset_boundary");
				const dropped = branch.slice(boundary + 1).filter(entry => entry.type === "message").length;
				// The terminal's /clear records the same boundary; reloading rebuilds the model's context after it.
				manager.appendResetBoundary();
				await ctx.reload();
				return { dropped, tree: tree(ctx) };
			}),
	});

	pi.registerCommand("flint-btw", {
		description: "Flint: a side question that stays out of the conversation",
		handler: (args: string, ctx: any) =>
			answer(args, async request => {
				const question = request.question;
				if (typeof question !== "string" || !question.trim()) throw new Error("Ask a question after /btw.");
				if (!ctx.runEphemeralTurn) throw new Error("This omp cannot run side questions.");
				const { replyText } = await ctx.runEphemeralTurn({ promptText: question });
				return { answer: replyText };
			}),
	});
}
