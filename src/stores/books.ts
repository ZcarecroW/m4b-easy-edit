// The opened books and what the user wants to change about them.
//
// The files and everything heavy live in Rust (src-tauri/src/library.rs). Here is only what is edited and not saved yet.
import { defineStore } from 'pinia'
import { computed, ref, watch } from 'vue'
import type { AppErrorKind } from '@/bindings/AppErrorKind'
import type { BookChapter } from '@/bindings/BookChapter'
import type { BookDetails } from '@/bindings/BookDetails'
import type { BookInfo } from '@/bindings/BookInfo'
import type { CoverChange } from '@/bindings/CoverChange'
import type { Saved } from '@/bindings/Saved'
import type { SavePhase } from '@/bindings/SavePhase'
import type { SaveTarget } from '@/bindings/SaveTarget'
import type { SoundSettings } from '@/bindings/SoundSettings'
import { api, IpcError, newJob } from '@/lib/ipc'
import { useSettingsStore } from '@/stores/settings'

export interface Failure {
  kind: AppErrorKind | 'unknown'
  message: string
}

export interface Work {
  job: number
  phase: SavePhase
  progress: number
  /** When this phase began, for guessing the rest. */
  since: number
}

export interface Entry {
  info: BookInfo
  details: BookDetails
  chapters: BookChapter[]
  cover: CoverChange
  /** null = the sound stays as it is */
  sound: SoundSettings | null
  /** Waits for its turn in "save all". */
  waiting: boolean
  work: Work | null
  /** How the last saving ended; read it through [`outcome`]. */
  saved: Saved | null
  failure: Failure | null
  /** What was to be saved then ([`edits`]). */
  outcomeOf: string
}

const copy = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b)

export function toFailure(error: unknown): Failure {
  return error instanceof IpcError ? { kind: error.kind, message: error.message } : { kind: 'unknown', message: String(error) }
}

export function detailsChanged(entry: Entry): boolean {
  return entry.cover.kind !== 'keep' || !same(entry.details, entry.info.details)
}

export function chaptersChanged(entry: Entry): boolean {
  return !same(entry.chapters, entry.info.chapters)
}

export function edited(entry: Entry): boolean {
  return detailsChanged(entry) || chaptersChanged(entry)
}

/** Everything that would be saved, as one comparable value. */
const edits = (entry: Entry) => JSON.stringify([entry.details, entry.chapters, entry.cover, entry.sound])

/** How the last saving ended - as long as the book still is what was saved then. */
export function outcome(entry: Entry): { saved: Saved | null; failure: Failure | null } {
  return entry.outcomeOf === edits(entry) ? { saved: entry.saved, failure: entry.failure } : { saved: null, failure: null }
}

/** Something typed by hand would be lost. (The sound is only a choice, not work.) */
export function unsaved(entry: Entry): boolean {
  return edited(entry) && !outcome(entry).saved
}

/** Saving would make something that does not exist yet. */
export function pending(entry: Entry): boolean {
  return (entry.sound !== null || edited(entry)) && !outcome(entry).saved
}

export const useBooksStore = defineStore('books', () => {
  const settings = useSettingsStore()
  const entries = ref<Entry[]>([])
  const selected = ref<number | null>(null)
  /** Files that could not be opened, newest last. */
  const refused = ref<{ fileName: string; failure: Failure }[]>([])
  const opening = ref(0)

  const current = computed(() => entries.value.find((e) => e.info.id === selected.value) ?? null)
  const busy = computed(() => entries.value.some((e) => e.work || e.waiting))
  const withUnsaved = computed(() => entries.value.filter(unsaved))

  function add(info: BookInfo) {
    const old = entries.value.find((e) => e.info.id === info.id)
    if (old) {
      // Opened once more: the file may be a different one now. What was typed stays.
      const untouched = !edited(old)
      old.info = info
      if (untouched) reset(old)
      return
    }
    entries.value.push({
      info,
      details: copy(info.details),
      chapters: copy(info.chapters),
      cover: { kind: 'keep' },
      // Nobody converts by accident: the sound stays as it is until something else is chosen.
      sound: null,
      waiting: false,
      work: null,
      saved: null,
      failure: null,
      outcomeOf: '',
    })
  }

  /** The interface is new: takes over what Rust still has. `last`: the book that was shown before. */
  async function restore(last?: unknown) {
    for (const info of await api.books()) add(info)
    selected.value ??= (entries.value.find((e) => e.info.id === last) ?? entries.value[0])?.info.id ?? null
  }

  /** Without paths: the files the program was started with. */
  async function open(paths?: string[]) {
    if (paths && !paths.length) return
    opening.value++
    try {
      let first: number | null = null
      for (const answer of await (paths ? api.openBooks(paths) : api.openLaunchFiles())) {
        if (answer.kind === 'book') {
          add(answer.book)
          first ??= answer.book.id
        } else {
          refused.value.push({ fileName: answer.fileName, failure: { kind: answer.error, message: answer.message } })
        }
      }
      if (first !== null) selected.value = first
    } finally {
      opening.value--
    }
  }

  function close(id: number) {
    const index = entries.value.findIndex((e) => e.info.id === id)
    if (index < 0) return
    const [entry] = entries.value.splice(index, 1)
    if (entry?.cover.kind === 'new') void api.dropPicture(entry.cover.picture)
    if (selected.value === id) selected.value = (entries.value[index] ?? entries.value[index - 1])?.info.id ?? null
    void api.closeBook(id)
  }

  /** Back to what is in the file. */
  function reset(entry: Entry) {
    if (entry.cover.kind === 'new') void api.dropPicture(entry.cover.picture)
    entry.details = copy(entry.info.details)
    entry.chapters = copy(entry.info.chapters)
    entry.cover = { kind: 'keep' }
  }

  /** False: the book is being saved, so nothing about it may change now. Reading a large picture takes a moment, too. */
  async function choosePicture(entry: Entry, path: string): Promise<boolean> {
    if (entry.work || entry.waiting) return false
    const picture = await api.choosePicture(path)
    if (entry.work || entry.waiting) {
      void api.dropPicture(picture)
      return false
    }
    if (entry.cover.kind === 'new') void api.dropPicture(entry.cover.picture)
    entry.cover = { kind: 'new', picture }
    return true
  }

  function removePicture(entry: Entry) {
    if (entry.cover.kind === 'new') void api.dropPicture(entry.cover.picture)
    entry.cover = entry.info.cover === null ? { kind: 'keep' } : { kind: 'remove' }
  }

  /** Number of the picture to show, null = none. */
  function picture(entry: Entry): number | null {
    if (entry.cover.kind === 'new') return entry.cover.picture
    return entry.cover.kind === 'remove' ? null : entry.info.cover
  }

  async function save(entry: Entry, target: SaveTarget): Promise<void> {
    const job = newJob()
    entry.waiting = false
    entry.saved = null
    entry.failure = null
    entry.work = { job, phase: entry.sound ? 'converting' : 'writing', progress: 0, since: Date.now() }
    // What is saved is what stands here now, whatever is typed in the meantime.
    const what = edits(entry)
    const sent = copy({ details: entry.details, chapters: entry.chapters, sound: entry.sound })
    let savedState = what
    try {
      const request = {
        book: entry.info.id,
        details: same(entry.details, entry.info.details) ? null : entry.details,
        cover: entry.cover,
        chapters: chaptersChanged(entry) ? entry.chapters : null,
        sound: entry.sound,
        target,
      }
      const saved = await api.saveBook(job, copy(request), ({ phase, progress }) => {
        const work = entry.work
        if (work?.job !== job) return
        if (work.phase !== phase) work.since = Date.now()
        work.phase = phase
        work.progress = progress
      })
      entry.saved = saved
      if (saved.book) {
        const untouched = edits(entry) === what
        entry.info = saved.book
        if (same(entry.details, sent.details)) entry.details = copy(saved.book.details)
        if (same(entry.chapters, sent.chapters)) entry.chapters = copy(saved.book.chapters)
        entry.cover = { kind: 'keep' }
        // converted once is enough
        if (same(entry.sound, sent.sound)) entry.sound = null
        savedState = untouched ? edits(entry) : ''
      }
    } catch (error) {
      const failure = toFailure(error)
      if (failure.kind !== 'cancelled') entry.failure = failure
      else throw error
    } finally {
      entry.work = null
      entry.outcomeOf = savedState
    }
  }

  /** One after another: each of them uses the whole computer already. */
  async function saveAll(all: Entry[], targetOf: (entry: Entry) => Promise<SaveTarget>) {
    for (const entry of all) entry.waiting = true
    try {
      for (const entry of all) {
        // closed or cancelled meanwhile
        if (!entry.waiting || !entries.value.includes(entry)) continue
        let target: SaveTarget
        try {
          target = await targetOf(entry)
        } catch (error) {
          // This book cannot be saved like that; the others can.
          entry.waiting = false
          entry.saved = null
          entry.failure = toFailure(error)
          entry.outcomeOf = edits(entry)
          continue
        }
        if (entry.waiting) await save(entry, target)
      }
    } catch {
      // cancelled: the rest does not start
    } finally {
      for (const entry of all) entry.waiting = false
    }
  }

  function cancel() {
    for (const entry of entries.value) {
      entry.waiting = false
      if (entry.work) void api.cancel(entry.work.job)
    }
  }

  // The last choice is the suggestion for the next book.
  watch(
    () => current.value?.sound,
    (sound) => {
      if (sound) settings.sound = copy(sound)
    },
    { deep: true },
  )

  return {
    entries, selected, refused, opening, current, busy, unsaved: withUnsaved,
    restore, open, close, reset, choosePicture, removePicture, picture, save, saveAll, cancel,
  }
})