// Globals the specs read inside `browser.execute` (they run in the app's webview).
export {}

declare global {
  interface Window {
    /** Filled by src/lib/errorCollector.ts. */
    __fabulaErrors?: { source: string; message: string }[]
    /** Injected by Tauri into every webview (also without withGlobalTauri). */
    __TAURI_INTERNALS__: { invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown> }
  }
}
