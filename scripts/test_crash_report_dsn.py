#!/usr/bin/env python3
import contextlib
import io
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import crash_report_dsn as dsn

SAMPLE = "https://" + "0123456789abcdef" * 2 + "@o1.ingest.us.sentry.io/42"


class CrashReportDsnTests(unittest.TestCase):
    def test_accepts_hosted_sentry_addresses(self):
        for value in (SAMPLE, SAMPLE.replace(".us.", ".")):
            self.assertEqual(dsn.require_dsn({dsn.ENV_NAME: value}), value)

    def test_refuses_missing_or_malformed_addresses_without_printing_them(self):
        for value in (None, "", " " + SAMPLE, SAMPLE + "\n", SAMPLE.replace("https", "http"),
                      SAMPLE.replace("sentry.io", "example.test"), SAMPLE.replace("/42", ""),
                      SAMPLE + "?x=1", SAMPLE.replace("@", ":secret@")):
            with self.subTest(value=value), self.assertRaises(dsn.DsnError) as caught:
                dsn.require_dsn({} if value is None else {dsn.ENV_NAME: value})
            self.assertNotIn("0123456789abcdef", str(caught.exception))

    def test_command_requires_the_address_in_the_built_operator(self):
        with tempfile.TemporaryDirectory() as directory:
            built = Path(directory) / "operator"
            for content, expected in ((b"\0" + SAMPLE.encode() + b"\0", 0), (b"no address", 1), (b"", 1)):
                built.write_bytes(content)
                output = io.StringIO()
                with self.subTest(content=content), patch.dict("os.environ", {dsn.ENV_NAME: SAMPLE}), \
                     patch("sys.argv", ["check", "--binary", str(built)]), \
                     contextlib.redirect_stdout(output), contextlib.redirect_stderr(output):
                    self.assertEqual(dsn.main(), expected)
                self.assertNotIn(SAMPLE, output.getvalue())


if __name__ == "__main__":
    unittest.main()
