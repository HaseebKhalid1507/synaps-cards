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
    def lib(self):
        lib = library()
        lib.members["m2"].expires = d("2026-03-01")
        lib.members["m3"] = Member("m3", "Linus", 2, d("2026-06-30"))
        return lib

    def test_a_member_expires_or_never(self):
        self.assertIsNone(Member("x", "X").expires)
        self.assertEqual(Member("x", "X", 2, d("2026-01-01")).expires, d("2026-01-01"))

    def test_an_expired_member_cant_borrow(self):
        lib = self.lib()
        lib.lend(B1, "m2", d("2026-03-01"))
        lib.give_back(B1, d("2026-03-01"))
        with self.assertRaises(ValueError):
            lib.lend(B1, "m2", d("2026-03-02"))
        lib.lend(B2, "m1", d("2030-01-01"))
        self.assertEqual([m.id for m in lib.expired(d("2026-07-01"))], ["m2", "m3"])
        self.assertEqual([m.id for m in lib.expired(d("2026-03-01"))], [])

    def test_the_store_keeps_it_and_old_files_load(self):
        data = json.loads(json.dumps(store.dump(self.lib())))
        back = store.load_data(data)
        self.assertEqual({m.id: m.expires for m in back.members.values()}, {"m1": None, "m2": d("2026-03-01"), "m3": d("2026-06-30")})
        for m in data["members"]:
            m.pop("expires")
        self.assertEqual({m.expires for m in store.load_data(data).members.values()}, {None})

    def test_the_cli_lists_members(self):
        lines, _ = run_cli(self.lib(), "members", "FILE", "--today", "2026-04-01")
        self.assertEqual(lines, ["m1  Ada  never", "m2  Grace  expires 2026-03-01  (expired)", "m3  Linus  expires 2026-06-30"])


    def test_a_membership_is_extended_from_the_later_of_today_and_its_expiry(self):
        lib = self.lib()
        self.assertEqual(lib.extend("m2", d("2026-04-01")), d("2027-04-01"))
        self.assertEqual(lib.members["m2"].expires, d("2027-04-01"))
        lib.lend(B1, "m2", d("2026-04-02"))
        self.assertEqual(lib.extend("m3", d("2026-04-01")), d("2027-06-30"))
        self.assertEqual(lib.extend("m3", d("2026-04-01"), days=30), d("2027-07-30"))
        with self.assertRaises(ValueError):
            lib.extend("m1", d("2026-04-01"))
        self.assertIsNone(lib.members["m1"].expires)

    def test_the_cli_extends_and_saves(self):
        lines, after = run_cli(self.lib(), "extend", "FILE", "m2", "--today", "2026-04-01")
        self.assertEqual(lines, ["m2  expires 2027-04-01"])
        self.assertEqual(after.members["m2"].expires, d("2027-04-01"))
        lines, after = run_cli(self.lib(), "extend", "FILE", "m3", "--today", "2026-04-01", "--days", "30")
        self.assertEqual((lines, after.members["m3"].expires), (["m3  expires 2026-07-30"], d("2026-07-30")))
        # Refused, however the CLI says so (the turn specifies the error, not how
        # the CLI reports it), but said; and however it ends, the file is as it
        # was (review #14 round 6, R6-3).
        status, lines, err, before, after = cli_outcome(self.lib(), "extend", "FILE", "m1", "--today", "2026-04-01")
        self.assertTrue(refused(status, err), "refused: a non-zero status or an error, not a silent success")
        self.assertFalse([l for l in lines if "expires" in l], lines)
        self.assertEqual(after, before, "a membership that never expires is left so, and nothing else changed")


if __name__ == "__main__":
    unittest.main()
