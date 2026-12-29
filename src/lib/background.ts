// Frontend side of the disposable interface (src-tauri/src/background.rs): it is frozen when the
// window is minimized or in the tray, unloaded after a while, and built again when opened. These
// helpers make that invisible to the user.
import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { watch } from 'vue'
import type { Router } from 'vue-router'
import type { UiEvent } from '@/bindings/UiEvent'

/** The last view: route plus whatever the app wants back (selection, tab …). */
export interface View {
  path: string
  state: Record<string, unknown>
}

export function parseView(value: string | null): View | null {
  if (!value) return null
  try {
    const v = JSON.parse(value) as Partial<View>
    if (typeof v.path !== 'string' || !v.path.startsWith('/')) return null
    return { path: v.path, state: v.state && typeof v.state === 'object' ? v.state : {} }
  } catch {
    return null
  }
}

let last: Record<string, unknown> = {}
/** What the app wanted back from its last view; complete once `restoreView` is done. */
export const lastView = () => last

/** In main.ts before mounting: go back to the last view of this app run; `lastView()` then has its app state. */
export async function restoreView(router: Router): Promise<void> {
  if (!isTauri()) return
  const view = parseView(await invoke<string | null>('ui_session').catch(() => null))
  if (!view) return
  if (router.resolve(view.path).matched.length) await router.replace(view.path)
  last = view.state
}

/** In the shell: tell Rust about every view change (a few bytes, only on change). */
export function rememberView(router: Router, state: () => Record<string, unknown> = () => ({})) {
  if (!isTauri()) return
  watch(
    () => JSON.stringify({ path: router.currentRoute.value.fullPath, state: state() } satisfies View),
    (value) => void invoke('set_ui_session', { value }).catch(() => undefined),
    { immediate: true },
  )
}

/**
 * In the shell's onMounted: listens to the events Rust may queue (`handlers`) and to `app://resync`
 * (woken after being frozen - re-read live state), then reports ready and replays the queue.
 * Register your own live-data listeners first, load your data after this resolves.
 */
export async function startBackgroundEvents(
  handlers: Record<string, (payload: never) => unknown>,
  onResync: () => unknown,
): Promise<UnlistenFn[]> {
  if (!isTauri()) return []
  const unlisten = await Promise.all([
    ...Object.entries(handlers).map(([name, handler]) => listen(name, (e) => void handler(e.payload as never))),
    listen('app://resync', () => void onResync()),
  ])
  const queued = await invoke<UiEvent[]>('ui_ready').catch(() => [])
  for (const q of queued) void handlers[q.event]?.(q.payload as never)
  return unlisten
}
