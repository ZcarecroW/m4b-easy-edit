import { isTauri } from '@tauri-apps/api/core'
import { locale as osLocale } from '@tauri-apps/plugin-os'
import { createI18n } from 'vue-i18n'
import de from './locales/de.json'
import en from './locales/en.json'
import { missingKeyHandler } from './lib/errorCollector'

export const SUPPORTED_LOCALES = ['de', 'en'] as const
export type AppLocale = (typeof SUPPORTED_LOCALES)[number]
export type LocaleSetting = AppLocale | 'system'

// German is the source language; English must have the same keys (checked in i18n.test.ts).
export type MessageSchema = typeof de

export const i18n = createI18n({
  legacy: false,
  locale: 'de' as AppLocale,
  fallbackLocale: 'en',
  messages: { de, en } satisfies Record<AppLocale, MessageSchema>,
  numberFormats: {
    de: { tenth: { maximumFractionDigits: 1 } },
    en: { tenth: { maximumFractionDigits: 1 } },
  },
  // Debug builds (pnpm build:e2e, tauri dev) record missing keys in window.__fabulaErrors.
  missing: import.meta.env.DEV || import.meta.env.TAURI_ENV_DEBUG ? missingKeyHandler : undefined,
})

function toSupported(tag: string | null | undefined): AppLocale {
  const base = (tag ?? '').toLowerCase().split(/[-_]/)[0]
  return (SUPPORTED_LOCALES as readonly string[]).includes(base ?? '') ? (base as AppLocale) : 'en'
}

/** OS language (via plugin-os), falling back to the webview's language. */
export async function systemLocale(): Promise<AppLocale> {
  const tag = isTauri() ? await osLocale() : null
  return toSupported(tag ?? navigator.language)
}

export async function applyLocale(setting: LocaleSetting): Promise<AppLocale> {
  const resolved = setting === 'system' ? await systemLocale() : setting
  i18n.global.locale.value = resolved
  document.documentElement.lang = resolved
  return resolved
}
