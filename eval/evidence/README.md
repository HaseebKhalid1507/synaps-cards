# Evidence

What B5a's method was checked by, kept with it:
- `mutations.md`: the mutation pass (`eval/mutate.py`), each rule of the method broken once, every mutation caught by a named test, after a clean baseline;
- `dry-run.md`: the dry run's report, the harness end to end on the scripted model (never data), with what reached the agent;
- `pilot.md`: the depth pilot's results (`--pilot`), before the set is frozen. Any task it leads to replace is published with the freeze.

Each names the commit it ran at. Re-run them with the commands in `eval/README.md`.
