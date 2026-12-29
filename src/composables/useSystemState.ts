import { isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { createSharedComposable, tryOnScopeDispose } from '@vueuse/core'
import { computed, ref, watchEffect } from 'vue'
import type { SystemState } from '@/bindings/SystemState'
import { api } from '@/lib/ipc'

/**
 * What the computer is doing (src-tauri/src/system.rs): battery, energy saver, metered connection,
 * full-screen program. Rust reports power changes; `refresh()` asks again (before a download, after
 * the interface was frozen). `<html data-energy="saver">` switches animations off (desktop.css).
 */
export const useSystemState = createSharedComposable(() => {
  const state = ref<SystemState>({ onBattery: false, energySaver: false, metered: false, fullScreen: false })

  async function refresh() {
    if (isTauri()) state.value = await api.systemState()
    return state.value
  }

  watchEffect(() => {
    document.documentElement.dataset.energy = state.value.energySaver ? 'saver' : 'normal'
  })

  if (isTauri()) {
    const listening = listen<SystemState>('app://system-state', ({ payload }) => (state.value = payload))
    tryOnScopeDispose(() => void listening.then((stop) => stop()))
    void refresh()
  }

  return { state, energySaver: computed(() => state.value.energySaver), refresh }
})
