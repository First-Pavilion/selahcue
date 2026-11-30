"""Resolve the ranked plan shared by org metering and signed entitlements."""

from datetime import datetime

from django.db.models import OuterRef, Q, Subquery
from django.db.models.functions import Coalesce, Trim, Upper

from selahcue_api.apps.accounts.models import CustomerOrg
from selahcue_api.apps.catalogue.base_plan import _base_plan_for_license
from selahcue_api.apps.catalogue.contracts import EffectivePlan
from selahcue_api.apps.catalogue.models import (
    CatalogueRevision, GrantDimension, GrantValueType, LicensePlanAssignment, OrgPlanGrant, Plan,
    PlanGrant, PlanScopeAlias,
)
from selahcue_api.apps.license_keys.models import AppLicenseKey
from selahcue_api.apps.license_keys.selection import ACTIVATABLE_KEY_STATUSES, find_eligible_org_license

_STT_MINUTES = "cloud_transcript_minutes_per_week"
_NOTES = "sermon_notes_per_week"
_MAX_LEDGER_UNITS = 2**63 - 1


def _select_org_plan(org_id: int, at: datetime) -> tuple[Plan | None, str, datetime | None]:
    """(plan, source, ends_at). `ends_at` is the winning grant's end, and None unless a staff
    grant won: an early `ended_at` counts, since that is when the grant actually stops."""
    key = find_eligible_org_license(org_id, at)
    base = _base_plan_for_license(key) if key else Plan.objects.filter(is_fallback=True).first()
    grant = (
        OrgPlanGrant.objects.select_related("plan")
        .filter(org_id=org_id, starts_at__lte=at, ends_at__gt=at)
        .filter(Q(ended_at__isnull=True) | Q(ended_at__gt=at))
        .order_by("-plan__rank", "-starts_at", "-pk")
        .first()
    )
    if grant is not None and (base is None or grant.plan.rank > base.rank):
        ends_at = grant.ends_at
        if grant.ended_at is not None and grant.ended_at < ends_at:
            ends_at = grant.ended_at
        return grant.plan, "staff_grant", ends_at
    return base, "license" if key and base and not base.is_fallback else "fallback", None


def _staff_grant_plan(org_id: int, at: datetime) -> Plan | None:
    """The plan of the staff grant that `_select_org_plan` would return, else None.

    The device-auth path needs only this, and `_select_org_plan` costs it about five
    statements. The same decision is made in ONE statement: the winning grant (same filter and
    ordering) annotated with the base plan's rank, resolved exactly as `_select_org_plan` does
    it (the org's eligible key, then its assignment, then the legacy scope alias, then the
    fallback plan). A grant wins when there is no base plan or its rank is strictly higher.
    `tests/test_device_auth_plan_read.py` pins the agreement over grant and no-grant cases.

    A key scope that Python's `strip().upper()` and the SQL `TRIM(UPPER())` could read
    differently defers to the full selection rather than guess: non-ASCII, or ANY leading or
    trailing whitespace (SQL TRIM removes plain spaces only, Python's `strip()` removes tabs,
    newlines and the other whitespace characters too).
    """
    eligible = AppLicenseKey.objects.filter(
        customer_id=OuterRef("org_id"), status__in=ACTIVATABLE_KEY_STATUSES,
        starts_at__lte=at, expires_at__gt=at,
    ).order_by("-expires_at", "-pk")
    eligible_key_id = Subquery(eligible.values("pk")[:1])
    eligible_scope = Subquery(eligible.values("feature_scope")[:1])
    base_rank = Coalesce(
        Subquery(
            LicensePlanAssignment.objects.filter(license_key_id=OuterRef("eligible_key_id"))
            .values("plan__rank")[:1]
        ),
        Subquery(
            PlanScopeAlias.objects.filter(feature_scope=Upper(Trim(OuterRef("eligible_scope"))))
            .values("plan__rank")[:1]
        ),
        Subquery(Plan.objects.filter(is_fallback=True).values("rank")[:1]),
    )
    grant = (
        OrgPlanGrant.objects.select_related("plan")
        .filter(org_id=org_id, starts_at__lte=at, ends_at__gt=at)
        .filter(Q(ended_at__isnull=True) | Q(ended_at__gt=at))
        .annotate(eligible_key_id=eligible_key_id, eligible_scope=eligible_scope)
        .annotate(base_rank=base_rank)
        .order_by("-plan__rank", "-starts_at", "-pk")
        .first()
    )
    if grant is None:
        return None
    scope = grant.eligible_scope or ""
    if not scope.isascii() or scope != scope.strip():
        plan, source, _ends_at = _select_org_plan(org_id, at)
        return plan if plan is not None and source == "staff_grant" else None
    if grant.base_rank is None or grant.plan.rank > grant.base_rank:
        return grant.plan
    return None


def _quota_units(value: str | None, multiplier: int) -> int | None:
    try:
        units = int(value) * multiplier
    except (ValueError, TypeError):
        return None
    return units if 0 <= units <= _MAX_LEDGER_UNITS else None


def effective_plan(org: CustomerOrg, at: datetime) -> EffectivePlan:
    """Read live plan/limits without caching a grant selection or any org data."""
    if at.utcoffset() is None:
        raise ValueError("An aware datetime is required")
    plan, source, ends_at = _select_org_plan(org.pk, at)
    if plan is None:
        raise LookupError("No effective catalogue plan is configured")
    revision = CatalogueRevision.objects.filter(pk=CatalogueRevision.SINGLETON_PK).values_list(
        "revision", flat=True,
    ).first()
    plan_values = PlanGrant.objects.filter(plan=plan, dimension_id=OuterRef("pk")).values("raw_value")
    dimensions = GrantDimension.objects.filter(
        key__in=(_STT_MINUTES, _NOTES), is_active=True, value_type=GrantValueType.INTEGER,
    ).annotate(plan_value=Subquery(plan_values[:1]))
    quotas = {}
    for dimension in dimensions:
        multiplier = 60 if dimension.key == _STT_MINUTES else 1
        limit = _quota_units(dimension.plan_value, multiplier)
        if limit is None:
            limit = _quota_units(dimension.default_raw_value, multiplier)
        quotas[dimension.key] = limit or 0
    return EffectivePlan(
        plan.pk, plan.rank, revision or 0, quotas.get(_STT_MINUTES, 0),
        quotas.get(_NOTES, 0), source, ends_at,
    )
