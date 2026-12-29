import { isTauri } from '@tauri-apps/api/core'
import { LazyStore } from '@tauri-apps/plugin-store'
import { defineStore } from 'pinia'
import { ref, watch } from 'vue'
import type { SoundSettings } from '@/bindings/SoundSettings'
import { applyLocale, type LocaleSetting } from '@/i18n'

/** Small, sounds like the original, plays nearly everywhere. */
export const DEFAULT_SOUND: SoundSettings = { format: 'heAac', level: 1, kbits: 48, channels: null, sampleRate: null, loudness: null }

/** Where saved books go: a new file beside the original, or in its place. */
export type SaveMode = 'beside' | 'replace'

/** Persisted user settings (settings.json in the app data dir, via plugin-store). */
export const useSettingsStore = defineStore('settings', () => {
  const locale = ref<LocaleSetting>('system')
  /** Webview zoom factor (useZoom). */
  const zoom = ref(1)
  /** The first-start dialog (WelcomeDialog) was completed. */
  const welcomeDone = ref(false)
  /** The last choice for the sound: the suggestion for the next book. */
  const sound = ref<SoundSettings>({ ...DEFAULT_SOUND })
  const saveMode = ref<SaveMode>('beside')
  const disk = isTauri() ? new LazyStore('settings.json', { defaults: {}, autoSave: 200 }) : null

  async function load() {
    locale.value = (await disk?.get<LocaleSetting>('locale')) ?? 'system'
    zoom.value = (await disk?.get<number>('zoom')) ?? 1
    welcomeDone.value = (await disk?.get<boolean>('welcomeDone')) ?? false
    sound.value = { ...DEFAULT_SOUND, ...(await disk?.get<SoundSettings>('sound')) }
    saveMode.value = (await disk?.get<SaveMode>('saveMode')) === 'replace' ? 'replace' : 'beside'
    await applyLocale(locale.value)
  }

  watch(locale, async (value) => {
    await applyLocale(value)
    await disk?.set('locale', value)
  })
  watch(zoom, (value) => disk?.set('zoom', value))
  watch(welcomeDone, (value) => disk?.set('welcomeDone', value))
  watch(sound, (value) => disk?.set('sound', value), { deep: true })
  watch(saveMode, (value) => disk?.set('saveMode', value))

  /** Write pending changes now (autoSave is debounced) - e.g. before an update restarts the app. */
  async function flush() {
    await disk?.save()
  }

  return { locale, zoom, welcomeDone, sound, saveMode, load, flush }
})
