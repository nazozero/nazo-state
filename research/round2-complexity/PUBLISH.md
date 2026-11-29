# Publishing a checkpoint in this environment

Normal HTTPS `git push` failed because the shell has no GitHub credentials. The authorized GitHub connector can publish the same Git objects. The initial local-only commit `3042a70` was replaced by the published content-equivalent checkpoint `60354bba7d865a87e31991e581ca2ae306f295d5`.

For each completed step:

1. Read the current branch head; collect only this checkpoint's intended UTF-8 files and the current base tree. Do not include another internal task's unfinished file.
2. Use GitHub `create_tree` with that base tree and explicit file contents; use `create_commit` with the current remote parent.
3. Use `update_ref` for this research branch with `expected_sha` equal to that parent. Never force an unexpected ref change.
4. Fetch this exact branch and align the local research branch/index with the published commit while preserving working files. A mixed reset of this owned research checkout is used only after the new published tree is verified; do not reset unrelated work.
5. Update Issue #19 with the actual published SHA, findings, failures and the next exact action. Inspect returned success; an attempted write is not a published checkpoint.

This is a transport workaround, not an approval bypass. All repository changes were explicitly authorized by the research mandate. Production source and main remain untouched.
