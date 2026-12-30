/** What may not appear in new code outside tests, because it can close the app. */
export const PANIC_RULES = [
  "unwrap_used",
  "get_unwrap",
  "string_slice",
  "indexing_slicing",
  "panic",
  "todo",
  "unimplemented",
  "unchecked_time_subtraction",
  "disguised_indexing",
];
