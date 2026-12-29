import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { useSettingsStore } from '@/stores/settings'

/** Zoom levels of the app (Settings → Zoom, Ctrl/⌘ + = - 0). */
export const ZOOM_STEPS: readonly number[] = [0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2]

/**
 * The app zooms itself: browser zoom (WebView2 Ctrl+wheel/Ctrl+±, the polyfill on macOS/Linux)
 * is off with the other browser shortcuts (window.rs, tauri.conf.json `zoomHotkeysEnabled`).
 * The level is a setting and survives restarts.
 */
export function useZoom() {
  const settings = useSettingsStore()

  async function apply(level: number) {
    settings.zoom = level
    if (isTauri()) await getCurrentWebview().setZoom(level)
  }

  function step(direction: 1 | -1) {
    const index = ZOOM_STEPS.findIndex((z) => z >= settings.zoom - 0.001)
    const current = index === -1 ? ZOOM_STEPS.length - 1 : index
    const next = ZOOM_STEPS[Math.min(Math.max(current + direction, 0), ZOOM_STEPS.length - 1)]
    return apply(next ?? 1)
  }

  return {
    apply,
    zoomIn: () => step(1),
    zoomOut: () => step(-1),
    reset: () => apply(1),
  }
}
