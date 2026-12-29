import { watchDebounced } from '@vueuse/core'
import { shallowRef } from 'vue'
import type { Outlook } from '@/bindings/Outlook'
import type { SoundSettings } from '@/bindings/SoundSettings'
import { api } from '@/lib/ipc'
import type { Entry } from '@/stores/books'

/**
 * What the chosen settings make of a book: bitrate, sample rate, size, and what else can be chosen. Rust decides it
 * (crates/m4b/src/settings.rs), so the interface never offers anything the encoders would refuse.
 */
export function useOutlook(entry: () => Entry) {
  const outlook = shallowRef<Outlook | null>(null)
  let latest = 0
  async function ask(id: number, settings: SoundSettings | null) {
    const mine = ++latest
    if (!settings) {
      outlook.value = null
      return
    }
    try {
      const answer = await api.outlook(id, settings)
      if (mine === latest) outlook.value = answer
    } catch {
      // An exact bitrate that another format does not have: back to the levels.
      if (mine === latest && settings.level === null) settings.level = 1
    }
  }
  watchDebounced([() => entry().info.id, () => entry().sound], () => void ask(entry().info.id, entry().sound), {
    deep: true,
    immediate: true,
    debounce: 30,
  })
  return outlook
}