// Made-up books and a made-up Rust side for the tests of the interface.
import { mockIPC } from '@tauri-apps/api/mocks'
import type { BookInfo } from '@/bindings/BookInfo'
import type { Outlook } from '@/bindings/Outlook'
import type { Saved } from '@/bindings/Saved'
import type { SaveRequest } from '@/bindings/SaveRequest'
import type { SoundSettings } from '@/bindings/SoundSettings'

export function bookInfo(id: number, changes: Partial<BookInfo> = {}): BookInfo {
  return {
    id,
    path: `C:\\Books\\Buch ${id}.m4b`,
    fileName: `Buch ${id}.m4b`,
    fileSize: 100_000_000,
    durationMs: 3_600_000,
    kbits: 128,
    sound: { format: 'aacLc', sampleRate: 44_100, channels: 2 },
    problem: null,
    details: { title: `Buch ${id}`, author: 'Autor', narrator: '', series: '', part: '', year: '2024', genre: '', publisher: '', description: '' },
    chapters: [
      { startMs: 0, title: 'Eins' },
      { startMs: 1_200_000, title: 'Zwei' },
      { startMs: 3_000_000, title: 'Drei' },
    ],
    cover: null,
    ...changes,
  }
}

const STEPS: Record<string, [number, number, number, number]> = { heAac: [32, 48, 64, 96], aacLc: [64, 96, 128, 192], xheAac: [24, 32, 48, 64] }

export function outlookFor(settings: SoundSettings): Outlook {
  const steps = STEPS[settings.format]!
  const kbits = settings.level === null ? settings.kbits : steps[settings.level]!
  return { format: settings.format, kbits, channels: settings.channels ?? 2, sampleRate: 44_100, bytes: kbits * 450_000, steps, bitrates: steps, sampleRates: [32_000, 44_100] }
}

export function savedAs(request: SaveRequest, changes: Partial<Saved> = {}): Saved {
  return { path: 'C:\\Books\\neu.m4b', fileName: 'neu.m4b', bytes: 1_000_000, damaged: 0, replaced: request.target.kind === 'replace', notReplaced: null, otherName: null, originalKept: null, book: null, ...changes }
}

type Answer = (args: Record<string, unknown>) => unknown

/** Answers the commands of the app; `log` gets every call. */
export function mockRust(answers: Record<string, Answer> = {}) {
  const log: { cmd: string; args: Record<string, unknown> }[] = []
  mockIPC((cmd, args) => {
    const values = (args ?? {}) as Record<string, unknown>
    // what the real one does, too: later changes do not reach what was sent
    log.push({ cmd, args: JSON.parse(JSON.stringify(values)) as Record<string, unknown> })
    if (answers[cmd]) return answers[cmd](values)
    if (cmd === 'outlook') return outlookFor(values.settings as SoundSettings)
    if (cmd === 'save_book') return savedAs(values.request as SaveRequest)
    if (cmd === 'app_info') return { version: '1.0.0', os: 'windows', arch: 'x86_64', updatesItself: true }
    if (cmd === 'loudness') return { loudness: -27.3, gain: 9.3 }
    if (cmd === 'books' || cmd === 'open_launch_files') return []
    if (cmd === 'update_state') return { state: 'idle' }
    return undefined
  })
  return log
}