#!/usr/bin/env python3
import contextlib
import io
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import crash_report_dsn as dsn

SAMPLE = "https://" + "0123456789abcdef" * 2 + "@o439349.ingest.us.sentry.io/4512620544917504"


class CrashReportDsnTests(unittest.TestCase):
    def test_accepts_the_desktop_project(self):
        self.assertEqual(dsn.require_dsn({dsn.ENV_NAME: SAMPLE}), SAMPLE)

    def test_refuses_another_project_organisation_or_region(self):
        for old, new in (("/4512620544917504", "/4512620544917505"), ("@o439349.", "@o439340."),
                         (".us.", ".de."), (".us.", "."), (".ingest", "xingest")):
            value = SAMPLE.replace(old, new)
            with self.subTest(value=value), self.assertRaisesRegex(dsn.DsnError, "selahcue-desktop"):
                self.assertNotEqual(value, SAMPLE)
                dsn.require_dsn({dsn.ENV_NAME: value})

    def test_refuses_missing_or_malformed_addresses_without_printing_them(self):
        for value in (None, "", " " + SAMPLE, SAMPLE + "\n", SAMPLE.replace("https", "http"),
                      SAMPLE.replace("sentry.io", "example.test"), SAMPLE.replace("/4512620544917504", ""),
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


class WindowsWorkflowTests(unittest.TestCase):
    """The Windows build is workflow steps, not a script, so hold those steps in place here."""

    def test_the_address_is_required_before_the_build_and_in_the_built_operator(self):
        workflow = (Path(__file__).resolve().parents[1] / ".github/workflows/windows-installer.yml").read_text()
        steps = workflow.split("\n      - ")
        value = "SELAHCUE_SENTRY_DSN: ${{ vars.SELAHCUE_SENTRY_DSN }}"
        exe = "implementation/desktop/crates/selahcue-operator/target/release/selahcue-operator.exe"

        def only(text):
            found = [i for i, step in enumerate(steps) if text in step]
            self.assertEqual(len(found), 1, text)
            self.assertIn(value, steps[found[0]])
            self.assertNotIn("continue-on-error", steps[found[0]])
            return found[0]

        first = only("python scripts/crash_report_dsn.py\n")
        sidecar = next(i for i, step in enumerate(steps) if "run: cargo build --release -p selahcue-desktop" in step)
        operator = only("run: cargo tauri build --features stt")
        check = only(f"python scripts/crash_report_dsn.py --binary {exe}\n")
        upload = next(i for i, step in enumerate(steps) if "actions/upload-artifact" in step)
        self.assertEqual([first, sidecar, operator, check, upload], sorted([first, sidecar, operator, check, upload]))
        for index in (first, check):
            self.assertIn("if ($LASTEXITCODE -ne 0) { throw", steps[index])


if __name__ == "__main__":
    unittest.main()
