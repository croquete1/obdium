"""Synthetic OBDb archive tests. No network or filesystem extraction."""

import base64
import io
import sys
import tarfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
try:
    import read_obdb_archive as reader
finally:
    sys.path.pop(0)


def fixture(name="tests/7E0.22F401.yaml", link=False):
    data = io.BytesIO()
    with tarfile.open(fileobj=data, mode="w:gz") as archive:
        for path, body in [
            ("LICENSE", b"Attribution-ShareAlike 4.0 International"),
            (reader.DEFINITION, b"{}\n"),
            (name, b"test"),
        ]:
            entry = tarfile.TarInfo("repo/" + path)
            if link and path == name:
                entry.type = tarfile.SYMTYPE
                entry.linkname = "outside"
            else:
                entry.size = len(body)
            archive.addfile(entry, io.BytesIO(body))
    data.seek(0)
    return data


class RegistryArchiveTests(unittest.TestCase):
    def test_exact_definition_bytes_and_selected_tests(self):
        result = reader.read_inputs(fixture())
        self.assertEqual(base64.b64decode(result["definition"]), b"{}\n")
        self.assertEqual(result["tests"], {"tests/7E0.22F401.yaml": "test"})
        self.assertFalse(reader.read_inputs(fixture("ignored.txt"))["tests"])

    def test_rejects_ambiguous_or_indirect_inputs(self):
        for stream in (fixture("../outside"), fixture(reader.DEFINITION), fixture(link=True)):
            with self.assertRaises(ValueError):
                reader.read_inputs(stream)

    def test_limits_apply_before_returning_any_data(self):
        for key in ("MAX_COMPRESSED", "MAX_ARCHIVE", "MAX_FILE", "MAX_MEMBERS"):
            with patch.object(reader, key, 1), self.assertRaises(ValueError):
                reader.read_inputs(fixture())
