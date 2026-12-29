// Numbers and times as people write them.
import type { BookInfo } from '@/bindings/BookInfo'
import type { SoundFormat } from '@/bindings/SoundFormat'
import { currentPlatform } from '@/lib/platform'

export const FORMAT_NAMES: Record<SoundFormat, string> = {
  aacLc: 'AAC-LC',
  heAac: 'HE-AAC',
  heAacV2: 'HE-AAC v2',
  xheAac: 'xHE-AAC',
  alac: 'Apple Lossless',
  flac: 'FLAC',
  mp3: 'MP3',
}

/** Sizes like the system's own file manager: Windows counts in steps of 1024, Linux in steps of 1000. */
export function formatBytes(bytes: number, locale: string): string {
  const base = currentPlatform() === 'windows' ? 1024 : 1000
  const units = ['B', 'KB', 'MB', 'GB', 'TB']
  let value = bytes
  let unit = 0
  while (value >= base && unit < units.length - 1) {
    value /= base
    unit++
  }
  const digits = value < 10 && unit > 0 ? 1 : 0
  return `${value.toLocaleString(locale, { maximumFractionDigits: digits })} ${units[unit]}`
}

/** "14 h 22 min", "3 min 20 s" */
export function formatLength(ms: number): string {
  const seconds = Math.round(ms / 1000)
  const h = Math.floor(seconds / 3600)
  const min = Math.floor((seconds % 3600) / 60)
  const s = seconds % 60
  if (h > 0) return min > 0 ? `${h} h ${min} min` : `${h} h`
  if (min > 0) return s > 0 ? `${min} min ${s} s` : `${min} min`
  return `${s} s`
}

/** "1:02:03", with tenths where they are not zero: "1:02:03.5" */
export function formatTime(ms: number): string {
  const tenths = Math.round(ms / 100)
  const h = Math.floor(tenths / 36000)
  const min = Math.floor((tenths % 36000) / 600)
  const s = Math.floor((tenths % 600) / 10)
  const rest = tenths % 10
  const two = (n: number) => String(n).padStart(2, '0')
  return `${h}:${two(min)}:${two(s)}${rest ? `.${rest}` : ''}`
}

/** "1:02:03", "62:03", "90" or "90,5" in milliseconds; null if it is no time. */
export function parseTime(text: string): number | null {
  const parts = text.trim().replace(',', '.').split(':')
  if (parts.length > 3 || !parts.every((part, i) => (i === parts.length - 1 ? /^\d+(\.\d*)?$/ : /^\d+$/).test(part))) return null
  const seconds = parts.reduce((sum, part) => sum * 60 + Number(part), 0)
  const ms = Math.round(seconds * 1000)
  return ms <= 0xffffffff ? ms : null
}

/** "44,1 kHz" */
export function formatRate(hz: number, locale: string): string {
  return `${(hz / 1000).toLocaleString(locale, { maximumFractionDigits: 3 })} kHz`
}

/** Title of a book for lists: its own or the name of its file. */
export function bookTitle(info: BookInfo, title = info.details.title): string {
  return title.trim() || info.fileName.replace(/\.[^.]+$/, '')
}
/**
 * Release notes (.github/release-notes) are written for GitHub and hold both languages, German behind a mark. Without the
 * Markdown they read well as plain text, too.
 */
export function plainNotes(notes: string, locale: string): string {
  const [english = '', german] = notes.split('<!-- de -->')
  return (locale === 'de' && german ? german.replace(/^\s*\*\*Deutsch:\*\*/, '') : english)
    .replace(/\*\*|`/g, '')
    .replace(/^#+ /gm, '')
    .replace(/^[-*] /gm, '• ')
    .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    .trim()
}
