import { addCollection } from '@iconify/vue'
import { clearMocks } from '@tauri-apps/api/mocks'
import { afterEach } from 'vitest'
import nucleo from '@/icons/nucleo.json'

// Same as src/main.ts: without it Iconify would try to fetch `nucleo:*` from its API.
addCollection(nucleo)

// Tauri's official IPC mocks (mockIPC, mockWindows) patch window.__TAURI_INTERNALS__;
// reset them so tests stay independent.
afterEach(() => {
  clearMocks()
})
