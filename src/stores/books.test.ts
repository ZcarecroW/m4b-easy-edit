import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it } from 'vitest'
import type { SaveRequest } from '@/bindings/SaveRequest'
import { bookInfo, mockRust, savedAs } from '@/test/books'
import { edited, outcome, pending, unsaved, useBooksStore } from './books'

beforeEach(() => setActivePinia(createPinia()))

const opened = (...ids: number[]) => ({ open_books: () => ids.map((id) => ({ kind: 'book', book: bookInfo(id) })) })
const heAac = { format: 'heAac', level: 1, kbits: 48, channels: null, sampleRate: null, loudness: null } as const

describe('books', () => {
  it('opens files, selects the first new one and keeps what was refused', async () => {
    mockRust({
      open_books: () => [
        { kind: 'failed', fileName: 'x.m4b', error: 'damaged', message: 'cut' },
        { kind: 'book', book: bookInfo(3) },
        { kind: 'book', book: bookInfo(4) },
      ],
    })
    const books = useBooksStore()
    await books.open(['x'])
    expect(books.entries.map((e) => e.info.id)).toEqual([3, 4])
    expect(books.selected).toBe(3)
    expect(books.refused).toEqual([{ fileName: 'x.m4b', failure: { kind: 'damaged', message: 'cut' } }])
    expect(books.current!.sound).toBeNull()
  })

  it('sends only what was changed', async () => {
    const log = mockRust(opened(1))
    const books = useBooksStore()
    await books.open(['a'])
    const entry = books.current!
    await books.save(entry, { kind: 'beside', suffix: 'x' })
    entry.details.title = 'Neu'
    entry.chapters[1]!.title = 'Anders'
    expect([edited(entry), unsaved(entry)]).toEqual([true, true])
    await books.save(entry, { kind: 'beside', suffix: 'x' })
    // It is in the new file, so closing loses nothing - until something is changed again.
    expect([edited(entry), unsaved(entry), pending(entry), outcome(entry).saved?.fileName]).toEqual([true, false, false, 'neu.m4b'])
    entry.details.title = 'Neuer'
    expect([unsaved(entry), outcome(entry).saved]).toEqual([true, null])
    const requests = log.filter((l) => l.cmd === 'save_book').map((l) => l.args.request as SaveRequest)
    expect(requests[0]).toMatchObject({ book: 1, details: null, chapters: null, sound: null, cover: { kind: 'keep' } })
    expect(requests[1]!.details!.title).toBe('Neu')
    expect(requests[1]!.chapters).toHaveLength(3)
  })

  it('takes over the new file when the original was replaced', async () => {
    mockRust({
      ...opened(1),
      save_book: (args) => savedAs(args.request as SaveRequest, { book: bookInfo(1, { kbits: 48, details: { ...bookInfo(1).details, title: 'Neu' } }) }),
    })
    const books = useBooksStore()
    await books.open(['a'])
    const entry = books.current!
    entry.details.title = 'Neu'
    entry.sound = { ...heAac }
    await books.save(entry, { kind: 'replace' })
    expect(entry.info.kbits).toBe(48)
    expect([edited(entry), entry.sound, entry.work]).toEqual([false, null, null])
    expect(outcome(entry).saved?.replaced).toBe(true)
  })

  it('saves all books one after another and goes on after a failure', async () => {
    let running = 0
    const order: number[] = []
    mockRust({
      ...opened(1, 2, 3),
      save_book: async (args) => {
        const request = args.request as SaveRequest
        expect(++running).toBe(1)
        order.push(request.book)
        await new Promise((r) => setTimeout(r, 1))
        running--
        if (request.book === 2) throw { kind: 'diskFull', message: 'full' }
        return savedAs(request)
      },
    })
    const books = useBooksStore()
    await books.open(['a'])
    for (const entry of books.entries) entry.sound = { ...heAac }
    await books.saveAll([...books.entries], async () => ({ kind: 'replace' }))
    expect(order).toEqual([1, 2, 3])
    expect(books.entries.map((e) => e.failure?.kind ?? null)).toEqual([null, 'diskFull', null])
    expect(books.busy).toBe(false)
  })

  it('cancelling ends the running one and starts none after it', async () => {
    let stop: (error: unknown) => void = () => {}
    const log = mockRust({
      ...opened(1, 2),
      save_book: () => new Promise((_, reject) => (stop = reject)),
      cancel: () => stop({ kind: 'cancelled', message: 'cancelled' }),
    })
    const books = useBooksStore()
    await books.open(['a'])
    for (const entry of books.entries) entry.sound = { ...heAac }
    const all = books.saveAll([...books.entries], async () => ({ kind: 'replace' }))
    await expect.poll(() => books.entries[0]!.work).not.toBeNull()
    expect(books.entries[1]!.waiting).toBe(true)
    books.cancel()
    await all
    expect(log.filter((l) => l.cmd === 'save_book')).toHaveLength(1)
    expect(books.entries.map((e) => [e.failure, e.waiting, e.work])).toEqual([[null, false, null], [null, false, null]])
  })

  it('pictures: a new one, none, and back', async () => {
    const log = mockRust({ open_books: () => [{ kind: 'book', book: bookInfo(1, { cover: 7 }) }], choose_picture: () => 12 })
    const books = useBooksStore()
    await books.open(['a'])
    const entry = books.current!
    expect(books.picture(entry)).toBe(7)
    await books.choosePicture(entry, 'x.png')
    expect(books.picture(entry)).toBe(12)
    books.removePicture(entry)
    expect([books.picture(entry), entry.cover.kind]).toEqual([null, 'remove'])
    books.reset(entry)
    expect([books.picture(entry), edited(entry)]).toEqual([7, false])
    expect(log.filter((l) => l.cmd === 'drop_picture').map((l) => l.args.picture)).toEqual([12])
  })
})