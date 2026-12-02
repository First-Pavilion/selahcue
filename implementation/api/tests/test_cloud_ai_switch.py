"""The server-side cloud AI switch (17tnw2bmdc9, DEC-023).

Every test here opts out of conftest's "switch ON" default with
`cloud_ai_switch_default`, so the database starts with no switch row, the real production
default. Tests that need the switch in a given state set it through the audited writer.

Three layers:

- SQLite-runnable: the predicate and its precedence, the audited staff-only writer and its
  management command, the reservation choke point (notes and STT ledgers), `/v1/quota`, and
  two structural tripwires (one reservation create site; no notes route yet).
- PostgreSQL-only (like `test_cloud_grant_postgres.py`, which these reuse): the real STT
  admission orchestrator — refusal before provisioning, no reservation and no mint; refusal
  of renewals; a grant minted while the switch turned off is discarded; and the HTTP reply.
"""
from datetime import timedelta
import ast
import json
from pathlib import Path
from uuid import uuid4

import pytest
from django.core.management import call_command
from django.core.management.base import CommandError
from django.db import connection
from django.test import Client
from django.urls import get_resolver
from django.utils import timezone

from selahcue_api.apps.audit.models import AuditEvent
from selahcue_api.apps.devices import services as devices
from selahcue_api.apps.devices.models import DeviceToken
from selahcue_api.apps.providers import sessions
from selahcue_api.apps.providers.contracts import SttMintState
from selahcue_api.apps.providers.models import SttMintAttempt
from selahcue_api.apps.throttling.cloud import CloudBudgetDecision
from selahcue_api.apps.throttling.services import BudgetOutcome
from selahcue_api.apps.usage.cloud_ai import (
    AUDIT_ACTION, CloudAiState, SetCloudAiSwitchData, SwitchScope, cloud_ai_state, set_cloud_ai_switch,
)
from selahcue_api.apps.usage.contracts import ReservationRejected, SessionRequest
from selahcue_api.apps.usage.models import CloudAiGlobalSwitch, CloudAiOrgSwitch, UsageReservation, UsageWeek
from selahcue_api.apps.usage.services import reserve, reserve_notes_job
from selahcue_api.graphql.context import ActorContext, ActorKind, StaffPermission
from selahcue_api.graphql.errors import SafeAPIError
from selahcue_api.platform import cloud_views

import test_cloud_grant_postgres as grant
from provider_helpers import cold_provider_cache, provider_mounts  # noqa: F401  (fixtures)
from test_cloud_grant_postgres import live_org  # noqa: F401  (fixture; NOT its autouse real_postgresql)
from test_effective_org_plan import NOW, church, context, device, licence
from test_provider_observations import clock, usage_runtime  # noqa: F401  (fixtures)
from selahcue_api.apps.accounts.models import CustomerOrg
from test_provider_provisioning import admitted_pool  # noqa: F401  (fixture)

pytestmark = [pytest.mark.django_db, pytest.mark.cloud_ai_switch_default]

API_ROOT = Path(__file__).resolve().parents[1] / "selahcue_api"
DIGEST = "a" * 64
STAFF = ActorContext(kind=ActorKind.STAFF, actor_id="staff-ops-1",
                     staff_permissions=frozenset({StaffPermission.MANAGE_CLOUD_AI}))
REASON = "Beta cloud AI launch window."


def set_global(enabled):
    return set_cloud_ai_switch(STAFF, SetCloudAiSwitchData(SwitchScope.GLOBAL, enabled, REASON))


def set_org(org, enabled):
    return set_cloud_ai_switch(STAFF, SetCloudAiSwitchData(SwitchScope.ORG, enabled, REASON, org_id=org.pk))


def note_for(org):
    return reserve_notes_job(context(device(licence(org)), "notes"), uuid4(), DIGEST, NOW)


def stt_for(org):
    request = SessionRequest(uuid4(), "start", None, "new", False, "v1", "v1")
    return reserve(context(device(licence(org)), "stt"), request, NOW)


# --- The predicate and its precedence ------------------------------------------------------


def test_fresh_database_has_cloud_ai_off_for_everyone():
    """The production default: migrations create no switch row, and no row reads as OFF."""
    org = church()
    assert not CloudAiGlobalSwitch.objects.exists()
    assert not CloudAiOrgSwitch.objects.exists()
    assert cloud_ai_state(org.pk) is CloudAiState.GLOBAL_OFF


@pytest.mark.parametrize(("global_on", "org_row", "expected"), [
    (None, None, CloudAiState.GLOBAL_OFF),
    (False, None, CloudAiState.GLOBAL_OFF),
    (False, "inherit", CloudAiState.GLOBAL_OFF),   # no per-org force-on: global off wins
    (False, "off", CloudAiState.GLOBAL_OFF),
    (True, "off", CloudAiState.ORG_OFF),
    (True, "inherit", CloudAiState.ENABLED),
    (True, None, CloudAiState.ENABLED),            # positive control
])
def test_global_off_wins_and_org_can_only_take_cloud_ai_away(global_on, org_row, expected):
    org, bystander = church(), church()
    if global_on is not None:
        set_global(global_on)
    if org_row is not None:
        set_org(org, org_row == "inherit")
    assert cloud_ai_state(org.pk) is expected
    # An org row never leaks into another org.
    assert cloud_ai_state(bystander.pk) is (CloudAiState.ENABLED if global_on else CloudAiState.GLOBAL_OFF)


# --- The reservation choke point -----------------------------------------------------------


@pytest.mark.parametrize("reserve_for", [note_for, stt_for], ids=["notes", "stt"])
@pytest.mark.parametrize("switch", ["global_off", "org_off"])
def test_reservation_choke_point_refuses_every_meter_and_leaves_nothing(reserve_for, switch):
    org = church()
    if switch == "org_off":
        set_global(True)
        set_org(org, False)
    with pytest.raises(ReservationRejected) as error:
        reserve_for(org)
    assert error.value.code == "CLOUD_AI_DISABLED"
    # No reservation, and no week opened by the refused attempt either.
    assert not UsageReservation.objects.filter(org=org).exists()
    assert not UsageWeek.objects.filter(org=org).exists()


@pytest.mark.parametrize("reserve_for", [note_for, stt_for], ids=["notes", "stt"])
def test_reservation_choke_point_admits_when_both_switches_are_on(reserve_for):
    """Positive control: the refusal above is the switch, not a dead reservation path."""
    org = church()
    set_global(True)
    set_org(org, True)
    decision = reserve_for(org)
    assert UsageReservation.objects.filter(org=org, pk=decision.reservation_id).exists()


def test_a_choke_point_refusal_reaches_the_client_as_cloud_ai_disabled_not_internal():
    """If the switch turns off between the STT authority check and the reservation, the
    choke point's refusal must still reach the desktop as CLOUD_AI_DISABLED."""
    assert sessions._ledger_refusal(ReservationRejected("CLOUD_AI_DISABLED")).code == "CLOUD_AI_DISABLED"
    assert sessions._ledger_refusal(ReservationRejected("SOMETHING_ELSE")).code == "INTERNAL"  # control


def test_reservation_create_has_exactly_one_call_site_and_it_is_guarded():
    """Structural tripwire: a second `UsageReservation.objects.create` (or a bulk insert)
    anywhere in the API would be a way to reserve, and so to mint, around the switch."""
    sites = []
    for path in API_ROOT.rglob("*.py"):
        if "migrations" in path.parts:
            continue
        tree = ast.parse(path.read_text(), filename=str(path))
        for node in ast.walk(tree):
            if isinstance(node, ast.FunctionDef):
                for call in ast.walk(node):
                    if (
                        isinstance(call, ast.Call) and isinstance(call.func, ast.Attribute)
                        and call.func.attr in {"create", "bulk_create", "get_or_create", "update_or_create"}
                        and "UsageReservation" in ast.unparse(call.func.value)
                    ):
                        sites.append((path.relative_to(API_ROOT).as_posix(), node.name, node))
    assert [(file, name) for file, name, _ in sites] == [("apps/usage/services.py", "_reserve_from_snapshot")]
    body = ast.unparse(sites[0][2])
    assert body.index("cloud_ai_enabled(") < body.index("UsageReservation.objects.create(")


def test_no_notes_route_exists_until_it_is_wired_to_the_switch():
    """Tripwire for "any notes path is covered": there is no public notes route today
    (`PCFG_NOTES_RUNTIME_UNAVAILABLE`). The day one is added, this fails and asks for a test
    that it refuses with CLOUD_AI_DISABLED (its reservation already goes through the guarded
    choke point; its error mapping and quota status still need a decision)."""
    routes = []

    def walk(patterns, prefix=""):
        for pattern in patterns:
            if hasattr(pattern, "url_patterns"):
                walk(pattern.url_patterns, prefix + str(pattern.pattern))
            else:
                routes.append(prefix + str(pattern.pattern))

    walk(get_resolver().url_patterns)
    assert "v1/stt/session" in routes  # positive control: the walk sees the cloud routes
    assert not [route for route in routes if "note" in route.lower()]


# --- The audited, staff-only writer and its command ---------------------------------------


def test_global_switch_write_is_audited_with_actor_reason_and_before_after():
    result = set_global(True)
    row = CloudAiGlobalSwitch.objects.get()
    assert (row.enabled, row.changed_by_actor_id, row.reason) == (True, "staff-ops-1", REASON)
    event = AuditEvent.objects.get(pk=result.audit_event_id)
    assert (event.action, event.actor_kind, event.actor_id, event.reason) == (
        AUDIT_ACTION, "staff", "staff-ops-1", REASON,
    )
    assert (event.target_type, event.target_id, event.result) == ("CloudAiGlobalSwitch", "1", "SUCCESS")
    assert event.before == {"scope": "global", "enabled": False}
    assert event.after == {"scope": "global", "enabled": True}
    set_global(False)
    assert AuditEvent.objects.filter(action=AUDIT_ACTION).count() == 2
    assert AuditEvent.objects.filter(action=AUDIT_ACTION).latest("pk").before == {"scope": "global", "enabled": True}


def test_org_switch_write_is_audited_against_the_org():
    org = church()
    result = set_org(org, False)
    assert CloudAiOrgSwitch.objects.get(org=org).disabled is True
    event = AuditEvent.objects.get(pk=result.audit_event_id)
    assert (event.target_type, event.target_id, event.actor_id, event.reason) == (
        "CustomerOrg", str(org.pk), "staff-ops-1", REASON,
    )
    assert (event.before, event.after) == ({"scope": "org", "enabled": True}, {"scope": "org", "enabled": False})


@pytest.mark.parametrize(("actor", "code"), [
    (None, "UNAUTHENTICATED"),
    (ActorContext(kind=ActorKind.CUSTOMER, actor_id="pastor", org_id="1", role="ADMIN"), "PERMISSION_DENIED"),
    (ActorContext(kind=ActorKind.DEVICE, actor_id="device-1"), "PERMISSION_DENIED"),
    # Staff, but with another authority: switching cloud AI on is not an entitlement grant.
    (ActorContext(kind=ActorKind.STAFF, actor_id="staff-2",
                  staff_permissions=frozenset(set(StaffPermission) - {StaffPermission.MANAGE_CLOUD_AI})),
     "PERMISSION_DENIED"),
])
@pytest.mark.parametrize("scope", ["global", "org"])
def test_only_staff_with_manage_cloud_ai_can_flip_the_switch(actor, code, scope):
    org = church()
    data = (SetCloudAiSwitchData(SwitchScope.GLOBAL, True, REASON) if scope == "global"
            else SetCloudAiSwitchData(SwitchScope.ORG, False, REASON, org_id=org.pk))
    with pytest.raises(SafeAPIError) as error:
        set_cloud_ai_switch(actor, data)
    assert error.value.code.value == code
    assert not CloudAiGlobalSwitch.objects.exists() and not CloudAiOrgSwitch.objects.exists()
    assert not AuditEvent.objects.filter(action=AUDIT_ACTION).exists()
    # Positive control: the same request from the right staff actor succeeds.
    set_cloud_ai_switch(STAFF, data)
    assert AuditEvent.objects.filter(action=AUDIT_ACTION).count() == 1


@pytest.mark.parametrize("reason", ["", "   ", "short", "bad\x00reason here"])
def test_a_switch_change_without_a_real_reason_is_refused(reason):
    with pytest.raises(SafeAPIError) as error:
        set_cloud_ai_switch(STAFF, SetCloudAiSwitchData(SwitchScope.GLOBAL, True, reason))
    assert error.value.code.value == "VALIDATION_FAILED"
    assert not CloudAiGlobalSwitch.objects.exists()


def test_management_command_flips_global_and_org_and_audits_each(capsys):
    org = church()
    call_command("set_cloud_ai", "--global", "on", "--actor", "ops-1", "--reason", REASON)
    call_command("set_cloud_ai", "--org", org.slug, "off", "--actor", "ops-2", "--reason", "Abuse review INC-7.")
    assert cloud_ai_state(org.pk) is CloudAiState.ORG_OFF
    call_command("set_cloud_ai", "--org", str(org.pk), "inherit", "--actor", "ops-2", "--reason", "Review closed.")
    assert cloud_ai_state(org.pk) is CloudAiState.ENABLED
    events = list(AuditEvent.objects.filter(action=AUDIT_ACTION).order_by("pk")
                  .values_list("actor_id", "target_type", "source_surface"))
    assert events == [("ops-1", "CloudAiGlobalSwitch", "operator_cli"),
                      ("ops-2", "CustomerOrg", "operator_cli"), ("ops-2", "CustomerOrg", "operator_cli")]
    call_command("set_cloud_ai", "--show")
    assert "global: on" in capsys.readouterr().out


def test_show_is_the_release_evidence_global_state_and_every_org_override(capsys):
    """`--show` is what DEPLOYMENT.md tells the release operator to keep for the publisher's
    `cloud-ai-server-disabled` gate: it must say the global state and list each org off."""
    call_command("set_cloud_ai", "--show")
    assert capsys.readouterr().out.splitlines() == ["global: off (never set)", "orgs switched off: 0"]
    off, back_on = church(), church()
    set_global(False)
    set_org(off, False)
    set_org(back_on, False)
    set_org(back_on, True)
    call_command("set_cloud_ai", "--show")
    lines = capsys.readouterr().out.splitlines()
    assert lines[0].startswith("global: off (changed ") and lines[0].endswith(f"by staff-ops-1: {REASON})")
    assert lines[1] == "orgs switched off: 1"
    assert lines[2].startswith(f"  {off.slug} ({off.pk}) changed ") and len(lines) == 3
    assert not AuditEvent.objects.filter(action=AUDIT_ACTION).exclude(actor_id="staff-ops-1").exists()


@pytest.mark.parametrize("argv", [
    ["--global", "on", "--reason", REASON],                       # no actor
    ["--global", "on", "--actor", "ops-1"],                       # no reason
    ["--org", "no-such-church", "off", "--actor", "ops-1", "--reason", REASON],
])
def test_management_command_refuses_without_actor_reason_or_org(argv):
    with pytest.raises(CommandError):
        call_command("set_cloud_ai", *argv)
    assert not CloudAiGlobalSwitch.objects.exists() and not CloudAiOrgSwitch.objects.exists()
    assert not AuditEvent.objects.filter(action=AUDIT_ACTION).exists()


# --- /v1/quota reports the state instead of an allowance -----------------------------------


def live_token(org):
    """A device token valid at the real clock (the view authenticates with timezone.now())."""
    install = device(licence(org, length=3650))
    raw = f"synthetic-{uuid4().hex}"
    DeviceToken.objects.create(
        device=install, token_prefix="fixture", token_suffix="test", masked_token="fixture...test",
        token_hash="synthetic", token_fingerprint=devices._fingerprint(raw),
        issued_at=timezone.now() - timedelta(hours=1), expires_at=timezone.now() + timedelta(days=1),
    )
    return raw


@pytest.fixture
def quota_budget(monkeypatch):
    monkeypatch.setattr(cloud_views, "evaluate_cloud_budget",
                        lambda **_: CloudBudgetDecision(BudgetOutcome.ALLOWED, None))


def get_quota(raw):
    reply = Client().get("/v1/quota", headers={"Authorization": f"Bearer {raw}"})
    assert reply.status_code == 200 and reply["Cache-Control"] == "no-store"
    return reply.json()


@pytest.mark.parametrize("switch", ["global_off", "org_off"])
def test_quota_reports_cloud_ai_disabled_not_an_allowance(quota_budget, switch):
    org = church()
    if switch == "org_off":
        set_global(True)
        set_org(org, False)
    body = get_quota(live_token(org))
    for meter in ("stt", "notes"):
        assert body[meter]["status"] == "cloud_ai_disabled"
        assert body[meter]["remaining"] == 0
        assert body[meter]["limit"] > 0  # the plan's real figure is still reported
    assert body["policies"] == {"stt": None, "notes": None}


def test_quota_reports_the_allowance_when_cloud_ai_is_on(quota_budget):
    """Positive control for the test above."""
    org = church()
    set_global(True)
    body = get_quota(live_token(org))
    assert body["stt"]["status"] != "cloud_ai_disabled" and body["notes"]["status"] != "cloud_ai_disabled"
    assert body["stt"]["remaining"] == body["stt"]["limit"] > 0


# --- PostgreSQL: the real STT admission orchestrator ---------------------------------------


#
# Reuses test_cloud_grant_postgres's fixture and fakes (a fake mint, a current readiness
# reader, an always-allowed rate limiter), so the orchestrator under test is the real one.


def _pg_only():
    if connection.vendor != "postgresql":
        pytest.skip("PostgreSQL is required for STT admission locking (as test_cloud_grant_postgres.py)")


def _forbid(name):
    def forbidden(*args, **kwargs):
        pytest.fail(f"{name} ran while cloud AI was switched off")
    return forbidden


def _switch_off(org, how):
    if how == "global_off":
        set_global(False)
    else:
        set_global(True)
        set_org(org, False)


@pytest.mark.django_db(transaction=True)
@pytest.mark.parametrize("how", ["global_off", "org_off"])
def test_stt_start_refuses_with_no_reservation_no_mint_and_an_audit_row(live_org, how):
    _pg_only()
    org, _, token, _, _ = live_org()
    _switch_off(org, how)
    request = grant.command()
    assert grant.submit(token, request, grant.deps(mint=_forbid("mint"))) == "CLOUD_AI_DISABLED"
    assert not UsageReservation.objects.filter(org=org).exists()
    assert not SttMintAttempt.objects.filter(reservation__org=org).exists()
    event = grant.audits(request).get()
    assert (event.result, event.reason, event.after["reservation_id"]) == ("DENIED", "CLOUD_AI_DISABLED", None)


@pytest.mark.django_db(transaction=True)
def test_stt_start_is_admitted_with_a_credential_when_both_switches_are_on(live_org):
    """Positive control: same fixture and fakes, switches on, a minted grant comes back."""
    _pg_only()
    org, _, token, _, _ = live_org()
    set_global(True)
    set_org(org, True)
    result, reply = sessions._issue_stt_session(token, grant.command(), grant.deps())
    assert result.grant is not None and b'"provider"' in reply.content
    assert UsageReservation.objects.filter(org=org, state="ISSUED").count() == 1


@pytest.mark.django_db(transaction=True)
@pytest.mark.parametrize("how", ["global_off", "org_off"])
def test_stt_start_never_provisions_a_provider_project_while_off(how, monkeypatch, admitted_pool):
    """An org with no provider mapping yet. With the switch on, admission reaches
    provisioning (control); with it off, provisioning is never called."""
    _pg_only()
    org = church()
    token, _ = grant.token_for(device(licence(org)))
    set_global(True)
    reached = []
    real = sessions.ensure_provider_ready

    def counted(*args, **kwargs):
        reached.append(1)
        return real(*args, **kwargs)

    monkeypatch.setattr(sessions, "ensure_provider_ready", counted)
    assert grant.submit(token, grant.command(), grant.deps()) == "PROVIDER_PROVISIONING"
    assert reached == [1]
    _switch_off(org, how)
    monkeypatch.setattr(sessions, "ensure_provider_ready", _forbid("provisioning"))
    assert grant.submit(token, grant.command(), grant.deps()) == "CLOUD_AI_DISABLED"


@pytest.mark.django_db(transaction=True)
@pytest.mark.parametrize("how", ["global_off", "org_off"])
def test_renewal_is_refused_once_cloud_ai_is_switched_off(live_org, how):
    _pg_only()
    org, _, token, _, _ = live_org()
    set_global(True)
    first, _ = sessions._issue_stt_session(token, grant.command(), grant.deps())
    renewal = grant.command(first.decision.reservation_id)
    later = grant.deps(clock=lambda: NOW + timedelta(seconds=250))
    _switch_off(org, how)
    assert grant.submit(token, renewal, later) == "CLOUD_AI_DISABLED"
    assert UsageReservation.objects.filter(org=org).count() == 1


@pytest.mark.django_db(transaction=True)
def test_renewal_is_admitted_while_cloud_ai_stays_on(live_org):
    """Positive control for the renewal refusal above."""
    _pg_only()
    org, _, token, _, _ = live_org()
    set_global(True)
    first, _ = sessions._issue_stt_session(token, grant.command(), grant.deps())
    renewal = grant.command(first.decision.reservation_id)
    result, _ = sessions._issue_stt_session(token, renewal, grant.deps(clock=lambda: NOW + timedelta(seconds=250)))
    assert result.decision.authorized_from == first.decision.authorized_until
    assert UsageReservation.objects.filter(org=org).count() == 2


@pytest.mark.django_db(transaction=True)
@pytest.mark.parametrize("how", ["global_off", "org_off"])
def test_a_grant_minted_while_the_switch_turns_off_is_discarded_not_sent(live_org, how):
    _pg_only()
    org, _, token, _, _ = live_org()
    set_global(True)

    def mint_then_switch_off(*args, dispatch, **kwargs):
        receipt = grant.granted(*args, dispatch=dispatch, **kwargs)
        _switch_off(org, how)
        return receipt

    request = grant.command()
    assert grant.submit(token, request, grant.deps(mint_then_switch_off)) == "CLOUD_AI_DISABLED"
    attempt = SttMintAttempt.objects.get(reservation__org=org)
    assert attempt.state == SttMintState.DISCARDED
    assert attempt.reservation.state == "RESERVED" and attempt.reservation.issued_at is None
    assert attempt.audit_event.reason == "CLOUD_AI_DISABLED"


@pytest.mark.django_db(transaction=True)
def test_http_stt_session_replies_403_cloud_ai_disabled(live_org, monkeypatch):
    """The view's own reply, authenticated at the real clock (the fixture's token is dated)."""
    _pg_only()
    _, key, token, _, _ = live_org()
    key.expires_at = timezone.now() + timedelta(days=30)
    key.save(update_fields=["expires_at"])
    raw = f"synthetic-{uuid4().hex}"
    DeviceToken.objects.filter(pk=token.pk).update(status="REVOKED")
    DeviceToken.objects.create(
        device=token.device, token_prefix="fixture", token_suffix="test", masked_token="fixture...test",
        token_hash="synthetic", token_fingerprint=devices._fingerprint(raw),
        issued_at=timezone.now() - timedelta(hours=1), expires_at=timezone.now() + timedelta(days=1),
    )
    monkeypatch.setattr(sessions, "evaluate_cloud_budget",
                        lambda **_: CloudBudgetDecision(BudgetOutcome.ALLOWED, None))

    def post():
        return Client().post("/v1/stt/session", json.dumps(grant.wire(grant.command())),
                             content_type="application/json", headers={"Authorization": f"Bearer {raw}"})

    reply = post()
    # 403 like POLICY_DENIED, never a 5xx: off is the launch default, not an outage.
    assert (reply.status_code, reply["Cache-Control"]) == (403, "no-store")
    assert reply.json() == {
        "error": {"code": "CLOUD_AI_DISABLED", "message": "Cloud transcription is switched off for now."},
        "surface": "desktop", "operation": "stt_session",
    }
    # Control: switched on, the same request gets past the switch; the default readiness
    # reader has no usage coverage, so admission then stops at RECONCILIATION_PENDING.
    set_global(True)
    assert post().json()["error"]["code"] == "RECONCILIATION_PENDING"


# --- Provisioning honours the switch (PR #481 review, M1) ----------------------------------


@pytest.mark.django_db(transaction=True)
@pytest.mark.parametrize("how", ["global_off", "org_off"])
def test_ensure_provider_ready_refuses_inside_its_transaction_and_queues_no_demand(admitted_pool, how):
    """An admission that passed the switch just before it turned off reaches provisioning;
    the check inside `ensure_provider_ready`'s transaction stops it creating a demand."""
    _pg_only()
    from selahcue_api.apps.providers.models import ProvisioningDemand
    from selahcue_api.apps.providers.provisioning import ensure_provider_ready
    from selahcue_api.apps.usage.cloud_ai import CloudAiSwitchedOff
    from test_provider_provisioning import NOW as PNOW, make_demand

    ctx, token = make_demand()
    org = CustomerOrg.objects.get(pk=ctx.org_id)
    _switch_off(org, how)
    with pytest.raises(CloudAiSwitchedOff):
        ensure_provider_ready(ctx, authenticated_token_id=token.pk, clock=lambda: PNOW)
    assert not ProvisioningDemand.objects.filter(org=org).exists()
    # Control: switched on, the same call queues a demand.
    set_global(True)
    set_org(org, True)
    ensure_provider_ready(ctx, authenticated_token_id=token.pk, clock=lambda: PNOW)
    assert ProvisioningDemand.objects.filter(org=org).count() == 1


@pytest.mark.django_db(transaction=True)
def test_a_switch_off_racing_admission_into_provisioning_reaches_the_client_as_cloud_ai_disabled(
    admitted_pool, monkeypatch,
):
    """The admission passed the switch, then it turned off before provisioning ran (the
    `_provision` call sits outside the admission transaction). The device must get
    CLOUD_AI_DISABLED, with a DENIED audit row and no demand."""
    _pg_only()
    from selahcue_api.apps.providers.models import ProvisioningDemand

    org = church()
    token, _ = grant.token_for(device(licence(org)))
    set_global(True)
    real = sessions.ensure_provider_ready

    def switch_off_first(*args, **kwargs):
        set_global(False)
        return real(*args, **kwargs)

    monkeypatch.setattr(sessions, "ensure_provider_ready", switch_off_first)
    request = grant.command()
    assert grant.submit(token, request, grant.deps()) == "CLOUD_AI_DISABLED"
    assert not ProvisioningDemand.objects.filter(org=org).exists()
    assert grant.audits(request).get().reason == "CLOUD_AI_DISABLED"


@pytest.mark.django_db(transaction=True)
@pytest.mark.parametrize("how", ["global_off", "org_off"])
def test_a_demand_queued_while_on_provisions_nothing_after_the_switch_turns_off(
    admitted_pool, provider_mounts, monkeypatch, how,
):
    """The worker path: a demand queued while cloud AI was on, then the switch turns off, then
    the Celery provisioning task runs. It must not create a Deepgram key; the chain is deferred
    and resumes when the switch is on again (control)."""
    _pg_only()
    from selahcue_api.apps.providers.adapters import deepgram_admin
    from selahcue_api.apps.providers.adapters.contracts import Created
    from selahcue_api.apps.providers.bootstrap import initialize_provider_runtime
    from selahcue_api.apps.providers.contracts import ProviderPartialIdentity, SecretBytes
    from selahcue_api.apps.providers.models import ProviderCredential
    from selahcue_api.apps.providers.provisioning import ensure_provider_ready, provision_mapping
    from test_provider_provisioning import NOW as PNOW, make_demand

    set_global(True)
    ctx, token = make_demand()
    org = CustomerOrg.objects.get(pk=ctx.org_id)
    pending = ensure_provider_ready(ctx, authenticated_token_id=token.pk, clock=lambda: PNOW)
    provider_mounts("provisioner", capable=True, stt=True, provisioning=True)
    initialize_provider_runtime(entrypoint="operator")
    created = []

    def create(request, credential):
        created.append(request.operation)
        return Created(ProviderPartialIdentity(request.scope, request.project_id, None, "ready-key"),
                       SecretBytes(b"never-store-plaintext"), None, "test-receipt", PNOW)

    monkeypatch.setattr(deepgram_admin, "mutate", create)
    _switch_off(org, how)
    assert provision_mapping(pending.mapping_id, clock=lambda: PNOW).state == "QUEUED"
    assert created == []
    assert not ProviderCredential.objects.get(pk=pending.mapping_id).external_api_key_id
    # Control: switched back on, the next poll creates the key.
    set_global(True)
    set_org(org, True)
    assert provision_mapping(pending.mapping_id, clock=lambda: PNOW + timedelta(seconds=10)).state == "READY"
    assert len(created) == 1


@pytest.mark.django_db(transaction=True)
def test_no_replacement_is_allocated_while_cloud_ai_is_off(admitted_pool, provider_mounts, monkeypatch):
    """`_replacement`: a chain waiting for capacity after a failed key allocates no
    replacement (a new provider claim) while the switch is off; it does once it is on."""
    _pg_only()
    from selahcue_api.apps.providers.adapters import deepgram_admin
    from selahcue_api.apps.providers.adapters.contracts import CleanupConfirmed, Created
    from selahcue_api.apps.providers.bootstrap import initialize_provider_runtime
    from selahcue_api.apps.providers.contracts import AdminOperation, ProviderPartialIdentity
    from selahcue_api.apps.providers.models import ProviderResourceClaim
    from selahcue_api.apps.providers.provisioning import ensure_provider_ready, provision_mapping
    from test_provider_provisioning import NOW as PNOW, make_demand

    set_global(True)
    ctx, token = make_demand()
    original = ensure_provider_ready(ctx, authenticated_token_id=token.pk, clock=lambda: PNOW).mapping_id
    provider_mounts("provisioner", capable=True, stt=True, provisioning=True)
    initialize_provider_runtime(entrypoint="operator")

    def response(request, credential):
        identity = ProviderPartialIdentity(request.scope, request.project_id, None,
                                           request.api_key_id or f"key-{request.mapping_id}")
        if request.operation == AdminOperation.DG_CREATE_KEY:
            return Created(identity, None, PNOW + timedelta(days=1), "known-key-receipt", PNOW)
        return CleanupConfirmed(identity, "confirmed-delete-receipt")

    monkeypatch.setattr(deepgram_admin, "mutate", response)
    # The same sequence as test_provider_provisioning's replacement test, up to WAITING_CAPACITY.
    for delay, expected in ((0, "RECOVERY_REQUIRED"), (5, "RECOVERY_REQUIRED"), (6, "WAITING_CAPACITY")):
        assert provision_mapping(original, clock=lambda: PNOW + timedelta(seconds=delay)).state == expected
    set_global(False)
    result = provision_mapping(original, clock=lambda: PNOW + timedelta(seconds=7))
    assert (result.state, result.mapping_id) == ("WAITING_CAPACITY", original)
    assert ProviderResourceClaim.objects.count() == 1
    set_global(True)  # control
    result = provision_mapping(original, clock=lambda: PNOW + timedelta(seconds=13))
    assert result.state == "QUEUED" and result.mapping_id != original
    assert ProviderResourceClaim.objects.count() == 2


# --- The switch write serialises with in-flight decisions (PR #481 review, L2) -------------


@pytest.mark.django_db(transaction=True)
def test_switching_off_waits_for_a_decision_that_already_read_on():
    """A decision transaction that read ON holds FOR SHARE on the global row until it
    commits, and `set_cloud_ai_switch` (FOR UPDATE) waits for it. So when `--global off`
    returns, nothing that saw ON is still in flight."""
    _pg_only()
    from concurrent.futures import ThreadPoolExecutor, TimeoutError as FutureTimeout
    from threading import Event

    from django.db import connections, transaction

    org = church()
    set_global(True)
    reading, release = Event(), Event()

    def decision():
        try:
            with transaction.atomic():
                state = cloud_ai_state(org.pk)
                reading.set()
                assert release.wait(10)
                return state
        finally:
            connections.close_all()

    def switch_off():
        try:
            return set_global(False)
        finally:
            connections.close_all()

    with ThreadPoolExecutor(max_workers=2) as pool:
        in_flight = pool.submit(decision)
        assert reading.wait(5)
        flip = pool.submit(switch_off)
        try:
            with pytest.raises(FutureTimeout):
                flip.result(timeout=1)  # blocked behind the share lock
        finally:
            release.set()
        assert in_flight.result(timeout=10) is CloudAiState.ENABLED
        flip.result(timeout=10)
    assert cloud_ai_state(org.pk) is CloudAiState.GLOBAL_OFF


# --- Off never strands usage that was admitted while on (PR #481 review, L3) ---------------


def test_issued_stt_and_notes_still_settle_release_and_reconcile_while_off(usage_runtime, clock):
    from django.db import transaction

    from provider_helpers import DEEPGRAM, identity
    from selahcue_api.apps.usage.contracts import UTCInterval
    from selahcue_api.apps.usage.reconciliation import reconcile_org, settlement_floor
    from selahcue_api.apps.usage.services import release_notes_failure, settle_notes_success
    from test_provider_observations import NOW as RNOW, begin_scan
    from test_provider_reservation_binding import active_mapping
    from test_usage_reconciliation import MONDAY, observed, reserve_stt, set_issued

    org = church()
    install = device(licence(org, "PRO"))  # two notes: FREE allows one a week
    mapping = active_mapping(org, identity(key="switch-off-settles"))
    set_global(True)
    at = RNOW - timedelta(minutes=30)
    issued = reserve_stt(install, mapping.mapping_id, at)
    set_issued(issued, at, minted=at + timedelta(seconds=30))
    settled_note = reserve_notes_job(context(install, "notes", at), uuid4(), DIGEST, at)
    released_note = reserve_notes_job(context(install, "notes", at), uuid4(), DIGEST, at)

    set_global(False)
    with transaction.atomic():
        settle_notes_success(settled_note.reservation_id, at)
    release_notes_failure(released_note.reservation_id, at)
    floor = settlement_floor(issued)
    usage_runtime()
    clock.value = floor
    scan = begin_scan(DEEPGRAM, interval=UTCInterval(MONDAY, floor), start=clock())
    observed(scan, [], clock())
    assert reconcile_org(org.pk, clock(), clock=clock).settled_reservations == (issued.pk,)
    states = dict(UsageReservation.objects.filter(org=org).values_list("pk", "state"))
    assert states == {issued.pk: "SETTLED", settled_note.reservation_id: "SETTLED",
                      released_note.reservation_id: "RELEASED"}
    assert cloud_ai_state(org.pk) is CloudAiState.GLOBAL_OFF


def test_actor_with_a_control_character_is_refused_before_any_write():
    for actor_id in ("ops\x1b[2J", "ops\nfake line", " ops"):
        actor = ActorContext(kind=ActorKind.STAFF, actor_id=actor_id,
                             staff_permissions=frozenset({StaffPermission.MANAGE_CLOUD_AI}))
        with pytest.raises(SafeAPIError):
            set_cloud_ai_switch(actor, SetCloudAiSwitchData(SwitchScope.GLOBAL, True, REASON))
    assert not CloudAiGlobalSwitch.objects.exists()
    assert not AuditEvent.objects.filter(action=AUDIT_ACTION).exists()


def test_org_change_output_says_inherit_not_on(capsys):
    org = church()
    call_command("set_cloud_ai", "--org", str(org.pk), "off", "--actor", "ops-1", "--reason", REASON)
    assert ": inherit -> off (audit event" in capsys.readouterr().out
    call_command("set_cloud_ai", "--global", "on", "--actor", "ops-1", "--reason", REASON)
    assert ": off -> on (audit event" in capsys.readouterr().out
