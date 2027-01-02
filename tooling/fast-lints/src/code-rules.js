/** The rules that CI reports on new or changed code. `name` is as the compiler prints it, without `clippy::`. */
export const CODE_RULES = [
  {
    name: "unwrap_used",
    tool: "clippy",
    // The workspace denies it, and a forced warning would not: nothing else fails in test code,
    // or where the `expect` above old code was removed.
    tests: true,
    denied: true,
    scope: "line",
    fix: "Handle the missing case with `?`, `let ... else` or an `unwrap_or` instead of `unwrap`.",
  },
  {
    name: "get_unwrap",
    tool: "clippy",
    tests: false,
    scope: "line",
    fix: "Handle the missing case with `?`, `let ... else` or an `unwrap_or` instead of `unwrap`.",
  },
  {
    name: "string_slice",
    tool: "clippy",
    tests: false,
    scope: "line",
    fix: "Take the text with `get(..)`, `strip_prefix` or `split_once`, and handle the missing case.",
  },
  {
    name: "indexing_slicing",
    tool: "clippy",
    tests: false,
    scope: "line",
    fix: "Take the element with `get(..)` or iterate, and handle the missing case.",
  },
  {
    name: "panic",
    tool: "clippy",
    tests: false,
    scope: "line",
    fix: "Return an error instead of `panic!`.",
  },
  {
    name: "todo",
    tool: "clippy",
    // The workspace denies it, and a forced warning would not: nothing else fails in test code,
    // or where the `expect` above old code was removed.
    tests: true,
    denied: true,
    scope: "line",
    fix: "Return an error instead of `todo!`, or finish the missing case.",
  },
  {
    name: "unimplemented",
    tool: "clippy",
    tests: false,
    scope: "line",
    fix: "Return an error instead of `unimplemented!`, or finish the missing case.",
  },
  {
    name: "unchecked_time_subtraction",
    tool: "clippy",
    tests: false,
    scope: "line",
    fix: "Use `checked_sub` or `saturating_duration_since` instead of subtracting a duration directly.",
  },
  {
    name: "cognitive_complexity",
    tool: "clippy",
    tests: true,
    scope: "item",
    fix: "Split the function into smaller functions.",
  },
  {
    name: "too_many_fields",
    tool: "dylint",
    tests: true,
    scope: "item",
    fix: "Group what belongs together into types of their own, or list a `#[repr(C)]` type whose layout is dictated from outside in `REPR_C_EXCEPTIONS` in the lint.",
  },
  {
    name: "too_many_optional_fields",
    tool: "dylint",
    tests: true,
    scope: "item",
    fix: "Group what is present or absent together into types of their own.",
  },
  {
    name: "too_many_parameters",
    tool: "dylint",
    tests: true,
    scope: "item",
    fix: "Put values that belong together in a type of their own, or make it a method on the type that owns them.",
  },
  {
    name: "too_many_methods",
    tool: "dylint",
    tests: true,
    scope: "labels",
    fix: "Move state and its methods into a type of its own that `self` owns.",
  },
  {
    name: "string_error",
    tool: "dylint",
    tests: true,
    scope: "line",
    fix: "Use an error enum with `thiserror` where the caller distinguishes cases, otherwise `anyhow::Result` with `.context(..)`.",
  },
  {
    name: "string_state",
    tool: "dylint",
    tests: true,
    scope: "line",
    fix: "Use an enum with serde that is read once where the data arrives, with a variant for unknown values.",
  },
  {
    name: "disguised_indexing",
    tool: "dylint",
    tests: false,
    scope: "line",
    fix: "Handle the missing element instead of unwrapping the lookup, index or slice.",
  },
  {
    name: "lost_error",
    tool: "dylint",
    tests: false,
    scope: "line",
    fix: "Propagate the error with `?`, log it with `.log_err()`, or handle it in a match arm that uses it, instead of throwing it away.",
  },
  {
    name: "fixed_wait_in_test",
    tool: "dylint",
    tests: true,
    scope: "line",
    fix: "Wait for the end itself with `run_until_parked`, `advance_clock` or a condition, instead of a fixed time.",
  },
  {
    name: "update_inside_own_update",
    tool: "dylint",
    tests: true,
    scope: "line",
    fix: "Use the `this` parameter and the inner `cx` that the `update` closure is given, instead of calling `update` or `read` on the same entity inside it.",
  },
];

export function ruleForCode(code) {
  if (typeof code !== "string") {
    return null;
  }
  const name = code.replace(/^clippy::/, "");
  return CODE_RULES.find((rule) => rule.name === name) ?? null;
}

function renderedFirstLine(rendered) {
  const first = (rendered ?? "").split("\n")[0] ?? "";
  return first.replace(/^warning/, "error").trim();
}

export function messageText(message) {
  const rendered = typeof message.rendered === "string" ? message.rendered : "";
  const first = renderedFirstLine(rendered);
  if (first.length > 0) {
    const prefix = /^(.: )?((?:\S+ )?)(warning|error)(:|$)/.exec(first);
    if (prefix !== null) {
      return first.slice(prefix[0].length).trim();
    }
    return first;
  }
  return typeof message.message === "string" ? message.message.trim() : "";
}

/** The `--force-warn` arguments for every rule of one tool, one argument per entry. */
export function forceWarnArguments(tool) {
  const arguments_ = [];
  for (const rule of CODE_RULES) {
    if (rule.tool !== tool) {
      continue;
    }
    arguments_.push(rule.tool === "clippy" ? `--force-warn=clippy::${rule.name}` : `--force-warn ${rule.name}`);
  }
  return arguments_;
}
