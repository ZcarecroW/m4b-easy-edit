import { isTauri } from '@tauri-apps/api/core'
import { setTheme } from '@tauri-apps/api/app'
import { useColorMode } from '@vueuse/core'
import { watch } from 'vue'

/**
 * Keeps the native window theme (title bar, Mica tint, macOS appearance) in sync with
 * Nuxt UI's color mode. 'auto' hands control back to the OS.
 */
export function useNativeTheme() {
  const mode = useColorMode()
  watch(
    () => mode.store.value,
    (value) => {
      if (!isTauri()) return
      void setTheme(value === 'light' || value === 'dark' ? value : null)
    },
    { immediate: true },
  )
  return mode
}
