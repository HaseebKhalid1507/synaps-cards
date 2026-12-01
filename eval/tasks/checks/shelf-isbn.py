import csv
import datetime
import io
import os
import tempfile
import unittest

from shelf import store
from shelf.models import Book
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
    def test_hyphens_and_spaces_are_dropped(self):
        self.assertEqual(Book("978-0-306-40615-7", "T").isbn, B2)
        self.assertEqual(Book("978 0 306 40615 7", "T").isbn, B2)
        for isbn in (B1, B2, B3, B4):
            self.assertEqual(Book(isbn, "T").isbn, isbn)

    def test_bad_isbns(self):
        for bad in ("9780306406158", "97803064061", "97803064061570", "978030640615X"):
            with self.assertRaises(ValueError, msg=bad):
                Book(bad, "T")


    def test_an_isbn_10_becomes_its_isbn_13(self):
        self.assertEqual(Book("0-306-40615-2", "T").isbn, B2)
        self.assertEqual(Book("0140449132", "T").isbn, B1)
        self.assertEqual(Book("0 8044 2957 X", "T").isbn, "9780804429573")
        for bad in ("0306406153", "030640615", "X306406152", "03064061522"):
            with self.assertRaises(ValueError, msg=bad):
                Book(bad, "T")
        from shelf.models import normalize_isbn

        self.assertEqual((normalize_isbn("978-0-306-40615-7"), normalize_isbn("0306406152")), (B2, B2))
        with self.assertRaises(ValueError):
            normalize_isbn("9780306406158")

    def test_the_catalog_and_the_cli_find_a_book_by_any_isbn(self):
        lib = library()
        self.assertEqual(lib.catalog.get("0-306-40615-2").title, "Gardens of Stone")
        self.assertEqual(lib.catalog.get("978 0 306 40615 7").title, "Gardens of Stone")
        self.assertEqual(run_cli(lib, "search", "FILE", "0306406152"), [f"{B2}  Gardens of Stone"])
        self.assertEqual(run_cli(lib, "search", "FILE", "978-0-14-044913-6"), [f"{B1}  The Quiet Garden"])
        self.assertEqual(run_cli(lib, "search", "FILE", "0-8044-2957-X"), [])
        self.assertEqual(run_cli(lib, "search", "FILE", "quiet garden"), [f"{B1}  The Quiet Garden", f"{B3}  Émile and the Quiet Sea"])


if __name__ == "__main__":
    unittest.main()
