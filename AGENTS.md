# Hefty Search implementation rules

- Use the assigned Treehouse lease; never edit the primary checkout or commit to main.
- Keep plans, RFCs, acceptance criteria, and review reports in docs/.
- Use Space Bunny for subagents, including separate fresh-context reviewers, per the user's latest model instruction.
- Same-model review is independent-context review, not cross-model acceptance.
- Use codebase-memory for indexed code discovery; use bounded config/literal inspection when the graph is insufficient.
- Process large output with context-mode and front shell commands with rtk.
- Do not copy proprietary source, models, keys, or application assets into the implementation.
- Never bypass or patch the reference application's licensing.
- Never inspect or index personal files without explicit user selection.
- Tests must exercise real indexing and search; mocks alone do not demonstrate semantic search.
- Windows portability is required, but Windows runtime validation is deferred by the user.
- Never claim pixel parity for states without a visually inspected reference.
- Store large downloaded models, reference captures, and build output in ignored project-relative directories.
- Every full sentence in long Markdown files belongs on its own line.
- No em dashes, agent co-author trailers, or hand-edited generated files.
