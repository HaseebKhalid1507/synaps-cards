# Evidence

What B5a's method was checked by, kept with it:
- `mutations.md`: the mutation pass (`eval/mutate.py`), each rule of the method broken once, every mutation caught by a named test, after a clean baseline;
- `dry-run.md`: the dry run's report, the harness end to end on the scripted model (never data), with what reached the agent;
- `pilot.md`: the depth pilots' results (`--pilot`), before the set is frozen: the screen that found 13 tasks short, and the one on the revised set.
- `headroom-pacing.md`: why the full run at `dc3154a` stopped (the usage endpoint's rate limit, through the broker) and how often the headroom guard reads it since round 14 (infrastructure, not the method).

Each names the commit it ran at. Re-run them with the commands in `eval/README.md`.
