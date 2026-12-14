"""licenses.py: the table against uv.lock, and into the SBOM."""

import importlib.util
import unittest
from pathlib import Path

_path = Path(__file__).resolve().parent.parent / "tools" / "licenses.py"
_spec = importlib.util.spec_from_file_location("licenses", _path)
assert _spec is not None and _spec.loader is not None
licenses = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(licenses)

TABLE = {"pycairo": {"version": "1.29.2", "license": "LGPL-2.1-only OR MPL-1.1"}}


class Check(unittest.TestCase):
    def test_the_committed_table_covers_uv_lock(self) -> None:
        self.assertEqual(licenses.problems(licenses.locked(), licenses.table()), [])

    def test_agreeing_is_no_problem(self) -> None:
        self.assertEqual(licenses.problems({"pycairo": "1.29.2"}, TABLE), [])

    def test_a_package_missing_from_the_table_is_named(self) -> None:
        found = licenses.problems({"pycairo": "1.29.2", "six": "1.17.0"}, TABLE)
        self.assertEqual(found, ["six 1.17.0 is in uv.lock but not in licenses.toml"])

    def test_a_new_version_needs_its_license_read_again(self) -> None:
        found = licenses.problems({"pycairo": "1.30.0"}, TABLE)
        self.assertEqual(len(found), 1)
        self.assertIn("read its license again", found[0])

    def test_an_entry_for_a_package_no_longer_locked_is_named(self) -> None:
        found = licenses.problems({}, TABLE)
        self.assertEqual(found, ["pycairo is in licenses.toml but not in uv.lock"])


class Fill(unittest.TestCase):
    def test_each_component_gets_its_expression(self) -> None:
        sbom = {"components": [{"name": "pycairo", "version": "1.29.2"}]}
        self.assertEqual(licenses.fill(sbom, TABLE), [])
        self.assertEqual(
            sbom["components"][0]["licenses"], [{"expression": "LGPL-2.1-only OR MPL-1.1"}]
        )

    def test_a_component_not_in_the_table_or_at_another_version_is_returned(self) -> None:
        sbom = {
            "components": [
                {"name": "pycairo", "version": "1.30.0"},
                {"name": "six", "version": "1.17.0"},
            ]
        }
        self.assertEqual(licenses.fill(sbom, TABLE), ["pycairo 1.30.0", "six 1.17.0"])


if __name__ == "__main__":
    unittest.main()
