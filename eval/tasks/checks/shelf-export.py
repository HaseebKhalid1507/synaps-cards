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
    def test_export(self):
        lib = library()
        lib.catalog.add(Book("9780000000002", "Zebra Stripes", [], None))
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "catalog.csv")
            store.export_csv(lib, path)
            with open(path, encoding="utf-8", newline="") as f:
                rows = list(csv.reader(f))
        self.assertEqual(rows[0], ["isbn", "title", "authors", "year"])
        self.assertEqual([r[0] for r in rows[1:]], [B3, B2, B4, B1, "9780000000002"])
        self.assertEqual(rows[3], [B4, "Introduction to Algorithms", "T. Cormen; C. Leiserson", "2009"])
        self.assertEqual(rows[5][2:], ["", ""])


    def test_an_export_for_excel(self):
        lib = library()
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "catalog.csv")
            store.export_csv(lib, path, excel=True)
            with open(path, "rb") as f:
                raw = f.read()
            store.export_csv(lib, path)
            with open(path, "rb") as f:
                plain = f.read()
        self.assertTrue(raw.startswith(b"\xef\xbb\xbf"))
        text = raw[3:].decode("utf-8")
        self.assertEqual(text.splitlines()[0], '"isbn","title","authors","year"')
        self.assertIn(f'"{B3}","Émile and the Quiet Sea","J. Doré","2011"', text.splitlines())
        self.assertEqual(list(csv.reader(io.StringIO(text, newline="")))[1:], list(csv.reader(io.StringIO(plain.decode(), newline="")))[1:])
        self.assertTrue(plain.startswith(b"isbn,title,authors,year"))

    def test_the_cli_exports_all_or_by_author(self):
        from shelf import cli

        lib = library()
        with tempfile.TemporaryDirectory() as tmp:
            path, out = os.path.join(tmp, "library.json"), os.path.join(tmp, "out.csv")
            store.save(path, lib)

            def export(*args, encoding="utf-8"):
                cli.main(["export", path, out, *args], out=io.StringIO())
                with open(out, encoding=encoding, newline="") as f:
                    return list(csv.reader(f))

            self.assertEqual([r[0] for r in export()[1:]], [B3, B2, B4, B1])
            self.assertEqual([r[0] for r in export("--author", "dore")[1:]], [B3])
            self.assertEqual([r[0] for r in export("--author", "CORMEN")[1:]], [B4])
            self.assertEqual(export("--author", "nobody"), [["isbn", "title", "authors", "year"]])
            self.assertEqual([r[0] for r in export("--excel", "--author", "r", encoding="utf-8-sig")[1:]], [B3, B2, B4, B1])
            with open(out, "rb") as f:
                self.assertTrue(f.read().startswith(b'\xef\xbb\xbf"isbn"'))


if __name__ == "__main__":
    unittest.main()
