"""The numbers and the manifest of the Store's package (ADR-0472)."""

import sys
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pack


class Pack(unittest.TestCase):
    def test_versions_go_up_as_they_come_out(self):
        order = ["1.0.0-alpha.2", "1.0.0-beta.1", "1.0.0-beta.1.1", "1.0.0-beta.2", "1.0.0-rc.1",
                 "1.0.0", "1.0.1-beta.1", "1.0.1", "1.1.0", "2.0.0"]
        numbers = [tuple(map(int, pack.package_version(one).split("."))) for one in order]
        self.assertEqual(numbers, sorted(set(numbers)))
        self.assertEqual(pack.package_version("1.0.0-beta.1.1"), "1.0.311.0")

    def test_what_the_store_cannot_number_is_refused(self):
        for version in ["0.9.0", "1.0", "1.0.0-nightly.1", "1.0.70", "1.0.0-beta.30"]:
            with self.assertRaises(ValueError, msg=version):
                pack.package_version(version)

    def test_the_manifest_is_filled_in_and_its_files_exist(self):
        text = pack.manifest("1.0.0", "A.B", 'CN="A & B"', "A & B")
        root = ET.fromstring(text)
        space = "{http://schemas.microsoft.com/appx/manifest/foundation/windows10}"
        self.assertEqual(root.find(f"{space}Identity").get("Publisher"), 'CN="A & B"')
        for element in root.iter():
            for value in [*element.attrib.values(), element.text or ""]:
                if value.startswith("Assets\\"):
                    self.assertTrue((pack.HERE / value.replace("\\", "/")).is_file(), value)


if __name__ == "__main__":
    unittest.main()
