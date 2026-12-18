/**
 * Sentry error reporting for the marketing site.
 *
 * OFF unless `VITE_SENTRY_DSN` was set when the bundle was built. Off means `main.ts` never
 * imports this module, so the SDK chunk is not even downloaded. On, it reports uncaught
 * errors and unhandled rejections only: no tracing, no Session Replay, no logs, no user, no
 * cookies, no request bodies. Everything that does go out passes through `errorScrub.ts`.
 * What is sent is documented in `docs/ops/DEPLOYMENT.md` section 6e; change both together.
 *
 * The ingest host must be allowed by `connect-src` in `nginx.conf`, which pins
 * `o439349.ingest.us.sentry.io`: a DSN from another Sentry org or region is silently blocked by
 * the CSP, so change nginx.conf together with the DSN.
 *
 * Known limit: Sentry loads after the app mounts (see `main.ts`), so an error thrown during the
 * first paint or before the chunk arrives is not reported.
 */
import * as Sentry from '@sentry/vue'
import type { App } from 'vue'
import { scrubBreadcrumb, scrubEvent } from './errorScrub.ts'

export interface ReportingEnv {
  mode: string
  release?: string
}

/** Every SDK option in one place, so a test can run the real SDK with a fake transport. */
export function buildOptions(app: App, dsn: string, env: ReportingEnv) {
  return {
    app,
    dsn,
    environment: env.mode,
    release: env.release || undefined,
    // SDK 11 replaced `sendDefaultPii` with `dataCollection`. Collect nothing personal; the
    // scrubber in `beforeSend` is the second layer and does not trust this one.
    dataCollection: {
      userInfo: false,
      cookies: false,
      httpHeaders: { request: { allow: ['accept', 'user-agent'] }, response: false },
      httpBodies: [],
      urlQueryParams: false,
    },
    // Errors only. The default `BrowserSession` integration would send a release-health session
    // for EVERY page view, outside `beforeSend`, so it is removed.
    tracesSampleRate: 0,
    integrations: <T extends { name: string }>(defaults: T[]) => defaults.filter((i) => i.name !== 'BrowserSession'),
    // Vue component trees carry prop values (an email on a form); not worth the risk.
    attachProps: false,
    // Breadcrumbs (clicks, console, navigation, fetch) are kept, scrubbed; typed input is dropped.
    beforeBreadcrumb: (crumb: Sentry.Breadcrumb) => (crumb.category === 'ui.input' ? null : scrubBreadcrumb(crumb)),
    beforeSend: (event: Sentry.ErrorEvent) => scrubEvent(event),
  }
}

export function initErrorReporting(app: App, dsn: string): void {
  Sentry.init(buildOptions(app, dsn, { mode: import.meta.env.MODE, release: import.meta.env.VITE_SENTRY_RELEASE }))
}
