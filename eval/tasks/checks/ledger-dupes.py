import contextlib
import datetime
import io
import os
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
        from ledger import cli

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
            out, err = io.StringIO(), io.StringIO()
            with contextlib.redirect_stderr(err):
                cli.main(["balance", *paths], out=out)
            self.assertIn("1000  Cash  2,200.00", out.getvalue().splitlines())
            self.assertIn("5000  Rent  3,600.00", out.getvalue().splitlines())
            self.assertEqual(err.getvalue().strip(), "skipped 3 duplicate entries")
            out, err = io.StringIO(), io.StringIO()
            with contextlib.redirect_stderr(err):
                cli.main(["statement", "5000", *paths], out=out)
            self.assertEqual([l.split("  ")[0] for l in out.getvalue().strip().splitlines()], ["2026-01-06", "2026-02-03", "2026-03-02"])
            self.assertEqual(err.getvalue().strip(), "skipped 3 duplicate entries")
            out, err = io.StringIO(), io.StringIO()
            with contextlib.redirect_stderr(err):
                cli.main(["balance", paths[0]], out=out)
            self.assertIn("1000  Cash  3,400.00", out.getvalue().splitlines())
            self.assertEqual(err.getvalue(), "")


if __name__ == "__main__":
    unittest.main()
