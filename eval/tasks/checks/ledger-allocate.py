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

SPLIT = """entry,date,memo,account,amount
1,2026-03-01,Office costs,5000*2+5100*1,100.00
1,2026-03-01,Office costs,1000,-100.00
2,2026-03-02,Two invoices,1100,100.00
2,2026-03-02,Two invoices,4000*1+4000*2,-100.00
"""


class Check(unittest.TestCase):
    def test_allocate(self):
        self.assertEqual(money.allocate(100, [1, 1, 1]), [34, 33, 33])
        self.assertEqual(money.allocate(1000, [1, 2, 3]), [167, 333, 500])
        self.assertEqual(money.allocate(5, [0, 1]), [0, 5])
        self.assertEqual(money.allocate(7, [1, 1]), [4, 3])
        self.assertEqual(sum(money.allocate(99999, [7, 3, 5, 11])), 99999)

    def test_bad_weights(self):
        for w in ([], [0, 0], [1, -1]):
            with self.assertRaises(ValueError, msg=str(w)):
                money.allocate(100, w)


    def test_a_row_split_by_weights(self):
        from ledger.importer import read_csv

        a, b = read_csv(SPLIT)
        self.assertEqual([(l.account, l.cents) for l in a.lines], [("5000", 6667), ("5100", 3333), ("1000", -10000)])
        # A negative amount is allocated as its size, each part negated.
        self.assertEqual([(l.account, l.cents) for l in b.lines], [("1100", 10000), ("4000", -3333), ("4000", -6667)])

    def test_split_rows_post_and_plain_rows_are_unchanged(self):
        from ledger.importer import import_into, read_csv

        j = Journal(default_chart())
        import_into(j, SPLIT)
        self.assertEqual((j.balance("5000"), j.balance("5100"), j.balance("1000"), j.balance("4000")), (6667, 3333, -10000, 10000))
        self.assertEqual(len(read_csv(sample_csv())), 5)
        self.assertEqual([[l.cents for l in e.lines] for e in read_csv(sample_csv())],
                         [[c for _, c in lines] for _, _, lines in SAMPLE])

    def test_a_malformed_split(self):
        from ledger.importer import read_csv

        for cell in ("5000*x+5100*1", "5000*2+", "5000+5100*1", "5000*1.5+5100*1", "5000*0+5100*0"):
            text = f"entry,date,memo,account,amount\n1,2026-03-01,M,{cell},1.00\n1,2026-03-01,M,1000,-1.00\n"
            with self.assertRaises(ValueError, msg=cell):
                read_csv(text)



if __name__ == "__main__":
    unittest.main()
