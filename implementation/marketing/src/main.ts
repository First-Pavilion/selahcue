import { createApp } from 'vue'
import App from './App.vue'
import router from './router/index.ts'
import { reanchorForBrowser } from './lib/reanchor.ts'
import './assets/styles/tokens.css'
import './assets/styles/main.css'
import './assets/styles/anchors.css'
import './assets/styles/auth.css'

const app = createApp(App).use(router)

// Error reporting is off unless a DSN was baked into this build (lib/errorReporting.ts). The
// dynamic import keeps the SDK out of the entry chunk, and out of the network, when it is off.
const sentryDsn = import.meta.env.VITE_SENTRY_DSN
if (sentryDsn) {
  void import('./lib/errorReporting.ts').then((m) => m.initErrorReporting(app, sentryDsn)).catch(() => {})
}

app.mount('#app')

// A cold load on a #hash: re-apply the anchor scroll once the web fonts have reflowed the page
// (lib/reanchor.ts). Fire and forget; it never throws.
void router.isReady().then(() => reanchorForBrowser(router.currentRoute.value))
