import { invoke, isTauri } from '@tauri-apps/api/core'
import { onScopeDispose, watch } from 'vue'
import type { UiHold } from '@/bindings/UiHold'

// Nobody looks at the window: the interface is frozen and later unloaded (background.rs). What must
// survive that holds it - the strongest hold of all components counts.
const LEVELS = ['none', 'loaded', 'running'] as const satisfies readonly UiHold[]
const holders = new Map<symbol, UiHold>()
let sent: UiHold = 'none'

function sync() {
  const hold = LEVELS[Math.max(0, ...[...holders.values()].map((level) => LEVELS.indexOf(level)))]!
  if (hold === sent || !isTauri()) return
  sent = hold
  void invoke('set_ui_hold', { hold }).catch(() => undefined)
}

/**
 * Holds the interface while `active()` is true (and the calling component lives).
 * - `loaded` (default): unsaved input, a job whose progress it shows - freeze, but do not unload.
 * - `running`: it plays, records or calculates itself - do not even freeze it.
 */
export function useUiHold(active: () => boolean, level: Exclude<UiHold, 'none'> = 'loaded') {
  const me = Symbol('ui-hold')
  watch(
    active,
    (on) => {
      if (on) holders.set(me, level)
      else holders.delete(me)
      sync()
    },
    { immediate: true },
  )
  onScopeDispose(() => {
    holders.delete(me)
    sync()
  })
}
