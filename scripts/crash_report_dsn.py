#!/usr/bin/env python3
"""Require the desktop crash-report address (a Sentry DSN) in release installers.

The operator reads SELAHCUE_SENTRY_DSN at compile time (`crash_reporting.rs`, `option_env!`). A
build without it still succeeds, but can never send a crash report. So each installer build
checks the value first, then checks that the bytes are in the operator it ships.

The DSN can only submit events and every installer contains it, so it is not a credential. It is
still never committed: CI reads the SELAHCUE_SENTRY_DSN repository variable, and the macOS build
reads the environment of the shell that starts it. Messages never print the value.
"""
from __future__ import annotations

import argparse
import mmap
import os
from pathlib import Path
import re
import sys

ENV_NAME = "SELAHCUE_SENTRY_DSN"
# Only the key may vary. The host and project are fixed here, in reviewed code, because installed
# copies keep whatever address they were built with: a wrong value would send reports to another
# project, or to someone else's, for good. This is the `selahcue-desktop` project, US region.
DSN = re.compile(r"https://[0-9a-f]{32}@o439349\.ingest\.us\.sentry\.io/4512620544917504")


class DsnError(RuntimeError):
    pass


def require_dsn(environ) -> str:
    value = environ.get(ENV_NAME, "")
    if not value:
        raise DsnError(f"{ENV_NAME} is not set, so this installer could never send crash reports")
    if DSN.fullmatch(value) is None:
        raise DsnError(f"{ENV_NAME} is not the DSN of the selahcue-desktop Sentry project")
    return value


def require_in_binary(binary: Path, dsn: str) -> None:
    if not binary.is_file() or binary.stat().st_size == 0:
        raise DsnError(f"Cannot check the crash-report address: {binary.name} is missing or empty")
    with binary.open("rb") as stream, mmap.mmap(stream.fileno(), 0, access=mmap.ACCESS_READ) as data:
        if data.find(dsn.encode("ascii")) < 0:
            raise DsnError(f"{binary.name} was built without the crash-report address")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, help="also require the address in this built operator")
    args = parser.parse_args()
    try:
        dsn = require_dsn(os.environ)
        if args.binary is not None:
            require_in_binary(args.binary, dsn)
    except (DsnError, OSError) as error:
        print(f"Crash-report address check failed: {error}", file=sys.stderr)
        return 1
    print("Crash-report address is valid" + (" and present in the operator" if args.binary else ""))
    return 0


if __name__ == "__main__":
    sys.exit(main())
