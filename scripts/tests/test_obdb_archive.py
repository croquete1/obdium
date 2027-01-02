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

    def test_expansion_reads_are_bounded(self):
        # Exercise the actual gzip reader, including the final validation of
        # bytes after the tar end marker. A full-size read retains the archive.
        original = reader.gzip.GzipFile
        sizes = []

        class RecordingGzip(original):
            def read(self, size=-1):
                sizes.append(size)
                return super().read(size)

        with patch.object(reader.gzip, "GzipFile", RecordingGzip):
            result = reader.read_inputs(fixture())
        self.assertEqual(result["tests"], {"tests/7E0.22F401.yaml": "test"})
        self.assertTrue(sizes)
        self.assertTrue(all(0 <= size <= 128 * 1024 for size in sizes), sizes)

    def test_full_gzip_validation_after_tar_end(self):
        import gzip

        raw = fixture().getvalue()
        expected = reader.read_inputs(io.BytesIO(raw))
        # A second valid gzip member after the tar terminator was accepted by
        # the previous reader, provided the combined limit was respected.
        self.assertEqual(reader.read_inputs(io.BytesIO(raw + gzip.compress(b"extra"))), expected)
        broken = gzip.compress(b"extra")
        broken_crc = broken[:-8] + bytes([broken[-8] ^ 1]) + broken[-7:]
        for trailing in (broken_crc, broken[:-1], b"not gzip"):
            with self.subTest(trailing=trailing), self.assertRaises((OSError, EOFError)):
                reader.read_inputs(io.BytesIO(raw + trailing))
        expanded = len(gzip.decompress(raw))
        with patch.object(reader, "MAX_ARCHIVE", expanded + 1):
            self.assertEqual(reader.read_inputs(io.BytesIO(raw + gzip.compress(b"x"))), expected)
            with self.assertRaisesRegex(ValueError, "archive exceeds expansion limit"):
                reader.read_inputs(io.BytesIO(raw + gzip.compress(b"xx")))

    def test_compressed_input_reads_are_bounded_and_can_be_short(self):
        sizes = []

        class ShortRead(io.BytesIO):
            def read(self, size=-1):
                sizes.append(size)
                return super().read(min(7, size))

        raw = fixture().getvalue()
        expected = reader.read_inputs(io.BytesIO(raw))
        with patch.object(reader, "MAX_COMPRESSED", len(raw)):
            self.assertEqual(reader.read_inputs(ShortRead(raw)), expected)
            with self.assertRaisesRegex(ValueError, "archive exceeds download limit"):
                reader.read_inputs(ShortRead(raw + b"x"))
        self.assertTrue(all(0 <= size <= 128 * 1024 for size in sizes), sizes)

    def test_spool_is_closed_on_success_and_failure(self):
        import tempfile

        raw = fixture().getvalue()
        original = tempfile.SpooledTemporaryFile
        created = []

        def track(*args, **kwargs):
            spool = original(*args, **kwargs)
            created.append(spool)
            return spool

        with patch.object(reader.tempfile, "SpooledTemporaryFile", track), patch.object(reader, "EXPANSION_MEMORY", 1):
            reader.read_inputs(io.BytesIO(raw))
            with self.assertRaises((OSError, EOFError)):
                reader.read_inputs(io.BytesIO(raw[:-1]))
            with self.assertRaisesRegex(ValueError, "invalid archive path"):
                reader.read_inputs(fixture("../outside"))
        self.assertEqual(len(created), 3)
        self.assertTrue(all(spool.closed for spool in created))

    def test_short_temporary_write_fails_closed(self):
        import tempfile

        original = tempfile.SpooledTemporaryFile
        created = []

        class ShortWrite(original):
            def write(self, data):
                return super().write(data[:-1])

        def track(*args, **kwargs):
            spool = ShortWrite(*args, **kwargs)
            created.append(spool)
            return spool

        with patch.object(reader.tempfile, "SpooledTemporaryFile", track):
            with self.assertRaisesRegex(OSError, "cannot write complete temporary archive"):
                reader.read_inputs(fixture())
        self.assertEqual(len(created), 1)
        self.assertTrue(created[0].closed)

    def test_cli_writes_no_partial_json_on_gzip_failure(self):
        import json
        import subprocess

        raw = fixture().getvalue()
        command = [sys.executable, "-I", str(Path(reader.__file__))]
        expected = reader.read_inputs(io.BytesIO(raw))
        result = subprocess.run(command, input=raw, capture_output=True, timeout=10)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), expected)
        result = subprocess.run(command, input=raw[:-1], capture_output=True, timeout=10)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stdout, b"")
