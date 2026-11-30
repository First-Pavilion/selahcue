"""Sentry error reporting: off without a DSN, and personal data scrubbed when on (17tnw2bme8h).

THE CONTRACT (selahcue_api/error_reporting.py; docs/ops/DEPLOYMENT.md section 6e is the copy the
privacy policy cites):

1. An empty `SENTRY_DSN` means no SDK at all. Checked in a fresh interpreter that loads the real
   settings, because "not initialised" in this process could be masked by another test.
2. A set DSN initialises the SDK with `send_default_pii=False`, no local variables, no request
   bodies, tracing off, and `scrub_event` as `before_send`.
3. `scrub_event` removes each personal-data category: request body, cookies, auth and other
   non-allowlisted headers, query strings, user IPs, emails (plus frame locals and Celery task
   arguments). One test per category, each planting a canary and asserting it is gone from the
   whole serialised event, with a positive control that the useful fields survive (a scrubber
   that returned `{}` would otherwise pass every absence check).
4. End to end through the real SDK: the hook is actually wired, so what reaches the transport is
   the scrubbed event.

MUTATION CHECK (done when written): deleting each scrubbing rule in error_reporting.py in turn
(the `user` pop, the request allowlist, the header allowlist, `_strip_query`, the email, IPv4 and
query regexes, the frame-vars strip, the celery-job strip) and setting `send_default_pii=True`
each turned at least one test below red.
"""

import json
import os
import subprocess
import sys
from pathlib import Path

import pytest
import sentry_sdk
from sentry_sdk.transport import Transport

from selahcue_api import error_reporting
from selahcue_api.error_reporting import init_sentry, scrub_event, scrub_text, sentry_options

API_DIR = Path(__file__).resolve().parent.parent

EMAIL = "pastor.canary@example-church.org"
IP = "203.0.113.77"
TOKEN = "querysecretcanary"
BODY = "bodycanary-sermon-text"
COOKIE = "cookiecanary-session"
AUTH = "Bearer authcanary-token"


def _dump(event) -> str:
    return json.dumps(event, sort_keys=True)


def _request_event() -> dict:
    return {
        "level": "error",
        "exception": {"values": [{"type": "ValueError", "value": "boom", "stacktrace": {"frames": []}}]},
        "request": {
            "method": "POST",
            "url": f"https://api.selahcue.test/v1/accounts/reset?token={TOKEN}",
            "query_string": f"token={TOKEN}",
            "data": {"password": BODY, "email": EMAIL},
            "cookies": {"selahcue_account_session": COOKIE},
            "env": {"REMOTE_ADDR": IP, "SERVER_NAME": "web"},
            "headers": {
                "Authorization": AUTH,
                "Cookie": f"selahcue_account_session={COOKIE}",
                "X-Forwarded-For": IP,
                "X-SelahCue-Actor-Email": EMAIL,
                "User-Agent": "SelahCue/1.0 (useragentcanary)",
                "Content-Type": "application/json",
                "Host": "api.selahcue.test",
            },
        },
    }


def _settings_probe(extra_env: dict) -> dict:
    """Load the REAL settings in a fresh interpreter and report what Sentry looks like there."""
    env = {
        "PATH": os.environ.get("PATH", ""),
        "HOME": os.environ.get("HOME", ""),
        "SQL_DATABASE": ":memory:",
        "DJANGO_SETTINGS_MODULE": "selahcue_api.settings",
    }
    env.update(extra_env)
    code = (
        "import json, sys, django; django.setup(); from django.conf import settings;"
        "loaded = 'sentry_sdk' in sys.modules;"
        "active = loaded and sys.modules['sentry_sdk'].get_client().is_active();"
        "opts = sys.modules['sentry_sdk'].get_client().options if active else {};"
        "print(json.dumps({'enabled': settings.SENTRY_ENABLED, 'imported': loaded, 'active': active,"
        " 'environment': opts.get('environment'), 'release': opts.get('release'),"
        " 'pii': opts.get('send_default_pii'), 'traces': opts.get('traces_sample_rate'),"
        " 'hook': getattr(opts.get('before_send'), '__qualname__', None)}))"
    )
    done = subprocess.run(
        [sys.executable, "-c", code], cwd=API_DIR, env=env, capture_output=True, text=True, timeout=60
    )
    assert done.returncode == 0, done.stderr
    return json.loads(done.stdout.strip().splitlines()[-1])


# --- 1 and 2: initialisation ------------------------------------------------------------------


def test_settings_without_a_dsn_never_import_or_initialise_the_sdk():
    probe = _settings_probe({})
    assert probe == {
        "enabled": False,
        "imported": False,
        "active": False,
        "environment": None,
        "release": None,
        "pii": None,
        "traces": None,
        "hook": None,
    }


def test_a_blank_dsn_counts_as_unset():
    assert _settings_probe({"SENTRY_DSN": "   "})["imported"] is False


def test_settings_with_a_dsn_initialise_the_sdk_with_the_scrubbing_options():
    # `.invalid` can never resolve, and loading settings captures nothing, so nothing is sent.
    probe = _settings_probe(
        {"SENTRY_DSN": "https://publickey@o0.ingest.example.invalid/1", "ENVIRONMENT": "dev"}
    )
    assert probe["enabled"] is True and probe["active"] is True
    assert probe["environment"] == "dev", "SENTRY_ENVIRONMENT must default to ENVIRONMENT"
    assert probe["release"].startswith("selahcue-api@")
    assert probe["pii"] is False
    assert probe["traces"] == 0.0
    assert probe["hook"] == "scrub_event"


def test_sentry_environment_and_release_override_the_defaults():
    probe = _settings_probe(
        {
            "SENTRY_DSN": "https://publickey@o0.ingest.example.invalid/1",
            "SENTRY_ENVIRONMENT": "staging-eu",
            "SENTRY_RELEASE": "selahcue-api@abc1234",
        }
    )
    assert (probe["environment"], probe["release"]) == ("staging-eu", "selahcue-api@abc1234")


@pytest.mark.parametrize("dsn", ["", "  ", None])
def test_init_is_skipped_when_the_dsn_is_empty(dsn):
    calls = []
    assert init_sentry(dsn, environment="prod", release="r", _init=lambda **kw: calls.append(kw)) is False
    assert calls == []


def test_init_passes_the_privacy_options():
    calls = []
    assert init_sentry(" https://k@h.invalid/1 ", environment="prod", release="r1", _init=lambda **kw: calls.append(kw))
    assert len(calls) == 1
    opts = calls[0]
    assert opts == sentry_options("https://k@h.invalid/1", environment="prod", release="r1")
    assert opts["send_default_pii"] is False
    assert opts["include_local_variables"] is False
    assert opts["max_request_body_size"] == "never"
    assert opts["traces_sample_rate"] == 0.0
    assert opts["before_send"] is scrub_event
    assert (opts["environment"], opts["release"]) == ("prod", "r1")


# --- 3: the scrubber, one category at a time --------------------------------------------------


def _scrubbed_request_event() -> tuple[dict, str]:
    out = scrub_event(_request_event(), {})
    return out, _dump(out)


def test_positive_control_useful_request_fields_survive():
    out, _ = _scrubbed_request_event()
    assert out["request"]["method"] == "POST"
    assert out["request"]["url"] == "https://api.selahcue.test/v1/accounts/reset"
    assert out["request"]["headers"] == {"Content-Type": "application/json", "Host": "api.selahcue.test"}
    assert out["exception"]["values"][0]["type"] == "ValueError"


def test_request_body_is_removed():
    out, text = _scrubbed_request_event()
    assert "data" not in out["request"]
    assert BODY not in text


def test_cookies_are_removed():
    out, text = _scrubbed_request_event()
    assert "cookies" not in out["request"]
    assert COOKIE not in text


def test_auth_and_identifying_headers_are_removed():
    _, text = _scrubbed_request_event()
    for canary in ("authcanary-token", "Authorization", "X-SelahCue-Actor-Email", "useragentcanary", "X-Forwarded-For"):
        assert canary not in text, canary


def test_query_strings_are_removed_everywhere():
    out, text = _scrubbed_request_event()
    assert "query_string" not in out["request"]
    assert TOKEN not in text
    # ... and inside free text: a log line or exception message quoting a reset link.
    event = {
        "logentry": {"message": f"reset failed for /reset?token={TOKEN}&uid=7"},
        "breadcrumbs": {"values": [{"category": "httplib", "data": {"url": f"https://x.test/v?token={TOKEN}"}}]},
    }
    scrubbed = scrub_event(event, {})
    assert TOKEN not in _dump(scrubbed)
    assert scrubbed["logentry"]["message"] == "reset failed for /reset?[Filtered]"


def test_user_ip_addresses_are_removed():
    event = _request_event()
    event["user"] = {"ip_address": IP, "id": "42"}
    event["exception"]["values"][0]["value"] = f"refused connection from {IP}"
    out = scrub_event(event, {})
    text = _dump(out)
    assert "user" not in out
    assert "env" not in out["request"]
    assert IP not in text
    assert out["exception"]["values"][0]["value"] == "refused connection from [ip]"


def test_emails_are_removed():
    event = {
        "user": {"email": EMAIL},
        "exception": {"values": [{"type": "IntegrityError", "value": f"duplicate key (email)=({EMAIL})"}]},
        "logentry": {"message": "login failed for %s", "params": [EMAIL]},
        "breadcrumbs": {"values": [{"message": f"sent verification to {EMAIL}"}]},
        "extra": {"note": EMAIL},
    }
    out = scrub_event(event, {})
    assert EMAIL not in _dump(out)
    assert "example-church.org" not in _dump(out)
    assert out["exception"]["values"][0]["value"] == "duplicate key (email)=([email])"


def test_frame_local_variables_are_removed():
    event = {
        "exception": {
            "values": [
                {
                    "type": "KeyError",
                    "stacktrace": {"frames": [{"function": "login", "lineno": 3, "vars": {"password": BODY}}]},
                }
            ]
        },
        "threads": {"values": [{"stacktrace": {"frames": [{"function": "run", "vars": {"key": BODY}}]}}]},
    }
    out = scrub_event(event, {})
    assert BODY not in _dump(out)
    assert out["exception"]["values"][0]["stacktrace"]["frames"][0]["function"] == "login"


def test_celery_task_arguments_are_removed():
    event = {"extra": {"celery-job": {"task_name": "accounts.send_email", "args": [EMAIL], "kwargs": {"body": BODY}}}}
    out = scrub_event(event, {})
    assert out["extra"]["celery-job"] == {"task_name": "accounts.send_email"}


# --- review round 1 (H1, M4) -----------------------------------------------------------------

# The exact string docs/ops/DEPLOYMENT.md section 6e's staging check sends, and what it must
# read as in Sentry. If either changes, change the runbook too.
RUNBOOK_MESSAGE = "staging sentry check reset?token=abc for a@b.example from 203.0.113.9"
RUNBOOK_EXPECTED = "staging sentry check reset?[Filtered] for [email] from [ip]"


def test_the_staging_runbook_message_is_scrubbed_exactly_as_documented():
    assert scrub_text(RUNBOOK_MESSAGE) == RUNBOOK_EXPECTED
    runbook_path = API_DIR.parent.parent / "docs" / "ops" / "DEPLOYMENT.md"
    if not runbook_path.exists():  # the API Docker image ships no docs
        pytest.skip("docs/ops/DEPLOYMENT.md is not in this checkout")
    runbook = runbook_path.read_text()
    assert RUNBOOK_MESSAGE in runbook, "the runbook must send exactly this message"
    assert RUNBOOK_EXPECTED in runbook, "and promise exactly this result"


@pytest.mark.parametrize(
    ("text", "expected"),
    [
        ("reset?token=abc failed", "reset?[Filtered] failed"),
        ("GET /v1/verify?code=123&uid=9 500", "GET /v1/verify?[Filtered] 500"),
        ("bad link token=abc&sig=def", "bad link [Filtered]"),
        ("password=hunter2 rejected", "password=[Filtered] rejected"),
        ("reset_token=zz expired", "reset_token=[Filtered] expired"),
    ],
)
def test_queries_and_credential_pairs_are_removed_without_a_path(text, expected):
    assert scrub_text(text) == expected


def test_ordinary_text_with_question_marks_and_pairs_is_kept():
    for keep in ("is the cache up? yes", "user_id=5 retried", "keyboard=1", "at 10:30:45"):
        assert scrub_text(keep) == keep


@pytest.mark.parametrize(
    "address",
    ["2001:db8::7", "[2001:db8::1]:443", "fe80::1%eth0", "::1", "::ffff:203.0.113.9"],
)
def test_ipv6_addresses_are_removed(address):
    assert scrub_text(f"refused {address} again") == "refused [ip] again"


def test_http_breadcrumb_query_and_fragment_fields_are_removed():
    event = {
        "breadcrumbs": {
            "values": [
                {
                    "category": "httplib",
                    "data": {"url": "https://x.test/v", "method": "GET", "http.query": "secret=abc", "http.fragment": "frag-canary"},
                }
            ]
        }
    }
    data = scrub_event(event, {})["breadcrumbs"]["values"][0]["data"]
    assert data == {"url": "https://x.test/v", "method": "GET"}


def test_process_arguments_are_removed():
    event = {"extra": {"sys.argv": ["manage.py", "createsuperuser", f"--email={EMAIL}"], "kept": "yes"}}
    out = scrub_event(event, {})
    assert out["extra"] == {"kept": "yes"}


def test_server_name_and_unknown_request_keys_are_dropped():
    event = _request_event()
    event["server_name"] = "hostcanary"
    event["request"]["future_sdk_field"] = "futurecanary"
    text = _dump(scrub_event(event, {}))
    assert "hostcanary" not in text and "futurecanary" not in text


# --- 4: end to end through the real SDK -------------------------------------------------------


class _Capture(Transport):
    envelopes: list = []

    def capture_envelope(self, envelope):
        type(self).envelopes.append(envelope)


@pytest.fixture
def real_sdk():
    _Capture.envelopes = []
    yield
    sentry_sdk.get_client().close()
    sentry_sdk.get_global_scope().set_client(None)


def test_the_real_sdk_sends_only_the_scrubbed_event(real_sdk):
    assert init_sentry(
        "https://publickey@o0.ingest.example.invalid/1",
        environment="test",
        release="selahcue-api@test",
        _init=lambda **kw: sentry_sdk.init(transport=_Capture, **kw),
    )
    with sentry_sdk.new_scope() as scope:
        scope.set_user({"email": EMAIL, "ip_address": IP})
        try:
            raise RuntimeError(f"could not email {EMAIL} from {IP}")
        except RuntimeError as exc:
            sentry_sdk.capture_exception(exc)
    sentry_sdk.flush(timeout=5)
    events = [item.payload.json for env in _Capture.envelopes for item in env.items if item.type == "event"]
    assert len(events) == 1, "the real SDK did not deliver the event to the transport"
    text = _dump(events[0])
    assert "RuntimeError" in text, "positive control: the exception itself must still be reported"
    assert EMAIL not in text and IP not in text
    assert "user" not in events[0]
    assert events[0]["environment"] == "test" and events[0]["release"] == "selahcue-api@test"


def test_module_documents_the_privacy_copy_location():
    # The privacy policy cites the docs section; keep the pointer from the code to it alive.
    assert "DEPLOYMENT.md section 6e" in (error_reporting.__doc__ or "")
