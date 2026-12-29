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
  let shown = 0
  async function ask(id: number, settings: SoundSettings | null) {
    const mine = ++latest
    // never the numbers of another book
    if (id !== shown) outlook.value = null
    shown = id
    if (!settings) {
      outlook.value = null
      return
    }
    try {
      const answer = await api.outlook(id, settings)
      // The settings may be those of another book, and Rust takes what comes closest. They are not changed for that: they are
      // what was saved and what is suggested for the next book.
      if (mine === latest) outlook.value = answer
    } catch {
      if (mine === latest) outlook.value = null
    }
  }
  watchDebounced([() => entry().info.id, () => entry().sound], () => void ask(entry().info.id, entry().sound), {
    deep: true,
    immediate: true,
    debounce: 30,
  })
  return outlook
}