"""The device-auth plan read: cheap, and provably the same decision as `_select_org_plan`.

17tnw2bhkd2 follow-ups from the four-reviewer gate. During the beta, devices 2 to 10 sit past
the key's own limit of 1, so every authenticated request needs the church's plan allowance.
The full `_select_org_plan` costs about five statements plus a savepoint; the auth path only
needs the plan of the winning staff GRANT, if one beats the licence's base plan.
"""

from datetime import UTC, datetime, timedelta

import pytest
from django.db import DatabaseError, connection
from django.test.utils import CaptureQueriesContext

from licensing_test_support import issue_key, seat_plan, seed_org
from selahcue_api.apps.catalogue.models import (
    LicensePlanAssignment, OrgPlanGrant, PlanScopeAlias,
)
from selahcue_api.apps.catalogue.org_plans import _select_org_plan, _staff_grant_plan
from selahcue_api.apps.devices import limits
from selahcue_api.apps.license_keys.models import AppLicenseKey, LicenseKeyStatus

pytestmark = pytest.mark.django_db
NOW = datetime(2027, 3, 1, 12, tzinfo=UTC)


def reference(org_id, at):
    """What the full selection says: the plan, only when it won through a staff grant."""
    plan, source, _ends = _select_org_plan(org_id, at)
    return plan if plan is not None and source == "staff_grant" else None


def grant(org, plan, *, starts=-5, ends=+5, ended=None):
    return OrgPlanGrant.objects.create(
        org=org, plan=plan, starts_at=NOW + timedelta(days=starts),
        ends_at=NOW + timedelta(days=ends),
        ended_at=None if ended is None else NOW + timedelta(days=ended),
        granted_by_actor_id="staff_ops_1", reason="Equivalence fixture grant",
    )


def key_on(org, plan, tag, *, starts=-1, ends=30):
    result = issue_key(
        org, tag=tag, plan_code=plan.code,
        starts_at=NOW + timedelta(days=starts), expires_at=NOW + timedelta(days=ends),
    )
    return result.license_key


def build_world(scenario):
    """One org per scenario. Returns the org."""
    org = seed_org(scenario)
    low, mid, high = seat_plan(f"{scenario}-lo", 1), seat_plan(f"{scenario}-mid", 5), seat_plan(
        f"{scenario}-hi", 20,
    )
    if scenario == "no_grant":
        key_on(org, low, scenario)
    elif scenario == "grant_beats_base":
        key_on(org, low, scenario)
        grant(org, high)
    elif scenario == "grant_below_base":
        key_on(org, high, scenario)
        grant(org, low)
    elif scenario == "grant_equals_base":
        key_on(org, mid, scenario)
        grant(org, mid)
    elif scenario == "an_expired_high_key_and_a_valid_low_key":
        # An org holds one VALID licence at a time; an old one on a higher plan has lapsed, so
        # the base is the valid key's plan, not the lapsed key's.
        key_on(org, high, scenario + "-old", starts=-60, ends=-10)
        key_on(org, low, scenario + "-new")
        grant(org, mid)
    elif scenario == "an_expired_low_key_and_a_valid_high_key":
        key_on(org, low, scenario + "-old", starts=-60, ends=-10)
        key_on(org, high, scenario + "-new")
        grant(org, mid)
    elif scenario == "no_eligible_key":
        key = key_on(org, high, scenario)
        AppLicenseKey.objects.filter(pk=key.pk).update(
            status=LicenseKeyStatus.SUSPENDED, prior_status=LicenseKeyStatus.ISSUED,
        )
        grant(org, low)  # base falls to the fallback plan, which any real plan outranks
    elif scenario == "no_key_at_all":
        grant(org, low)
    elif scenario == "grant_ended_early":
        key_on(org, low, scenario)
        grant(org, high, ended=-1)
    elif scenario == "grant_expired":
        key_on(org, low, scenario)
        grant(org, high, starts=-9, ends=-1)
    elif scenario == "grant_not_started":
        key_on(org, low, scenario)
        grant(org, high, starts=1, ends=9)
    elif scenario == "two_grants_highest_rank_wins":
        key_on(org, low, scenario)
        grant(org, mid)
        grant(org, high)
    elif scenario == "two_grants_same_plan_later_start":
        key_on(org, low, scenario)
        grant(org, high, starts=-5)
        grant(org, high, starts=-2)
    elif scenario == "alias_base_outranks_grant":
        key = key_on(org, low, scenario)
        LicensePlanAssignment.objects.filter(license_key=key).delete()
        AppLicenseKey.objects.filter(pk=key.pk).update(feature_scope="ALIASED")
        PlanScopeAlias.objects.create(feature_scope="ALIASED", plan=high)
        grant(org, mid)
    elif scenario == "alias_base_below_grant":
        key = key_on(org, high, scenario)
        LicensePlanAssignment.objects.filter(license_key=key).delete()
        AppLicenseKey.objects.filter(pk=key.pk).update(feature_scope="ALIASED2")
        PlanScopeAlias.objects.create(feature_scope="ALIASED2", plan=low)
        grant(org, mid)
    elif scenario == "no_assignment_no_alias_uses_fallback":
        key = key_on(org, high, scenario)
        LicensePlanAssignment.objects.filter(license_key=key).delete()
        AppLicenseKey.objects.filter(pk=key.pk).update(feature_scope="NOSUCHSCOPE")
        grant(org, low)
    elif scenario == "scope_needing_python_normalisation":
        # " aliased3 " only matches the alias after Python's strip().upper(); the fast path
        # must not guess, it must defer to the full selection and agree with it.
        key = key_on(org, high, scenario)
        LicensePlanAssignment.objects.filter(license_key=key).delete()
        AppLicenseKey.objects.filter(pk=key.pk).update(feature_scope="\taliased3 ")
        PlanScopeAlias.objects.create(feature_scope="ALIASED3", plan=high)
        grant(org, mid)
    elif scenario.startswith("scope_edge_"):
        # Whitespace other than a plain space around an aliased scope: SQL TRIM would not
        # remove it, Python's strip() does, so only the full selection is right.
        scope = {
            "tab": "\tALIASED9A", "newline": "ALIASED9B\n", "unit_sep": "ALIASED9C\x1f",
        }[scenario.removeprefix("scope_edge_")]
        key = key_on(org, high, scenario)
        LicensePlanAssignment.objects.filter(license_key=key).delete()
        AppLicenseKey.objects.filter(pk=key.pk).update(feature_scope=scope)
        PlanScopeAlias.objects.create(feature_scope=scope.strip(), plan=high)
        grant(org, mid)
    else:  # pragma: no cover
        raise AssertionError(scenario)
    return org


SCENARIOS = [
    "no_grant", "grant_beats_base", "grant_below_base", "grant_equals_base",
    "an_expired_high_key_and_a_valid_low_key", "an_expired_low_key_and_a_valid_high_key", "no_eligible_key",
    "no_key_at_all", "grant_ended_early", "grant_expired", "grant_not_started",
    "two_grants_highest_rank_wins", "two_grants_same_plan_later_start",
    "alias_base_outranks_grant", "alias_base_below_grant",
    "no_assignment_no_alias_uses_fallback", "scope_needing_python_normalisation",
    "scope_edge_tab", "scope_edge_newline", "scope_edge_unit_sep",
]


@pytest.mark.parametrize("scenario", SCENARIOS)
def test_the_cheap_read_agrees_with_the_full_selection(scenario):
    org = build_world(scenario)
    expected = reference(org.pk, NOW)
    got = _staff_grant_plan(org.pk, NOW)
    assert (got.pk if got else None) == (expected.pk if expected else None), scenario


def test_the_equivalence_scenarios_exercise_both_outcomes():
    """Positive control: the table is not all-None or all-a-plan, so agreement means something."""
    outcomes = {
        reference(build_world(s).pk, NOW) is not None for s in SCENARIOS
    }
    assert outcomes == {True, False}


def test_a_database_fault_in_the_plan_read_propagates_as_a_database_error(monkeypatch):
    org = build_world("grant_beats_base")

    def broken(*args, **kwargs):
        raise DatabaseError("catalogue unavailable")

    monkeypatch.setattr(limits, "_staff_grant_plan", broken)
    key = AppLicenseKey.objects.get(customer=org)
    with pytest.raises(DatabaseError):
        limits._grant_device_instances(key, NOW)
    assert limits.effective_device_limit_or_none(key, NOW) is None  # auth fails open


@pytest.mark.parametrize("error", [KeyError("dimension"), IndexError("plan row"), LookupError("x")])
def test_a_programming_error_is_not_swallowed_by_the_fail_open(monkeypatch, error):
    """The fail-open is for database faults only. `KeyError`/`IndexError` (and any other
    `LookupError`) are bugs, and must surface instead of silently allowing a device."""
    org = build_world("grant_beats_base")
    key = AppLicenseKey.objects.get(customer=org)

    def buggy(*args, **kwargs):
        raise error

    monkeypatch.setattr(limits, "_staff_grant_plan", buggy)
    with pytest.raises(type(error)):
        limits.effective_device_limit_or_none(key, NOW)
    with pytest.raises(type(error)):
        limits.effective_device_limit(key, NOW)


def beta_world(warm=True):
    """A church with the beta grant on the Free plan: the production shape."""
    org = seed_org("beta-q")
    key = key_on(org, seat_plan("beta-q-seat", 1), "beta-q")
    grant(org, seat_plan("beta-q-hi", 10))  # created later, so it outranks the key's plan
    key = AppLicenseKey.objects.get(pk=key.pk)
    if warm:
        assert limits.effective_device_limit(key, NOW) >= 10  # fills the plan-value cache
    return org, key


def bookkeeping(sql):
    return sql.startswith(("SAVEPOINT", "RELEASE SAVEPOINT", "ROLLBACK TO SAVEPOINT"))


def test_the_grant_plan_read_costs_at_most_two_queries_with_a_grant():
    _org, key = beta_world()
    with CaptureQueriesContext(connection) as queries:
        value = limits._grant_device_instances(key, NOW)
    statements = [q["sql"] for q in queries if not bookkeeping(q["sql"])]
    print("grant-plan read statements (with grant):", len(statements))
    assert value is not None and value >= 10
    assert len(statements) <= 2, statements


def test_the_grant_plan_read_costs_one_query_without_a_grant():
    org = seed_org("no-grant-q")
    key = key_on(org, seat_plan("no-grant-q-seat", 1), "no-grant-q")
    with CaptureQueriesContext(connection) as queries:
        assert limits._grant_device_instances(key, NOW) is None
    statements = [q["sql"] for q in queries if not bookkeeping(q["sql"])]
    print("grant-plan read statements (no grant):", len(statements))
    assert len(statements) <= 1, statements
