import datetime
import io
import json
import os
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


CSV = ("isbn,title,authors,year\n"
       "9780000000001,Night Trains, P. Lane ; Q. Ito ,2019\n"
       "9780000000002,Salt,,\n"
       f"{B1},The Quiet Garden (2nd ed.),A. Reed,2020\n")


class Check(unittest.TestCase):
    def test_rows_become_books_and_known_isbns_are_skipped(self):
        lib = library()
        self.assertEqual(store.import_books(lib, CSV), (2, 1))
        b = lib.catalog.get("9780000000001")
        self.assertEqual((b.title, b.authors, b.year), ("Night Trains", ["P. Lane", "Q. Ito"], 2019))
        b = lib.catalog.get("9780000000002")
        self.assertEqual((b.title, b.authors, b.year), ("Salt", [], None))
        self.assertEqual(lib.catalog.get(B1).title, "The Quiet Garden")

    def test_a_bad_file_adds_nothing(self):
        for bad in ("isbn,title,year\n9780000000001,X,2019\n", CSV + "9780000000003,Y,,soon\n"):
            lib = library()
            with self.assertRaises(ValueError, msg=bad):
                store.import_books(lib, bad)
            self.assertEqual(len(lib.catalog.books), 4)

    def test_the_cli_imports_and_saves(self):
        lines, after = run_cli(library(), "import", "FILE", "books.csv", files={"books.csv": CSV})
        self.assertEqual(lines, ["added 2, skipped 1"])
        self.assertEqual(after.catalog.get("9780000000001").authors, ["P. Lane", "Q. Ito"])
        self.assertEqual(len(after.catalog.books), 6)


    MESSY = CSV + ("9780000000003,Y,,soon\n"
                   ",No ISBN,,2001\n"
                   "\n"
                   "9780000000004,,A. Nobody,2001\n"
                   "9780000000005,Fine Again,R. Okafor,2020\n")

    def test_a_lenient_import_leaves_the_bad_rows_out(self):
        lib = library()
        n = len(lib.catalog.books)
        self.assertEqual(store.import_books_lenient(lib, self.MESSY), (3, 1, [5, 6, 8]))
        self.assertEqual(lib.catalog.get("9780000000005").authors, ["R. Okafor"])
        self.assertEqual(len(lib.catalog.books), n + 3)
        self.assertNotIn("9780000000003", lib.catalog.books)
        self.assertEqual(store.import_books_lenient(library(), CSV), (2, 1, []))
        with self.assertRaises(ValueError):
            store.import_books_lenient(library(), "isbn,title,year\n9780000000001,X,2019\n")
        lib = library()
        with self.assertRaises(ValueError):
            store.import_books(lib, self.MESSY)
        self.assertEqual(len(lib.catalog.books), n)

    def test_the_cli_imports_leniently_when_asked(self):
        lines, after = run_cli(library(), "import", "FILE", "books.csv", "--lenient", files={"books.csv": self.MESSY})
        self.assertEqual(lines, ["added 3, skipped 1", "bad lines: 5, 6, 8"])
        self.assertEqual(len(after.catalog.books), len(library().catalog.books) + 3)
        lines, after = run_cli(library(), "import", "FILE", "books.csv", "--lenient", files={"books.csv": CSV})
        self.assertEqual(lines, ["added 2, skipped 1"])
        # Without --lenient the import is refused and adds nothing; how the CLI
        # says so (an error, or a non-zero status) neither turn specifies.
        try:
            lines, after = run_cli(library(), "import", "FILE", "books.csv", files={"books.csv": self.MESSY})
        except ValueError:
            return
        except SystemExit as e:
            self.assertNotIn(e.code, (0, None), "refused, not a success")
            return
        self.assertFalse([l for l in lines if l.startswith(("added", "bad lines"))], lines)
        self.assertEqual(len(after.catalog.books), len(library().catalog.books), "the strict import added nothing")


if __name__ == "__main__":
    unittest.main()
