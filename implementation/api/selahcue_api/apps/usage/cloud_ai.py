"""The server-side cloud AI switch (17tnw2bmdc9, DEC-023).

Installers ship with cloud AI compiled in, and the server decides whether any church may use
it. Staff turn it on for everyone, or take it away from one organisation, without a new
desktop build and without a redeploy.

**One predicate.** `cloud_ai_state` is the only definition of "may this organisation use cloud
AI right now". Everything that enforces or reports the switch consumes its verdict and never
re-derives it from the rows:

- `usage.services._reserve_from_snapshot`, the single function that creates a usage
  reservation for any meter (STT start, STT renewal, notes). No provider credential is ever
  minted without a reservation, so this is the choke point nothing can go around.
- `providers.sessions._validate_original`, the STT authority check. It runs before
  provisioning (so a switched-off org never gets a provider project created), before the
  reservation, on renewal, and again after the mint returns, so a grant minted while the
  switch was being turned off is discarded rather than sent.
- `platform.cloud_views._quota_envelope`, which reports the state instead of an allowance.

**Precedence.** The global switch wins. A missing global row is OFF, so a fresh production
database has cloud AI off until staff turn it on. A per-org row can only turn cloud AI OFF
for that org; there is no per-org force-on while the global switch is off, so the global
switch is a kill switch that nothing can override.
"""

from __future__ import annotations

from dataclasses import dataclass
from enum import StrEnum

from django.db import connection, transaction
from django.db.models import Exists
from django.utils import timezone

from selahcue_api.apps.accounts.models import CustomerOrg
from selahcue_api.apps.audit.services import record_audit_event
from selahcue_api.apps.usage.models import CloudAiGlobalSwitch, CloudAiOrgSwitch
from selahcue_api.graphql.context import (
    ActorContext, StaffPermission, has_control_characters, require_reason, require_staff_permission,
)
from selahcue_api.graphql.errors import ErrorCode, SafeAPIError

GLOBAL_SWITCH_ID = 1
AUDIT_ACTION = "cloud_ai.switch.set"
AUDIT_SURFACE = "operator_cli"


class CloudAiSwitchedOff(Exception):
    """Raised by provisioning (`providers.provisioning.ensure_provider_ready`) inside its
    transaction, so no provisioning demand is created while cloud AI is off."""


class CloudAiState(StrEnum):
    ENABLED = "ENABLED"
    GLOBAL_OFF = "GLOBAL_OFF"
    ORG_OFF = "ORG_OFF"


def _shared_read(org_id: int):
    """PostgreSQL, inside a transaction: the same read, taking FOR SHARE on the global row.

    `set_cloud_ai_switch` takes FOR UPDATE on that row, so the two serialise: a decision that
    read ON holds the share lock until it commits, and a switch-off waits for it. Once
    `set_cloud_ai --global off` returns, every decision that saw ON has committed and every
    later one sees OFF. FOR SHARE does not conflict with itself, so concurrent admissions do
    not queue on each other. (The per-org row needs no lock: its writer locks the CustomerOrg
    row, which every reservation and STT decision already holds.)"""
    switch, org_switch = CloudAiGlobalSwitch._meta.db_table, CloudAiOrgSwitch._meta.db_table
    with connection.cursor() as cursor:
        cursor.execute(
            f'SELECT g."enabled", EXISTS (SELECT 1 FROM "{org_switch}" o '
            f'WHERE o."org_id" = %s AND o."disabled") FROM "{switch}" g WHERE g."id" = %s FOR SHARE OF g',
            [org_id, GLOBAL_SWITCH_ID],
        )
        return cursor.fetchone()


def cloud_ai_state(org_id: int) -> CloudAiState:
    """The switch verdict for one organisation. Fails closed: anything but an explicit
    global `enabled=True` row is GLOBAL_OFF. One query: it runs inside every reservation."""
    if connection.vendor == "postgresql" and connection.in_atomic_block:
        row = _shared_read(org_id)
    else:
        row = (
            CloudAiGlobalSwitch.objects.filter(pk=GLOBAL_SWITCH_ID)
            .annotate(org_off=Exists(CloudAiOrgSwitch.objects.filter(org_id=org_id, disabled=True)))
            .values_list("enabled", "org_off")
            .first()
        )
    if row is None or row[0] is not True:
        return CloudAiState.GLOBAL_OFF
    if row[1]:
        return CloudAiState.ORG_OFF
    return CloudAiState.ENABLED


def cloud_ai_enabled(org_id: int) -> bool:
    return cloud_ai_state(org_id) is CloudAiState.ENABLED


class SwitchScope(StrEnum):
    GLOBAL = "global"
    ORG = "org"


@dataclass(frozen=True)
class SetCloudAiSwitchData:
    scope: SwitchScope
    # Global: True = on, False = off. Org: False = off for this org, True = inherit global.
    enabled: bool
    reason: str
    org_id: int | None = None


@dataclass(frozen=True)
class SetCloudAiSwitchResult:
    scope: SwitchScope
    target_id: str
    before_enabled: bool
    after_enabled: bool
    audit_event_id: int


def set_cloud_ai_switch(actor: ActorContext | None, data: SetCloudAiSwitchData) -> SetCloudAiSwitchResult:
    """Staff-only, audited write of the global or one org's cloud AI switch.

    Every write (including one that leaves the state unchanged) records who, why, and the
    state before and after, in the same transaction as the change.
    """
    staff = require_staff_permission(actor, StaffPermission.MANAGE_CLOUD_AI)
    reason = require_reason(data.reason)
    # The actor id is printed by `set_cloud_ai --show` and stored in the audit trail; a CLI
    # actor is free text, so a control character (an ANSI escape, a newline) is refused.
    if has_control_characters(staff.actor_id) or staff.actor_id != staff.actor_id.strip():
        raise SafeAPIError(ErrorCode.VALIDATION_FAILED, "The actor id contains a control character.")
    if type(data.enabled) is not bool or data.scope not in tuple(SwitchScope):
        raise SafeAPIError(ErrorCode.VALIDATION_FAILED)
    now = timezone.now()
    with transaction.atomic():
        if data.scope is SwitchScope.GLOBAL:
            if data.org_id is not None:
                raise SafeAPIError(ErrorCode.VALIDATION_FAILED)
            row = CloudAiGlobalSwitch.objects.select_for_update().filter(pk=GLOBAL_SWITCH_ID).first()
            before = bool(row and row.enabled)
            CloudAiGlobalSwitch.objects.update_or_create(
                pk=GLOBAL_SWITCH_ID,
                defaults={"enabled": data.enabled, "changed_at": now,
                          "changed_by_actor_id": staff.actor_id, "reason": reason},
            )
            target_type, target_id = "CloudAiGlobalSwitch", str(GLOBAL_SWITCH_ID)
        else:
            if type(data.org_id) is not int or data.org_id <= 0:
                raise SafeAPIError(ErrorCode.VALIDATION_FAILED)
            org = CustomerOrg.objects.select_for_update().filter(pk=data.org_id).first()
            if org is None:
                raise SafeAPIError(ErrorCode.NOT_FOUND)
            row = CloudAiOrgSwitch.objects.filter(org=org).first()
            # "enabled" for an org row means "not switched off here"; the global switch still applies.
            before = not (row and row.disabled)
            CloudAiOrgSwitch.objects.update_or_create(
                org=org,
                defaults={"disabled": not data.enabled, "changed_at": now,
                          "changed_by_actor_id": staff.actor_id, "reason": reason},
            )
            target_type, target_id = "CustomerOrg", str(org.pk)
        event = record_audit_event(
            staff, action=AUDIT_ACTION, target_type=target_type, target_id=target_id,
            request_id=f"cloud-ai-switch:{data.scope.value}:{target_id}:{now.isoformat()}",
            reason=reason, before={"scope": data.scope.value, "enabled": before},
            after={"scope": data.scope.value, "enabled": data.enabled},
            source_surface=AUDIT_SURFACE,
        )
    return SetCloudAiSwitchResult(data.scope, target_id, before, data.enabled, event.pk)
