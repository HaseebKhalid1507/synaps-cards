import csv
import datetime
import io
import json
import os
import tempfile
import unittest

from shelf import store
from shelf.models import Book, Member
from tests.helpers import d, library

B1, B2, B3, B4 = "9780140449136", "9780306406157", "9781861972712", "9780262033848"


def titles(found):
    return [b.title for b in found]


def run_cli(lib, *args):
    from shelf import cli

    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, "library.json")
        store.save(path, lib)
        out = io.StringIO()
        cli.main([a if a != "FILE" else path for a in args], out=out)
        return out.getvalue().strip().splitlines()

class Check(unittest.TestCase):
    def fine(self, back):
        lib = library()
        lib.lend(B1, "m1", d("2026-03-01"))  # due 2026-03-22
        return lib.give_back(B1, d(back))

    def test_grace(self):
        self.assertEqual(self.fine("2026-03-22"), 0)
        self.assertEqual(self.fine("2026-03-23"), 0)
        self.assertEqual(self.fine("2026-03-24"), 0)

    def test_after_the_grace(self):
        self.assertEqual(self.fine("2026-03-25"), 25)
        self.assertEqual(self.fine("2026-04-01"), 200)

    def test_the_cap(self):
        self.assertEqual(self.fine("2026-07-01"), 1000)


    def child(self, back):
        lib = library()
        lib.members["m3"] = Member("m3", "Kim", child=True)
        lib.lend(B1, "m3", d("2026-03-01"))  # due 2026-03-22
        return lib.give_back(B1, d(back))

    def test_a_childs_fine_is_half_rounded_down_and_capped(self):
        self.assertEqual(Member("m9", "Lee").child, False)
        self.assertEqual([self.child(x) for x in ("2026-03-24", "2026-03-25", "2026-03-27", "2026-04-01", "2026-04-23", "2026-07-01")],
                         [0, 12, 37, 100, 250, 250])
        self.assertEqual(self.fine("2026-03-27"), 75)
        from shelf import loans

        loan = loans.Loan(B1, "m1", d("2026-03-01"), d("2026-03-22"))
        self.assertEqual((loans.fine(loan, d("2026-04-01")), loans.fine(loan, d("2026-04-01"), child=True)), (200, 100))

    def test_the_store_keeps_the_flag_and_old_files_load(self):
        lib = library()
        lib.members["m3"] = Member("m3", "Kim", child=True)
        flags = {m.id: m.child for m in lib.members.values()}
        self.assertEqual((flags["m1"], flags["m2"], flags["m3"]), (False, False, True))
        back = store.load_data(json.loads(json.dumps(store.dump(lib))))
        self.assertEqual({m.id: m.child for m in back.members.values()}, flags)
        old = json.loads(json.dumps(store.dump(lib)))
        for m in old["members"]:
            m.pop("child", None)
        self.assertEqual({m.id: m.child for m in store.load_data(old).members.values()}, dict.fromkeys(flags, False))

    def test_the_cli_shows_what_a_loan_would_cost_today(self):
        lib = library()
        lib.members["m3"] = Member("m3", "Kim", child=True)
        lib.lend(B1, "m1", d("2026-03-01"))
        lib.lend(B2, "m3", d("2026-03-01"))
        lib.lend(B3, "m1", d("2026-03-20"))
        self.assertEqual(run_cli(lib, "loans", "FILE", "--today", "2026-03-27"),
                         [f"{B1}  m1  due 2026-03-22  fine 0.75", f"{B2}  m3  due 2026-03-22  fine 0.37", f"{B3}  m1  due 2026-04-10"])
        self.assertEqual(run_cli(lib, "loans", "FILE"),
                         [f"{B1}  m1  due 2026-03-22", f"{B2}  m3  due 2026-03-22", f"{B3}  m1  due 2026-04-10"])


if __name__ == "__main__":
    unittest.main()
