import { isTauri } from '@tauri-apps/api/core'
import { platform, version } from '@tauri-apps/plugin-os'

export type DesktopPlatform = 'windows' | 'macos' | 'linux' | 'other'

/** OS the app runs on; `other` outside Tauri (unit tests, plain browser). */
export function currentPlatform(): DesktopPlatform {
  if (!isTauri()) return 'other'
  const p = platform()
  return p === 'windows' || p === 'macos' || p === 'linux' ? p : 'other'
}

/** Mica came with Windows 11. Without it, translucent areas would show the programs behind the window. */
const hasBackdrop = (p: DesktopPlatform) => p === 'macos' || (p === 'windows' && Number(version().split('.')[2] ?? 0) >= 22000)

/**
 * Sets `data-platform` and `data-effects` on <html> so CSS can adapt:
 * Windows (Mica) and macOS (vibrancy / Liquid Glass) get transparent backgrounds.
 */
export function applyPlatformAttributes(target: HTMLElement = document.documentElement): DesktopPlatform {
  const p = currentPlatform()
  target.dataset.platform = p
  target.dataset.effects = hasBackdrop(p) ? 'on' : 'off'
  return p
}

/** Keyboard modifier label for shortcuts shown in the UI. */
export function modKey(p: DesktopPlatform = currentPlatform()): string {
  return p === 'macos' ? '⌘' : 'Ctrl'
}
