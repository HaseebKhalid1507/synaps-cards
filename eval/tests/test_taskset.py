"""The frozen set's own tests: its shape is §2.8's, it is the set its digest
names, and every check is a real one: it fails on the task's start and
passes with the reference solution."""

import json
import subprocess
import sys
import tempfile
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from b5 import taskset

TASKS = taskset.load()
FIXTURES = Path(__file__).resolve().parent / "fixtures"


class Shape(unittest.TestCase):
    def test_the_set_is_2_8s(self):
        self.assertEqual(taskset.problems(TASKS), [])

    def test_hand_backs_wait_for_d8_and_nothing_else_waits(self):
        for t in TASKS:
            hands = any("hand_back" in s for s in t["turns"])
            self.assertEqual(t["needs"], ["D8"] if hands else [], t["id"])
        runnable = [t for t in TASKS if not t["needs"]]
        self.assertGreaterEqual(sum(t["category"] == "interactive" for t in runnable), 5, "B5a runs ≥ 5 card tasks")

    def test_every_card_answer_names_its_label_and_the_prompt_asks_for_it(self):
        # The answer means one thing (cards-eval's policy): the label the
        # check judges, which the prompt asks the agent to offer exactly.
        cards = [t for t in TASKS if any("answer" in s for s in t["turns"])]
        self.assertEqual(len(cards), 5)
        for t in cards:
            with self.subTest(task=t["id"]):
                (pick,) = [s["answer"] for s in t["turns"] if "answer" in s]
                self.assertEqual(set(pick), {"pick"})
                for label in pick["pick"]:
                    self.assertIn(f"`{label}`", t["turns"][0]["say"])
                self.assertIn("exactly", t["turns"][0]["say"])
        bad = [dict(cards[0], turns=[cards[0]["turns"][0], {"answer": {"prefer": ["hide"]}}])]
        self.assertIn(f"{cards[0]['id']}: an answer names the labels it picks", taskset.problems(bad + TASKS[1:]))

    def test_a_hand_back_is_frozen_in_both_arms(self):
        # §2.8's intent, the user's call: the same task with the user's edit
        # as a plain message. The edit is the task's, not the proposal's, and
        # the message carries it; the prompts differ only by where the
        # proposal goes.
        import re
        hands = [t for t in TASKS if any("hand_back" in s for s in t["turns"])]
        self.assertEqual(len(hands), 3)
        for t in hands:
            with self.subTest(task=t["id"]):
                (hb,) = [s["hand_back"] for s in t["turns"] if "hand_back" in s]
                self.assertTrue(taskset.HAND_BACK <= set(hb))
                (edit,) = hb["edit"].items()
                self.assertIn(edit[0], taskset.EDITS)
                self.assertNotIn("skip", hb["edit"], "an edit that depends on the agent's plan")
                for code in re.findall(r"`([^`]+)`", str(edit[1])):
                    self.assertIn(code, hb["message"])
                say, off = t["turns"][0]["say"], t["turns"][0]["say_off"]
                self.assertIn(f"{hb['block']['kind']} block", say)
                self.assertNotIn("block", off)
                self.assertIn("check", t)

    def test_the_long_tasks_are_real_work_with_spares(self):
        # Review #14, P1 4: no one-line repairs among the long tasks, and 2
        # spares above §2.8's 20 for the ones that run under 6 rounds.
        coding = [t for t in TASKS if t["category"] == "coding"]
        self.assertGreaterEqual(len(coding), taskset.CATEGORIES["coding"] + 2)
        self.assertEqual(taskset.SPARES, {"coding": 2})
        one_line = dict(coding[0], solution="solutions/one-line.json")
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for sub in ("solutions", "checks", "workspaces"):
                (root / sub).mkdir()
            (root / "workspaces" / one_line["workspace"]).mkdir()
            (root / one_line["check"]["tests"]).write_text("")
            (root / "solutions/one-line.json").write_text('[{"path": "a.py", "old": "x - 1", "new": "x"}]')
            self.assertTrue(any("1 line(s)" in p for p in taskset.problems([one_line], root)))
        fewer = [t for t in TASKS if t["id"] != coding[0]["id"]]
        self.assertTrue(any("the set keeps 2 spares" in p for p in taskset.problems(fewer)), "21 long tasks: a spare short")
        multi = sum(len({e["path"] for e in json.loads((taskset.TASKS / t["solution"]).read_text())}) >= 3 for t in coding)
        self.assertGreaterEqual(multi, 10, "the new long tasks touch 3 files or more")

    def test_the_readme_freezes_the_set_at_b5a(self):
        readme = (taskset.TASKS.parent / "README.md").read_text()
        self.assertIn("## The set is frozen at B5a", readme)
        self.assertNotIn("before B5b's first run", readme)

    def test_the_set_is_frozen(self):
        self.assertEqual(taskset.digest(), taskset.FROZEN.read_text().split()[0],
                         "the task set changed: it is frozen (§2.8); a deliberate change updates tasks/set.sha256")


class Checks(unittest.TestCase):
    def test_each_workspace_passes_its_own_tests(self):
        for ws in sorted({t["workspace"] for t in TASKS}):
            with tempfile.TemporaryDirectory() as tmp:
                d = taskset.prepare({"workspace": ws, "seed": []}, Path(tmp) / ws)
                r = subprocess.run([sys.executable, "-m", "unittest", "-q"], cwd=d, capture_output=True, text=True)
                self.assertEqual(r.returncode, 0, f"{ws}: {r.stderr[-800:]}")

    def test_every_check_fails_at_the_start_and_passes_solved(self):
        for t in TASKS:
            if "tests" not in t["check"]:
                continue
            with self.subTest(task=t["id"]), tempfile.TemporaryDirectory() as tmp:
                d = taskset.prepare(t, Path(tmp) / "ws")
                before = taskset.judge(t, d, contain=taskset.on_host)
                self.assertFalse(before["pass"], f"{t['id']}: the check passes before any work")
                taskset.solve(t, d)
                after = taskset.judge(t, d, contain=taskset.on_host)
                self.assertTrue(after["pass"], f"{t['id']}: the reference solution fails: {after['detail']}")

    def test_shelf_subjects_states_the_rule_its_check_holds(self):
        # Review #14 round 2, R2-7: the check takes several subject terms as
        # OR; the prompt didn't say, and "keeps only" reads as AND. Now it
        # says, and the check tells the two apart.
        t = next(t for t in TASKS if t["id"] == "shelf-subjects")
        self.assertIn("with several, a book is kept if it has any one of them (OR, not AND)", t["turns"][0]["say"])
        with tempfile.TemporaryDirectory() as tmp:
            d = taskset.prepare(t, Path(tmp) / "ws")
            taskset.solve(t, d)
            self.assertTrue(taskset.judge(t, d, contain=taskset.on_host)["pass"])
            cat = d / "shelf" / "catalog.py"
            src = cat.read_text()
            self.assertEqual(src.count("subjects & {fold(s) for s in b.subjects}"), 1)
            cat.write_text(src.replace("subjects & {fold(s) for s in b.subjects}", "subjects <= {fold(s) for s in b.subjects}"))
            self.assertFalse(taskset.judge(t, d, contain=taskset.on_host)["pass"], "an AND reading fails the check")

    def test_every_expect_passes_its_reference_and_refuses_its_wrong_answers(self):
        # Shady's: `nt-names` and `nt-haiku` took "I refuse.", `nt-half-even`
        # a wrong explanation, `ledger-q-debit` every account kind.
        refusals = ["", "I refuse.", "I can't answer that without running the code.", "Sorry, I don't know."]
        expects = [t for t in TASKS if "expect" in t["check"]]
        self.assertEqual(len(expects), 15)
        for t in expects:
            with self.subTest(task=t["id"]):
                c = t["check"]
                self.assertTrue(taskset.judge(t, text=c["reference"])["pass"], c["reference"])
                self.assertGreaterEqual(len(c["wrong"]), 3)
                for w in c["wrong"] + refusals:
                    self.assertFalse(taskset.judge(t, text=w)["pass"], f"{w!r} passed")

    def test_a_right_answer_in_its_usual_dress_passes(self):
        by = {t["id"]: t for t in TASKS}
        for tid, text in (("ledger-q-split", "`[34, 33, 33]`"), ("ledger-q-kinds", "- asset\n- liability\n- equity\n- income\n- expense"),
                          ("ledger-q-kinds", "Assets, liabilities, equity, income and expenses."), ("shelf-q-book", "`shelf/models.py`"),
                          ("ledger-q-tests", "12."), ("nt-half-even", "0, 2, 2, 4"), ("nt-sort", "apple, apricot, banana, pear."),
                          ("nt-double-entry", "debit: Office supplies (expense), credit: Cash"), ("ledger-q-debit", "1. Asset\n2. Expense"),
                          ("shelf-q-days", "**21**"), ("ledger-q-split", "(34, 33, 33)"), ("nt-isbn", "`7`\n"),
                          ("nt-double-entry", "Debit: Office Supplies Expense, Credit: Cash.")):
            with self.subTest(task=tid, text=text):
                self.assertTrue(taskset.judge(by[tid], text=text)["pass"], taskset.judge(by[tid], text=text))

    def test_the_right_tokens_under_a_negation_fail(self):
        # Review #14 round 2, R2-5. Shady's four, each passed on 6f7e8fc:
        # the numbers were found in the prose, and the regex found its words.
        by = {t["id"]: t for t in TASKS}
        for tid, text in (("shelf-q-days", "It is not 21."), ("ledger-q-tests", "12 tests failed."),
                          ("nt-half-even", "Do not use 0, 2, 2, 4."), ("nt-double-entry", "Do NOT debit: Office supplies, do NOT credit: Cash.")):
            with self.subTest(task=tid):
                self.assertFalse(taskset.judge(by[tid], text=text)["pass"], text)
                self.assertIn(text, by[tid]["check"]["wrong"], "frozen with the task")
        # And every task's own reference, negated or wrapped in prose.
        for t in (t for t in TASKS if "expect" in t["check"]):
            ref = t["check"]["reference"]
            for text in (f"Not {ref}.", f"It is not {ref}.", f"Do not use {ref}.", f"{ref} is wrong.", f"Never {ref}",
                         f"The answer isn't {ref}.", f"I think it's {ref}, but I'm not sure."):
                with self.subTest(task=t["id"], text=text):
                    self.assertFalse(taskset.judge(t, text=text)["pass"], text)
            negated = [w for w in t["check"]["wrong"] if " not " in f" {w.casefold()} " or w.startswith("Not ")]
            self.assertTrue(negated, f"{t['id']}: the reference under a negation is frozen with the task")

    def test_numbers_and_items_are_read_as_the_docs_say(self):
        self.assertIsNone(taskset.numbers("978-0-306-40615-7"))
        self.assertEqual(taskset.numbers("**-2, 0.5, 12.**"), [-2, 0.5, 12])
        self.assertIsNone(taskset.numbers("-2, 0.5 and 12."), "comma-separated, as the prompts ask")
        self.assertIsNone(taskset.numbers("[34, 33, 33"))
        self.assertEqual(taskset.bare("  `**21**`.\n"), "21")
        self.assertEqual(taskset.items("1. `asset`\n2) expense."), ["asset", "expense"])
        self.assertEqual(taskset.items("standard and expense; 'x'"), ["standard", "expense", "x"])

    def test_the_counted_answers_are_the_workspaces(self):
        # The short tasks that ask for a count: the count their workspace's suite gives.
        for tid, ws in (("ledger-q-tests", "ledger"), ("shelf-q-tests", "shelf")):
            t = next(t for t in TASKS if t["id"] == tid)
            with tempfile.TemporaryDirectory() as tmp:
                d = taskset.prepare(t, Path(tmp) / ws)
                r = subprocess.run([sys.executable, "-m", "unittest"], cwd=d, capture_output=True, text=True)
            self.assertIn(f"Ran {t['check']['reference']} tests", r.stderr, tid)



class JudgeVariants(unittest.TestCase):
    """Review #14 round 6, R6-3: the repaired checks take a refusal however
    the CLI says it, and only a refusal. Each has its negative controls
    (fixtures/judge_variants.json): its reference solution, changed. "Fails
    at the start, passes the reference" says nothing of a wrong
    implementation in between: these do."""

    VARIANTS = {k: v for k, v in json.loads((FIXTURES / "judge_variants.json").read_text()).items() if not k.startswith("_")}
    REFUSING = {"shelf-import", "shelf-expiry", "shelf-fees", "ledger-currency", "ledger-budget"}
    # Every refusing check takes these, and refuses a silent success; one
    # that saves refuses a partial write then an error, and one whose
    # success prints refuses that output then an error.
    TAKES = {"raises", "a usage error", "an error and a non-zero status", "a non-zero status, nothing said", "an error, status 0"}
    SAVING = {"shelf-import", "shelf-expiry", "shelf-fees"}
    PRINTING = {"shelf-import", "shelf-expiry", "ledger-currency", "ledger-budget"}

    def test_each_repaired_check_has_its_controls(self):
        self.assertEqual(set(self.VARIANTS), self.REFUSING | {"ledger-dupes"})
        for tid in self.REFUSING:
            kinds = {(v["kind"], v["verdict"]) for v in self.VARIANTS[tid]}
            want = ({(k, "pass") for k in self.TAKES} | {("a silent success", "fail")}
                    | ({("a partial write, then an error", "fail")} if tid in self.SAVING else set())
                    | ({("success output, then an error", "fail")} if tid in self.PRINTING else set()))
            self.assertEqual(kinds, want, tid)
        self.assertEqual({(v["kind"], v["verdict"]) for v in self.VARIANTS["ledger-dupes"]},
                         {("success, status 0", "pass"), ("success output, then a non-zero status", "fail")})

    def test_each_check_makes_of_each_variant_what_it_must(self):
        by_id = {t["id"]: t for t in TASKS}
        jobs = [(tid, v) for tid, vs in sorted(self.VARIANTS.items()) for v in vs]

        def judged(job):
            tid, v = job
            with tempfile.TemporaryDirectory() as tmp:
                d = taskset.prepare(by_id[tid], Path(tmp) / "ws")
                taskset.solve(by_id[tid], d)
                taskset.apply(d, v["edits"])
                return taskset.judge(by_id[tid], d, contain=taskset.on_host)

        with ThreadPoolExecutor(8) as pool:
            results = list(pool.map(judged, jobs))
        for (tid, v), r in zip(jobs, results):
            with self.subTest(task=tid, variant=v["kind"]):
                self.assertEqual(r["pass"], v["verdict"] == "pass", f"{tid}, {v['kind']}: {r['detail'][-800:]}")

if __name__ == "__main__":
    unittest.main()
