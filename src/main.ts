// First: collects uncaught errors (window.__fabulaErrors) before any other module runs.
import './error-collector'
import './assets/css/main.css'

import { addCollection } from '@iconify/vue'
import ui from '@nuxt/ui/vue-plugin'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { createPinia } from 'pinia'
import { createApp } from 'vue'
import App from './App.vue'
import { useNativeTheme } from './composables/useNativeTheme'
import { useZoom } from './composables/useZoom'
import { i18n } from './i18n'
import nucleo from './icons/nucleo.json'
import { restoreView } from './lib/background'
import { routerErrorHandler, vueErrorHandler } from './lib/errorCollector'
import { applyPlatformAttributes } from './lib/platform'
import { router } from './router'
import { useSettingsStore } from './stores/settings'

// Nucleo icons as a local Iconify collection: `nucleo:<name>` works in every Nuxt UI component.
addCollection(nucleo)
applyPlatformAttributes()

const app = createApp(App)
app.config.errorHandler = vueErrorHandler
router.onError(routerErrorHandler)
app.use(createPinia())
app.use(router)
app.use(i18n)
app.use(ui)

app.runWithContext(() => {
  const mode = useNativeTheme()
  // Dev-only override for screenshots: `$env:VITE_FABULA_COLOR_MODE='dark'; pnpm tauri dev`
  const forced = import.meta.env.VITE_FABULA_COLOR_MODE
  if (import.meta.env.DEV && (forced === 'light' || forced === 'dark')) mode.store.value = forced
})
await useSettingsStore().load()
// The app's own zoom level (browser zoom is off, window.rs); 1 = nothing to do.
const zoom = useSettingsStore().zoom
if (zoom !== 1) await app.runWithContext(() => useZoom().apply(zoom))
await router.isReady()
// The interface may be a rebuilt one (it was unloaded): come back to the last view (lib/background.ts).
await restoreView(router)
app.mount('#app')

// The window starts hidden (tauri.conf.json) and is shown once the app has mounted.
// Not via requestAnimationFrame: WebKit (macOS, Linux) does not run frames for hidden windows,
// so the window would never appear. Rust shows it after 3 s as a fallback (window.rs).
if (isTauri()) {
  void getCurrentWindow().show()
}
