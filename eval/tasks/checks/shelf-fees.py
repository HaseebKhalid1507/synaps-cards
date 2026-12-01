import datetime
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest

from shelf import store
from shelf.loans import LOAN_DAYS, Loan, Loans, fine
from shelf.models import Book, Member
from tests.helpers import d, library

B1, B2, B3, B4 = "9780140449136", "9780306406157", "9781861972712", "9780262033848"


def run_cli(lib, *args, files=None):
    """`shelf.cli.main(args)` on `lib` saved as FILE in a temporary
    directory (with `files`, name: text, beside it; each of their names in
    `args` replaced by its path): the printed lines, and the library file
    loaded again after the run."""
    from shelf import cli

    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, "library.json")
        store.save(path, lib)
        for name, text in (files or {}).items():
            with open(os.path.join(tmp, name), "w", encoding="utf-8") as f:
                f.write(text)
        out = io.StringIO()
        cli.main([path if a == "FILE" else os.path.join(tmp, a) if a in (files or {}) else a for a in args], out=out)
        return out.getvalue().strip().splitlines(), store.load(path)


from shelf import loans as loans_mod


def late(lib, isbn, member, days):
    """Lend `isbn` to `member` and return it `days` days late: the fine."""
    loan = lib.lend(isbn, member, d("2026-03-01"))
    return lib.give_back(isbn, loan.due + datetime.timedelta(days=days))


def cli_outcome(lib, *args, files=None):
    """`shelf.cli.main(args)` as a shell runs it: in its own process, from
    the workspace, on `lib` saved as FILE in a temporary directory (with
    `files`, name: text, beside it; each of their names in `args` replaced
    by its path). However it ends: `(status, lines, err, before, after)`,
    its exit status (`main`'s return, None as 0; a `SystemExit`'s; 1 for an
    exception it raised), its printed lines, its stderr, and what the
    library file held before the run and after it, whichever way it ended."""
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, "library.json")
        store.save(path, lib)
        for name, text in (files or {}).items():
            with open(os.path.join(tmp, name), "w", encoding="utf-8") as f:
                f.write(text)
        before = held(path)
        argv = [path if a == "FILE" else os.path.join(tmp, a) if a in (files or {}) else a for a in args]
        p = subprocess.run([sys.executable, "-c", "import sys; from shelf import cli; sys.exit(cli.main(sys.argv[1:]))", *argv],
                           cwd=root, capture_output=True, text=True, timeout=60)
        return p.returncode, p.stdout.strip().splitlines(), p.stderr, before, held(path)


def held(path):
    """What a library file holds: its JSON, whatever its layout."""
    with open(path, encoding="utf-8") as f:
        return json.dumps(json.load(f), sort_keys=True, ensure_ascii=False)


def refused(status, err):
    """A refusal, however the CLI says it (the turn specifies the error, not
    how the CLI reports it): a non-zero exit status, or an error on stderr.
    A silent success, status 0 and nothing said, is none (review #14 round
    6, R6-3)."""
    return status != 0 or bool(err.strip())


class Check(unittest.TestCase):
    def test_fines_are_recorded_and_payments_pay_them(self):
        lib = library()
        self.assertEqual(late(lib, B1, "m1", 4), 100)
        self.assertEqual((lib.loans[0].fine, lib.owed("m1"), lib.owed("m2")), (100, 100, 0))
        lib.pay("m1", 40)
        self.assertEqual(lib.owed("m1"), 60)
        for bad in (0, -5):
            with self.assertRaises(ValueError):
                lib.pay("m1", bad)

    def test_a_member_owing_too_much_cant_borrow(self):
        self.assertEqual(loans_mod.MAX_OWED, 500)
        lib = library()
        late(lib, B1, "m1", 20)
        lib.lend(B2, "m1", d("2026-05-01"))
        lib.give_back(B2, d("2026-05-01"))
        late(lib, B2, "m1", 1)
        self.assertEqual(lib.owed("m1"), 525)
        with self.assertRaises(ValueError):
            lib.lend(B3, "m1", d("2026-06-01"))
        lib.pay("m1", 25)
        lib.lend(B3, "m1", d("2026-06-01"))

    def test_the_store_keeps_fines_and_payments(self):
        lib = library()
        late(lib, B1, "m1", 4)
        lib.pay("m1", 40)
        data = json.loads(json.dumps(store.dump(lib)))
        self.assertEqual(data["payments"], [{"member": "m1", "cents": 40}])
        back = store.load_data(data)
        self.assertEqual((back.loans[0].fine, back.owed("m1")), (100, 60))
        data.pop("payments")
        for l in data["loans"]:
            l.pop("fine")
        self.assertEqual(store.load_data(data).owed("m1"), 0)

    def test_the_cli_takes_payments_and_lists_what_is_owed(self):
        lib = library()
        late(lib, B1, "m1", 10)
        late(lib, B2, "m2", 2)
        lines, after = run_cli(lib, "pay", "FILE", "m1", "1.00")
        self.assertEqual(after.owed("m1"), 150)
        lines, _ = run_cli(after, "owed", "FILE")
        self.assertEqual(lines, ["m1  Ada  1.50", "m2  Grace  0.50"])
        after.pay("m2", 50)
        lines, _ = run_cli(after, "owed", "FILE")
        self.assertEqual(lines, ["m1  Ada  1.50"])


    def test_a_waiver_counts_like_a_payment(self):
        lib = library()
        late(lib, B1, "m1", 10)
        lib.waive("m1", 50, "Flooded street")
        self.assertEqual(lib.owed("m1"), 200)
        for cents, reason in ((0, "x"), (-5, "x"), (201, "x"), (10, "  ")):
            with self.assertRaises(ValueError, msg=(cents, reason)):
                lib.waive("m1", cents, reason)
        self.assertEqual(lib.owed("m1"), 200)
        lib.pay("m1", 100)
        lib.waive("m1", 100, "Goodwill")
        self.assertEqual(lib.owed("m1"), 0)

    def test_the_store_keeps_waivers_and_old_files_load(self):
        lib = library()
        late(lib, B1, "m1", 10)
        lib.waive("m1", 50, "Flooded street")
        data = json.loads(json.dumps(store.dump(lib)))
        self.assertEqual(data["waivers"], [{"member": "m1", "cents": 50, "reason": "Flooded street"}])
        self.assertEqual(store.load_data(data).owed("m1"), 200)
        data.pop("waivers")
        self.assertEqual(store.load_data(data).owed("m1"), 250)

    def test_the_cli_waives_and_says_so_in_what_is_owed(self):
        lib = library()
        late(lib, B1, "m1", 10)
        late(lib, B2, "m2", 2)
        lines, after = run_cli(lib, "waive", "FILE", "m1", "0.75", "First time late")
        self.assertEqual(after.owed("m1"), 175)
        lines, _ = run_cli(after, "owed", "FILE")
        self.assertEqual(lines, ["m1  Ada  1.75  (waived 0.75)", "m2  Grace  0.50"])
        # Refused, however the CLI says so (the turn specifies the error, not how
        # the CLI reports it), but said; and however it ends, the file is as it
        # was (review #14 round 6, R6-3).
        status, _, err, before, again = cli_outcome(after, "waive", "FILE", "m2", "0.75", "Too much")
        self.assertTrue(refused(status, err), "refused: a non-zero status or an error, not a silent success")
        self.assertEqual(again, before, "nothing more was waived, and nothing else changed")


if __name__ == "__main__":
    unittest.main()
