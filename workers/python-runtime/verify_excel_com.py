"""Live Windows Excel acceptance check using only disposable synthetic files."""

import tempfile
import unittest
from pathlib import Path

from openpyxl import Workbook, load_workbook

from cemp_python_worker.excel import com_recalculate_and_export


class ExcelHostTest(unittest.TestCase):
    def test_excel_recalculates_and_exports(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            source = root / "input.xlsx"
            book = Workbook()
            book.remove(book.active)
            for index in range(8):
                sheet = book.create_sheet(f"Sample{index}")
                for row in range(1, 260 + int(index < 2)):
                    sheet.append([row, f"=A{row}*2"])
            book.save(source)
            book.close()
            original = source.read_bytes()
            result = com_recalculate_and_export(
                {
                    "workspace_root": folder,
                    "input_file": source.name,
                    "output_xlsx_file": "output.xlsx",
                    "output_pdf_file": "output.pdf",
                    "overwrite_authorized": False,
                    "timeout_seconds": 60,
                }
            )[0]
            self.assertEqual(source.read_bytes(), original)
            self.assertEqual(
                result["formula_cache_audit"],
                {
                    "worksheet_count": 8,
                    "formula_count": 2074,
                    "missing_cache_count": 0,
                    "formula_error_count": 0,
                },
            )
            self.assertTrue((root / "output.pdf").read_bytes().startswith(b"%PDF-"))
            saved = load_workbook(root / "output.xlsx", data_only=True)
            try:
                for index in range(8):
                    sheet = saved[f"Sample{index}"]
                    for row in range(1, 260 + int(index < 2)):
                        self.assertEqual(sheet.cell(row, 2).value, row * 2)
            finally:
                saved.close()


if __name__ == "__main__":
    unittest.main()
