"""Turn cloud AI on or off on the server, globally or for one organisation, audited.

    manage.py set_cloud_ai --global on  --actor staff_ops_1 --reason "Beta cloud AI launch."
    manage.py set_cloud_ai --global off --actor staff_ops_1 --reason "Deepgram outage, INC-12."
    manage.py set_cloud_ai --org grace-chapel off     --actor staff_ops_1 --reason "Abuse review."
    manage.py set_cloud_ai --org grace-chapel inherit --actor staff_ops_1 --reason "Review closed."
    manage.py set_cloud_ai --show                  # global state, read-only
    manage.py set_cloud_ai --org grace-chapel      # one org's effective state, read-only

The global switch wins: with it off, nobody gets cloud AI, whatever an org row says. An org
can only be switched OFF (or back to `inherit`); there is no per-org force-on. 17tnw2bmdc9,
DEC-023. Changes take effect on the next STT session or renewal request, with no redeploy.

As with the catalogue commands, `--actor` is self-asserted: shell access to this box is the
real authentication. It is what lands in the audit trail (`AuditEvent`, action
`cloud_ai.switch.set`), together with `--reason` and the state before and after.
"""

from __future__ import annotations

from django.core.management.base import BaseCommand, CommandError

from selahcue_api.apps.accounts.models import CustomerOrg
from selahcue_api.apps.catalogue.management.commands._actor import staff_actor
from selahcue_api.apps.usage.cloud_ai import (
    SetCloudAiSwitchData,
    SwitchScope,
    cloud_ai_state,
    set_cloud_ai_switch,
)
from selahcue_api.apps.usage.models import CloudAiGlobalSwitch, CloudAiOrgSwitch
from selahcue_api.graphql.context import StaffPermission
from selahcue_api.graphql.errors import SafeAPIError

_GLOBAL_STATES = {"on": True, "off": False}
_ORG_STATES = {"off": False, "inherit": True}


def _org(value: str) -> CustomerOrg:
    # isascii: str.isdigit() also accepts e.g. "²", which int() then refuses.
    lookup = {"pk": int(value)} if value.isascii() and value.isdigit() else {"slug": value}
    org = CustomerOrg.objects.filter(**lookup).first()
    if org is None:
        raise CommandError(f"No organisation with id or slug {value!r}.")
    return org


class Command(BaseCommand):
    help = "Set the server-side cloud AI switch, globally or for one organisation (audited)."

    def add_arguments(self, parser):
        target = parser.add_mutually_exclusive_group(required=True)
        target.add_argument("--global", dest="global_state", choices=sorted(_GLOBAL_STATES),
                            help="Turn cloud AI on or off for everyone.")
        target.add_argument("--org", nargs="+", metavar=("ORG", "STATE"),
                            help="Organisation id or slug, then 'off' or 'inherit' "
                                 "(omit STATE with --show).")
        target.add_argument("--show", action="store_true", help="Print the current global state.")
        parser.add_argument("--actor", default="", help="Staff actor id, for the audit trail.")
        parser.add_argument("--reason", default="", help="Why, for the audit trail.")

    def handle(self, *args, **options):
        org_args = options["org"]
        if options["show"] or (org_args and len(org_args) == 1 and not options["global_state"]):
            return self._show(org_args[0] if org_args else None)
        if options["global_state"]:
            data = SetCloudAiSwitchData(SwitchScope.GLOBAL, _GLOBAL_STATES[options["global_state"]],
                                        options["reason"])
        else:
            if len(org_args) != 2 or org_args[1] not in _ORG_STATES:
                raise CommandError("--org takes an organisation and then 'off' or 'inherit'.")
            data = SetCloudAiSwitchData(SwitchScope.ORG, _ORG_STATES[org_args[1]], options["reason"],
                                        org_id=_org(org_args[0]).pk)
        try:
            result = set_cloud_ai_switch(staff_actor(options["actor"], StaffPermission.MANAGE_CLOUD_AI), data)
        except SafeAPIError as error:
            raise CommandError(f"{error.code.value}: {error}") from error
        words = ("off", "on") if result.scope is SwitchScope.GLOBAL else ("off", "inherit")
        self.stdout.write(self.style.SUCCESS(
            f"cloud AI {result.scope.value} {result.target_id}: "
            f"{words[result.before_enabled]} -> {words[result.after_enabled]} "
            f"(audit event {result.audit_event_id})"
        ))

    def _show(self, org_value):
        """Read-only. The `--show` output is the release evidence for the publisher's
        `cloud-ai-server-disabled` gate (DEPLOYMENT.md, Cloud AI switch)."""
        row = CloudAiGlobalSwitch.objects.filter(pk=1).first()
        if row is None:
            self.stdout.write("global: off (never set)")
        else:
            self.stdout.write(
                f"global: {'on' if row.enabled else 'off'} (changed {row.changed_at.isoformat()} "
                f"by {row.changed_by_actor_id}: {row.reason})"
            )
        if org_value is None:
            off = CloudAiOrgSwitch.objects.filter(disabled=True).select_related("org").order_by("org_id")
            self.stdout.write(f"orgs switched off: {off.count()}")
            for item in off.iterator():
                self.stdout.write(f"  {item.org.slug} ({item.org_id}) changed {item.changed_at.isoformat()} "
                                  f"by {item.changed_by_actor_id}: {item.reason}")
        else:
            org = _org(org_value)
            self.stdout.write(f"org {org.slug} ({org.pk}): {cloud_ai_state(org.pk).value}")
