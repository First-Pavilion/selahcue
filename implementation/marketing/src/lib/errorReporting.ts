/**
 * Sentry error reporting for the marketing site.
 *
 * OFF unless `VITE_SENTRY_DSN` was set when the bundle was built. Off means `main.ts` never
 * imports this module, so the SDK chunk is not even downloaded. On, it reports uncaught
 * errors and unhandled rejections only: no tracing, no Session Replay, no logs, no user, no
 * cookies, no request bodies. Everything that does go out passes through `errorScrub.ts`.
 * What is sent is documented in `docs/ops/DEPLOYMENT.md` section 6e; change both together.
 *
 * The ingest host must be allowed by `connect-src` in `nginx.conf`.
 */
import * as Sentry from '@sentry/vue'
import type { App } from 'vue'
import { scrubBreadcrumb, scrubEvent } from './errorScrub.ts'

export function initErrorReporting(app: App, dsn: string): void {
  Sentry.init({
    app,
    dsn,
    environment: import.meta.env.MODE,
    release: import.meta.env.VITE_SENTRY_RELEASE || undefined,
    // SDK 11 replaced `sendDefaultPii` with `dataCollection`. Collect nothing personal; the
    // scrubber in `beforeSend` is the second layer and does not trust this one.
    dataCollection: {
      userInfo: false,
      cookies: false,
      httpHeaders: { request: { allow: ['accept', 'user-agent'] }, response: false },
      httpBodies: [],
      urlQueryParams: false,
    },
    // Errors only. Tracing would send every route and request URL for a sample of all traffic.
    tracesSampleRate: 0,
    // Vue component trees carry prop values (an email on a form); not worth the risk.
    attachProps: false,
    // Breadcrumbs (clicks, console, navigation, fetch) are kept, scrubbed; typed input is dropped.
    beforeBreadcrumb: (crumb) => (crumb.category === 'ui.input' ? null : scrubBreadcrumb(crumb)),
    beforeSend: (event) => scrubEvent(event),
  })
}
