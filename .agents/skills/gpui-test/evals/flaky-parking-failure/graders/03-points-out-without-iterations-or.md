---
type: llm
focus: last_message
weight: 1
---

The answer points out that a test without `iterations` or `seeds` always runs with the same seed, so that a failure once in fifty runs can come from something the seed does not control, such as real threads or real I/O.
