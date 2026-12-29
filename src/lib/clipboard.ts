import { isTauri } from '@tauri-apps/api/core'
import { readText, writeText } from '@tauri-apps/plugin-clipboard-manager'

// Through tauri-plugin-clipboard-manager: `navigator.clipboard.readText()` makes WebView2 show its
// own "wants to see text and images copied to the clipboard" permission prompt - browser UI.
// Keyboard shortcuts (Ctrl+C/X/V) stay native and need none of this.

export async function copyText(text: string): Promise<void> {
  if (isTauri()) await writeText(text)
  else await navigator.clipboard.writeText(text)
}

export async function pasteText(): Promise<string> {
  if (isTauri()) return (await readText()) ?? ''
  return navigator.clipboard.readText()
}
