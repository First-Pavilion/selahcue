"""Sentry crash and error reporting for the Platform API (17tnw2bme8h).

OFF unless `SENTRY_DSN` is non-empty. Off means `sentry_sdk` is not even imported, so no client
exists and nothing can reach the network. `settings.py` calls `init_sentry` once, at the end of the
settings module, so every process that loads the settings (gunicorn web, the Celery worker and
beat, `manage.py` commands) gets the same configuration.

WHAT IS SENT. The exception type, message and stack (function names, file names, line numbers and
source context lines), the request method and the URL path without its query string, a handful of
harmless request headers (`ALLOWED_HEADERS`), the environment and release tags, and the runtime /
OS context the SDK adds. Performance traces are off (`TRACES_SAMPLE_RATE = 0.0`): errors only.

WHAT IS SCRUBBED, in two layers:

1. SDK options. `send_default_pii=False` (no user, cookies or IP from the integrations),
   `include_local_variables=False` (frame locals can hold a password or a licence key), and
   `max_request_body_size="never"` (request bodies are never read).
2. `scrub_event`, the `before_send` hook, which does not trust layer 1. It drops the `user`
   object, the request body, cookies, query string and WSGI environment, every header not in
   `ALLOWED_HEADERS` (so `Authorization`, `Cookie`, `X-Forwarded-For` and the actor headers go),
   the query part of the request URL, `server_name`, frame locals, and Celery task
   arguments; then it rewrites every remaining string in the event so that an email address, an
   IPv4 address or a URL query string inside an exception message, a log line or a breadcrumb is
   replaced by a fixed marker. Every category has a test in `tests/test_error_reporting.py`, and
   those tests were mutation-checked: removing any one rule turns its test red.

docs/ops/DEPLOYMENT.md section 6e ("What crash reports contain") is the human-readable copy of
this list that the privacy policy cites. Change both together.
"""

from __future__ import annotations

import re
from collections.abc import Callable
from importlib import metadata
from typing import Any

# Errors only. Raising this sends request timings and URLs (as transactions) for a sample of
# ALL traffic, not just failures; that is a separate privacy review, not a tuning knob.
TRACES_SAMPLE_RATE = 0.0

FILTERED = "[Filtered]"
EMAIL_MARKER = "[email]"
IP_MARKER = "[ip]"

# Request headers worth keeping for triage that identify no person. Everything else is dropped,
# by allowlist rather than denylist, so a new auth or tracking header is never sent by default.
ALLOWED_HEADERS = frozenset({"accept", "content-length", "content-type", "host"})

_EMAIL_RE = re.compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.[A-Za-z]{2,}")
_IPV4_RE = re.compile(r"(?<![\d.])(?:\d{1,3}\.){3}\d{1,3}(?![\d.])")
# A URL or absolute path followed by a query string: keep the path, drop the query. Tokens in a
# query string (password reset, email verification) are credentials.
_QUERY_RE = re.compile(r"((?:[A-Za-z][A-Za-z0-9+.\-]*://|/)[^\s?#\"'<>]*)\?[^\s#\"'<>]*")

# Bound the recursive walk: a Sentry event is already size-limited by the SDK, this only stops a
# pathological self-similar structure from recursing without end.
_MAX_DEPTH = 32


def default_release() -> str:
    """`selahcue-api@<package version>`, the release tag when `SENTRY_RELEASE` is unset."""
    try:
        version = metadata.version("selahcue-api")
    except metadata.PackageNotFoundError:
        version = "unknown"
    return f"selahcue-api@{version}"


def scrub_text(text: str) -> str:
    """Replace emails, IPv4 addresses and URL query strings inside free text."""
    text = _QUERY_RE.sub(lambda m: f"{m.group(1)}?{FILTERED}", text)
    text = _EMAIL_RE.sub(EMAIL_MARKER, text)
    return _IPV4_RE.sub(IP_MARKER, text)


def _scrub_strings(value: Any, depth: int = 0) -> Any:
    if depth > _MAX_DEPTH:
        return FILTERED
    if isinstance(value, str):
        return scrub_text(value)
    if isinstance(value, dict):
        return {key: _scrub_strings(item, depth + 1) for key, item in value.items()}
    if isinstance(value, (list, tuple)):
        return [_scrub_strings(item, depth + 1) for item in value]
    return value


def _strip_query(url: str) -> str:
    return url.split("?", 1)[0].split("#", 1)[0]


def _scrub_request(request: dict[str, Any]) -> dict[str, Any]:
    kept: dict[str, Any] = {}
    if isinstance(request.get("method"), str):
        kept["method"] = request["method"]
    if isinstance(request.get("url"), str):
        kept["url"] = _strip_query(request["url"])
    headers = request.get("headers")
    if isinstance(headers, dict):
        kept["headers"] = {
            name: value for name, value in headers.items() if str(name).lower() in ALLOWED_HEADERS
        }
    # Everything else (data, cookies, query_string, env, and any key a future SDK adds) is dropped.
    return kept


def _strip_frame_vars(event: dict[str, Any]) -> None:
    def frames_of(container: Any):
        if isinstance(container, dict):
            stack = container.get("stacktrace")
            if isinstance(stack, dict) and isinstance(stack.get("frames"), list):
                yield from stack["frames"]

    for section in ("exception", "threads"):
        block = event.get(section)
        values = block.get("values") if isinstance(block, dict) else None
        for entry in values if isinstance(values, list) else []:
            for frame in frames_of(entry):
                if isinstance(frame, dict):
                    frame.pop("vars", None)


def scrub_event(event: dict[str, Any], hint: dict[str, Any] | None = None) -> dict[str, Any]:
    """The `before_send` hook: remove personal data from an event before it leaves the process."""
    event.pop("user", None)
    event.pop("server_name", None)
    request = event.get("request")
    if isinstance(request, dict):
        event["request"] = _scrub_request(request)
    elif request is not None:
        event.pop("request", None)
    _strip_frame_vars(event)
    extra = event.get("extra")
    if isinstance(extra, dict):
        job = extra.get("celery-job")
        if isinstance(job, dict):
            job.pop("args", None)
            job.pop("kwargs", None)
    return _scrub_strings(event)


def sentry_options(dsn: str, *, environment: str, release: str) -> dict[str, Any]:
    """The exact keyword arguments handed to `sentry_sdk.init` (one definition, used by tests)."""
    return {
        "dsn": dsn,
        "environment": environment,
        "release": release,
        # sentry-sdk 2.75 marks this option deprecated in favour of `data_collection` and warns
        # (a DeprecationWarning, silent by default). Kept on purpose: a partial `data_collection`
        # dict turns every omitted category back ON, while False here keeps the SDK's restrictive
        # defaults. Revisit when the SDK is bumped, with tests/test_error_reporting.py as the gate.
        "send_default_pii": False,
        "include_local_variables": False,
        "max_request_body_size": "never",
        "traces_sample_rate": TRACES_SAMPLE_RATE,
        "before_send": scrub_event,
    }


def init_sentry(
    dsn: str,
    *,
    environment: str,
    release: str,
    _init: Callable[..., Any] | None = None,
) -> bool:
    """Initialise Sentry when `dsn` is non-empty. Returns whether it did.

    An empty DSN returns before `sentry_sdk` is imported: no client, no transport, no network.
    `_init` is the test seam for `sentry_sdk.init`.
    """
    dsn = (dsn or "").strip()
    if not dsn:
        return False
    if _init is None:
        import sentry_sdk

        _init = sentry_sdk.init
    _init(**sentry_options(dsn, environment=environment, release=release))
    return True
