import datetime
import io
import os
import subprocess
import sys
import tempfile
import unittest

from ledger import money, report
from ledger.accounts import default_chart
from ledger.journal import Entry, Journal, Line
from tests.helpers import SAMPLE, d, journal


def sample_csv():
    out = ["entry,date,memo,account,amount"]
    for i, (date, memo, lines) in enumerate(SAMPLE, 1):
        for account, cents in lines:
            out.append(f"{i},{date},{memo},{account},{cents / 100:.2f}")
    return "\n".join(out) + "\n"


def cli_process(*args):
    """`ledger.cli.main(args)` as a shell runs it, in its own process, from
    the workspace: its exit status (`main`'s return, None as 0; a
    `SystemExit`'s; 1 for an exception it raised), its printed lines and its
    stderr, whichever way the code reaches stderr (review #14 round 6,
    R6-3: the status kept)."""
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    p = subprocess.run([sys.executable, "-c", "import sys; from ledger import cli; sys.exit(cli.main(sys.argv[1:]))", *args],
                       cwd=root, capture_output=True, text=True, timeout=60)
    return p.returncode, p.stdout.splitlines(), p.stderr


def run_cli(*args):
    from ledger import cli

    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, "journal.csv")
        with open(path, "w", encoding="utf-8") as f:
            f.write(sample_csv())
        out = io.StringIO()
        cli.main([a if a != "FILE" else path for a in args], out=out)
        return out.getvalue().strip().splitlines()

class Check(unittest.TestCase):
    def test_a_second_import_skips_everything(self):
        from ledger.importer import import_into

        j = Journal(default_chart())
        self.assertEqual(import_into(j, sample_csv()), (5, 0))
        self.assertEqual(import_into(j, sample_csv()), (0, 5))
        self.assertEqual(len(j.entries), 5)

    def test_a_changed_entry_is_new(self):
        from ledger.importer import import_into

        j = Journal(default_chart())
        import_into(j, sample_csv())
        changed = sample_csv().replace("Invoice 17 paid", "Invoice 17 paid late")
        self.assertEqual(import_into(j, changed), (1, 4))


    def test_memos_differing_only_in_case_and_spacing_are_the_same(self):
        from ledger.importer import import_into

        j = Journal(default_chart())
        import_into(j, sample_csv())
        reworded = sample_csv().replace("Rent for January", "RENT  for january ").replace("Invoice 17 paid", " invoice 17 PAID")
        self.assertEqual(import_into(j, reworded), (0, 5))
        self.assertEqual([e.memo for e in j.entries][1], "Rent for January")
        self.assertEqual(import_into(j, sample_csv().replace("Rent for January", "Rent for Jan")), (1, 4))

    def test_the_cli_reads_overlapping_files(self):
        first, rest = sample_csv().split("\n", 1)
        rows = rest.strip().split("\n")
        march = "\n".join([first] + [r.replace("Rent for February", "rent for  FEBRUARY") for r in rows[4:]]
                          + ["9,2026-03-02,Rent for March,5000,1200.00", "9,2026-03-02,Rent for March,1000,-1200.00"]) + "\n"
        with tempfile.TemporaryDirectory() as tmp:
            paths = []
            for name, text in (("jan.csv", sample_csv()), ("mar.csv", march)):
                paths.append(os.path.join(tmp, name))
                with open(paths[-1], "w", encoding="utf-8") as f:
                    f.write(text)
            status, out, err = cli_process("balance", *paths)
            self.assertEqual(status, 0, err)
            self.assertIn("1000  Cash  2,200.00", out)
            self.assertIn("5000  Rent  3,600.00", out)
            self.assertEqual(err.strip(), "skipped 3 duplicate entries")
            status, out, err = cli_process("statement", "5000", *paths)
            self.assertEqual(status, 0, err)
            self.assertEqual([l.split("  ")[0] for l in out if l.strip()], ["2026-01-06", "2026-02-03", "2026-03-02"])
            self.assertEqual(err.strip(), "skipped 3 duplicate entries")
            status, out, err = cli_process("balance", paths[0])
            self.assertEqual(status, 0, err)
            self.assertIn("1000  Cash  3,400.00", out)
            self.assertEqual(err, "")


if __name__ == "__main__":
    unittest.main()
