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

SEMI = """entry;date;memo;account;amount
1;2026-01-05;Rent, January;5000;1.200,50
1;2026-01-05;Rent, January;1000;-1.200,50
"""


GERMAN = """Buchung;Datum;Text;Konto;Betrag
1;05.01.2026;Büromaterial, Januar;5100;1.200,50
1;05.01.2026;Büromaterial, Januar;1000;-1.200,50
"""


class Check(unittest.TestCase):
    def test_semicolons_and_decimal_commas(self):
        from ledger.importer import read_csv

        (e,) = read_csv(SEMI)
        self.assertEqual(e.memo, "Rent, January")
        self.assertEqual([line.cents for line in e.lines], [120050, -120050])

    def test_commas_still_work(self):
        from ledger.importer import read_csv

        self.assertEqual(len(read_csv(sample_csv())), 5)


    def test_the_german_export(self):
        from ledger.importer import read_csv

        (e,) = read_csv(GERMAN)
        self.assertEqual((e.date, e.memo), (datetime.date(2026, 1, 5), "Büromaterial, Januar"))
        self.assertEqual([(line.account, line.cents) for line in e.lines], [("5100", 120050), ("1000", -120050)])
        # The English header with German dates, and ISO dates, in a `;` file.
        (e,) = read_csv(SEMI.replace("2026-01-05", "05.01.2026"))
        self.assertEqual(e.date, datetime.date(2026, 1, 5))
        (e,) = read_csv(GERMAN.replace("05.01.2026", "2026-01-05"))
        self.assertEqual(e.date, datetime.date(2026, 1, 5))

    def test_the_cli_reads_the_banks_encoding(self):
        from ledger import cli

        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "bank.csv")
            with open(path, "w", encoding="cp1252") as f:
                f.write(GERMAN)
            out = io.StringIO()
            cli.main(["statement", "5100", path, "--encoding", "cp1252"], out=out)
            self.assertEqual(out.getvalue().strip(), "2026-01-05  Büromaterial, Januar  1,200.50  1,200.50")
            out = io.StringIO()
            cli.main(["balance", path, "--encoding", "cp1252"], out=out)
            self.assertIn("5100  Supplies  1,200.50", out.getvalue().splitlines())
            utf8 = os.path.join(tmp, "utf8.csv")
            with open(utf8, "w", encoding="utf-8") as f:
                f.write(sample_csv())
            out = io.StringIO()
            cli.main(["balance", utf8], out=out)
            self.assertIn("1000  Cash  3,400.00", out.getvalue().splitlines())


if __name__ == "__main__":
    unittest.main()
