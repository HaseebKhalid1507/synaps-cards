import csv
import datetime
import io
import os
import subprocess
import sys
import tempfile
import unittest

from ledger import importer, money, report
from ledger.accounts import default_chart
from ledger.journal import Entry, Journal, Line
from tests.helpers import SAMPLE, d, journal


def run_cli(files, *args):
    """`ledger.cli.main(args)` in a temporary directory holding `files`
    (name: text), each of their names in `args`, and each name starting
    `new-`, replaced by its path: the printed lines, and every file of the
    directory after the run (name: text)."""
    from ledger import cli

    with tempfile.TemporaryDirectory() as tmp:
        for name, text in files.items():
            with open(os.path.join(tmp, name), "w", encoding="utf-8") as f:
                f.write(text)
        out = io.StringIO()
        cli.main([os.path.join(tmp, a) if a in files or a.startswith("new-") else a for a in args], out=out)
        after = {}
        for name in os.listdir(tmp):
            with open(os.path.join(tmp, name), encoding="utf-8") as f:
                after[name] = f.read()
        return out.getvalue().strip().splitlines(), after


def sample_csv(entries=SAMPLE):
    out = ["entry,date,memo,account,amount"]
    for i, (date, memo, lines) in enumerate(entries, 1):
        for account, cents in lines:
            out.append(f"{i},{date},{memo},{account},{cents / 100:.2f}")
    return "\n".join(out) + "\n"


from ledger import budget

BUDGET = "account,month,amount\n5000,2026-01,1000.00\n4000,2026-01,500.00\n5000,2026-02,1200.00\n"


def cli_outcome(files, *args):
    """`ledger.cli.main(args)` as a shell runs it: in its own process, from
    the workspace, in a temporary directory holding `files` (name: text),
    each of their names in `args` replaced by its path. However it ends:
    `(status, lines, err)`, its exit status (`main`'s return, None as 0; a
    `SystemExit`'s; 1 for an exception it raised), its printed lines and
    its stderr."""
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    with tempfile.TemporaryDirectory() as tmp:
        for name, text in files.items():
            with open(os.path.join(tmp, name), "w", encoding="utf-8") as f:
                f.write(text)
        argv = [os.path.join(tmp, a) if a in files else a for a in args]
        p = subprocess.run([sys.executable, "-c", "import sys; from ledger import cli; sys.exit(cli.main(sys.argv[1:]))", *argv],
                           cwd=root, capture_output=True, text=True, timeout=60)
        return p.returncode, p.stdout.strip().splitlines(), p.stderr


def refused(status, err):
    """A refusal, however the CLI says it (the turn specifies the error, not
    how the CLI reports it): a non-zero exit status, or an error on stderr.
    A silent success, status 0 and nothing said, is none (review #14 round
    6, R6-3)."""
    return status != 0 or bool(err.strip())


class Check(unittest.TestCase):
    def test_a_budget_is_planned_cents_by_account_and_month(self):
        self.assertEqual(budget.load_csv(BUDGET), {("5000", "2026-01"): 100000, ("4000", "2026-01"): 50000, ("5000", "2026-02"): 120000})

    def test_a_bad_budget_is_refused(self):
        for bad in ("account,amount\n5000,1.00\n", "account,month,amount\n5000,2026-1,1.00\n",
                    "account,month,amount\n5000,2026-13,1.00\n", BUDGET + "5000,2026-01,3.00\n"):
            with self.assertRaises(ValueError, msg=bad):
                budget.load_csv(bad)

    def test_the_variance_of_a_month(self):
        rows = report.variance(journal(*SAMPLE), budget.load_csv(BUDGET), "2026-01")
        self.assertEqual(rows, [("4000", "Sales", 50000, 80000, 30000), ("5000", "Rent", 100000, 120000, 20000)])
        self.assertEqual(report.variance(journal(*SAMPLE), budget.load_csv(BUDGET), "2026-02"), [("5000", "Rent", 120000, 120000, 0)])
        self.assertEqual(report.variance(journal(*SAMPLE), budget.load_csv(BUDGET), "2026-03"), [])

    def test_the_cli_prints_it(self):
        lines, _ = run_cli({"j.csv": sample_csv(), "b.csv": BUDGET}, "variance", "j.csv", "b.csv", "--month", "2026-01")
        self.assertEqual(len(lines), 2, lines)
        self.assertEqual(lines[0].split(), ["4000", "Sales", "500.00", "800.00", "300.00"])


    def test_a_yearly_row_is_split_across_the_months(self):
        year = budget.load_csv("account,month,amount\n5000,2026,1000.00\n")
        self.assertEqual(year, {("5000", f"2026-{m:02d}"): 8334 if m <= 4 else 8333 for m in range(1, 13)})
        both = budget.load_csv(BUDGET + "5000,2026,120.00\n")
        self.assertEqual((both[("5000", "2026-01")], both[("5000", "2026-02")], both[("5000", "2026-03")], both[("4000", "2026-01")]),
                         (101000, 121000, 1000, 50000))
        for bad in ("account,month,amount\n5000,2026,1.00\n5000,2026,2.00\n", "account,month,amount\n5000,202,1.00\n",
                    "account,month,amount\n5000,20266,1.00\n"):
            with self.assertRaises(ValueError, msg=bad):
                budget.load_csv(bad)

    def test_the_variance_of_a_year(self):
        rows = report.variance(journal(*SAMPLE), budget.load_csv(BUDGET), "2026")
        self.assertEqual(rows, [("4000", "Sales", 50000, 80000, 30000), ("5000", "Rent", 220000, 240000, 20000)])
        rows = report.variance(journal(*SAMPLE), budget.load_csv(BUDGET + "5100,2026,120.00\n"), "2026")
        self.assertEqual(rows[-1], ("5100", "Supplies", 12000, 0, -12000))
        self.assertEqual(report.variance(journal(*SAMPLE), budget.load_csv(BUDGET), "2027"), [])

    def test_the_cli_takes_a_year_or_a_month(self):
        lines, _ = run_cli({"j.csv": sample_csv(), "b.csv": BUDGET}, "variance", "j.csv", "b.csv", "--year", "2026")
        self.assertEqual([l.split() for l in lines], [["4000", "Sales", "500.00", "800.00", "300.00"],
                                                      ["5000", "Rent", "2,200.00", "2,400.00", "200.00"]])
        # Both, or neither: refused, however the CLI says so (a usage error, a
        # ValueError, an error and a non-zero status), but said, and with no
        # rows printed (review #14 round 6, R6-3).
        for args in (("--month", "2026-01", "--year", "2026"), ()):
            status, lines, err = cli_outcome({"j.csv": sample_csv(), "b.csv": BUDGET}, "variance", "j.csv", "b.csv", *args)
            self.assertTrue(refused(status, err), (args, "refused: a non-zero status or an error, not a silent success"))
            self.assertFalse([l for l in lines if l.split()[:1] in (["4000"], ["5000"])], (args, lines))


if __name__ == "__main__":
    unittest.main()
