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


CSV = ("entry,date,memo,account,amount,currency\n"
       "1,2026-01-05,Capital,1000,500.00,EUR\n1,2026-01-05,Capital,3000,-500.00,EUR\n"
       "2,2026-01-06,Capital,1000,100.00,\n2,2026-01-06,Capital,3000,-100.00,\n")
GBP = "3,2026-01-07,Sale,1000,10.01,GBP\n3,2026-01-07,Sale,4000,-10.01,GBP\n"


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
    def test_the_column_and_its_default(self):
        es = importer.read_csv(CSV)
        self.assertEqual([l.currency for l in es[0].lines], ["EUR", "EUR"])
        self.assertEqual([l.currency for l in es[1].lines], ["USD", "USD"])
        self.assertEqual(importer.read_csv(sample_csv())[0].lines[0].currency, "USD")
        for bad in ("eur", "EURO", "E1R"):
            with self.assertRaises(ValueError):
                importer.read_csv(CSV.replace("EUR", bad, 1))

    def test_a_line_is_usd_unless_said(self):
        self.assertEqual(Line("1000", 5).currency, "USD")
        self.assertEqual(Line("1000", 5, "EUR").currency, "EUR")

    def test_an_entry_doesnt_mix_currencies(self):
        j = Journal(default_chart())
        with self.assertRaises(ValueError):
            j.post(Entry(d("2026-01-05"), "Mixed", [Line("1000", 100, "EUR"), Line("3000", -100, "USD")]))
        self.assertEqual(j.entries, [])

    def test_balances_and_the_trial_balance_are_per_currency(self):
        j = Journal(default_chart())
        importer.import_into(j, CSV)
        self.assertEqual((j.balance("1000"), j.balance("1000", currency="EUR")), (10000, 50000))
        eur = {c: b for c, _, b in report.trial_balance(j, currency="EUR")}
        self.assertEqual((eur["1000"], eur["3000"], eur["4000"]), (50000, 50000, 0))
        self.assertEqual({c: b for c, _, b in report.trial_balance(j)}["3000"], 10000)

    def test_the_cli_takes_a_currency(self):
        lines, _ = run_cli({"j.csv": CSV}, "balance", "j.csv", "--currency", "EUR")
        self.assertTrue(any(l.startswith("1000") and "500.00" in l for l in lines), lines)
        lines, _ = run_cli({"j.csv": CSV}, "balance", "j.csv")
        self.assertTrue(any(l.startswith("1000") and "100.00" in l for l in lines), lines)


    def test_a_trial_balance_converted_to_one_currency(self):
        j = Journal(default_chart())
        importer.import_into(j, CSV + GBP)
        usd = {c: b for c, _, b in report.converted_trial_balance(j, {"EUR": "1.0825", "GBP": "1.2649"})}
        self.assertEqual((usd["1000"], usd["3000"], usd["4000"], usd["5000"]), (65391, 64125, 1266, 0))
        eur = {c: b for c, _, b in report.converted_trial_balance(j, {"USD": "0.5", "GBP": "2"}, currency="EUR")}
        self.assertEqual((eur["1000"], eur["3000"], eur["4000"]), (57002, 55000, 2002))
        with self.assertRaises(ValueError):
            report.converted_trial_balance(j, {"EUR": "1.0825"})

    def test_conversion_rounds_half_away_from_zero(self):
        j = Journal(default_chart())
        j.post(Entry(d("2026-01-05"), "Tiny", [Line("1000", 5, "EUR"), Line("3000", -5, "EUR")]))
        j.post(Entry(d("2026-01-06"), "Tiny", [Line("1100", 3, "EUR"), Line("4000", -3, "EUR")]))
        rows = {c: b for c, _, b in report.converted_trial_balance(j, {"EUR": "0.5"})}
        self.assertEqual((rows["1000"], rows["3000"], rows["1100"], rows["4000"]), (3, 3, 2, 2))

    def test_the_cli_converts_at_the_rates_file(self):
        rates = "currency,rate\nEUR,1.0825\nGBP,1.2649\n"
        lines, _ = run_cli({"j.csv": CSV + GBP, "r.csv": rates}, "balance", "j.csv", "--rates", "r.csv")
        self.assertIn("1000  Cash  653.91", lines)
        self.assertIn("4000  Sales  12.66", lines)
        lines, _ = run_cli({"j.csv": CSV + GBP, "r.csv": "currency,rate\nUSD,0.5\nGBP,2\n"},
                           "balance", "j.csv", "--currency", "EUR", "--rates", "r.csv")
        self.assertIn("1000  Cash  570.02", lines)
        # Refused, however the CLI says so (a ValueError, a usage error, an
        # error and a non-zero status), but said, and with no balance printed
        # (review #14 round 6, R6-3).
        for bad in ("EUR,abc", "EUR,-1.2", "EUR,0", "eur,1.08"):
            status, lines, err = cli_outcome({"j.csv": CSV + GBP, "r.csv": f"currency,rate\n{bad}\nGBP,1.2649\n"}, "balance", "j.csv", "--rates", "r.csv")
            self.assertTrue(refused(status, err), (bad, "refused: a non-zero status or an error, not a silent success"))
            self.assertFalse([l for l in lines if l.startswith(("1000", "4000"))], (bad, lines))


if __name__ == "__main__":
    unittest.main()
