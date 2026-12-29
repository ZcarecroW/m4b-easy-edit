import { flushPromises } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { SaveRequest } from '@/bindings/SaveRequest'
import { useBooksStore } from '@/stores/books'
import type { SoundSettings } from '@/bindings/SoundSettings'
import { bookInfo, mockRust, outlookFor, savedAs } from '@/test/books'
import { byTestId, show, text } from '@/test/mount'
import BookPage from './BookPage.vue'

afterEach(() => {
  document.body.innerHTML = ''
})

const radio = (label: string) =>
  [...document.querySelectorAll<HTMLElement>('[data-testid="format"] [role="radio"]')].find((r) => r.closest('label, div')?.parentElement?.textContent?.includes(label))!
const tab = async (label: string) => {
  const found = [...document.querySelectorAll<HTMLElement>('[role="tab"]')].find((one) => one.textContent?.includes(label))!
  found.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 0 }))
  await flushPromises()
}

async function opened(answers: Parameters<typeof mockRust>[0] = {}, ...infos: ReturnType<typeof bookInfo>[]) {
  const log = mockRust({ open_books: () => (infos.length ? infos : [bookInfo(1)]).map((book) => ({ kind: 'book', book })), ...answers })
  const page = show(BookPage)
  await useBooksStore().open(['x'])
  await flushPromises()
  return { log, page, books: useBooksStore() }
}

describe('BookPage', () => {
  it('changes nothing until something is chosen', async () => {
    const { page } = await opened()
    expect(text('facts')).toContain('AAC-LC')
    expect(text('summary')).toBe('Nothing changed yet.')
    expect(byTestId<HTMLButtonElement>('save')!.disabled).toBe(true)
    expect(byTestId('levels')).toBeNull()
    page.unmount()
  })

  it('converts with the chosen format and quality', async () => {
    const { log, page } = await opened()
    radio('HE-AAC').click()
    await vi.waitFor(() => expect(text('level-1')).toBe('48 kbit/s'))
    byTestId('levels')!.querySelector<HTMLElement>('[role="radio"]')!.click()
    await vi.waitFor(() => expect(text('outlook')).toContain('32 kbit/s'))
    expect(text('summary')).toContain('MB')
    byTestId('save')!.click()
    await vi.waitFor(() => expect(byTestId('saved')).not.toBeNull())
    const request = log.find((l) => l.cmd === 'save_book')!.args.request as SaveRequest
    expect(request.sound).toMatchObject({ format: 'heAac', level: 0, channels: null, loudness: null })
    expect(request.target).toEqual({ kind: 'beside', suffix: 'HE-AAC 32' })
    expect(request.details).toBeNull()
    page.unmount()
  })

  it('says what went wrong, and forgets it after a change', async () => {
    const { page, books } = await opened({
      save_book: () => {
        throw { kind: 'diskFull', message: 'os error 112' }
      },
    })
    books.current!.details.title = 'New title'
    await flushPromises()
    byTestId('save')!.click()
    await vi.waitFor(() => expect(text('failure')).toMatch(/space/i))
    books.current!.details.title = 'Other title'
    await flushPromises()
    expect(byTestId('failure')).toBeNull()
    page.unmount()
  })

  it('offers no conversion for sound it cannot read, but details', async () => {
    const { page } = await opened({}, bookInfo(1, { sound: null, problem: { kind: 'protected', name: 'aavd' } }))
    expect(byTestId('sound-problem')).not.toBeNull()
    expect(byTestId('format')).toBeNull()
    await tab('Details')
    expect(byTestId('details')).not.toBeNull()
    page.unmount()
  })

  it('Ctrl+S takes over the start of a chapter that is still being typed', async () => {
    const { log, page } = await opened()
    await tab('Chapters')
    const field = document.querySelectorAll<HTMLInputElement>('[data-testid="chapter-start"] input, input[data-testid="chapter-start"]')[1]!
    field.focus()
    field.value = '0:00:03'
    // what a browser does when the caret leaves a field with new text
    field.addEventListener('blur', () => field.dispatchEvent(new Event('change', { bubbles: true })), { once: true })
    field.dispatchEvent(new KeyboardEvent('keydown', { key: 's', ctrlKey: true, bubbles: true }))
    await vi.waitFor(() => expect(log.some((l) => l.cmd === 'save_book')).toBe(true))
    const request = log.find((l) => l.cmd === 'save_book')!.args.request as SaveRequest
    expect(request.chapters!.map((c) => c.startMs)).toEqual([0, 3000, 3_000_000])
    page.unmount()
  })

  it('says "save" and not "convert" when the sound of all books stays', async () => {
    const { page, books } = await opened({}, bookInfo(1), bookInfo(2))
    for (const entry of books.entries) entry.details.title = 'New'
    await flushPromises()
    expect(text('save-all')).toBe('Save all 2')
    radio('AAC-LC').click()
    await vi.waitFor(() => expect(text('save-all')).toBe('Convert all 2'))
    page.unmount()
  })

  it('takes what comes closest to the settings of another book, and shows it', async () => {
    const { log, page, books } = await opened({
      outlook: ({ settings }) => ({ ...outlookFor(settings as SoundSettings), kbits: 64, sampleRates: [44_100] }),
    })
    books.current!.sound = { format: 'heAac', level: null, kbits: 128, channels: null, sampleRate: 48_000, loudness: null }
    await vi.waitFor(() => expect(text('outlook')).toContain('64 kbit/s'))
    byTestId('save')!.click()
    await vi.waitFor(() => expect(byTestId('saved')).not.toBeNull())
    // looking at it again changes nothing: it is still saved, and still the suggestion for the next book
    const { sound } = log.find((l) => l.cmd === 'save_book')!.args.request as SaveRequest
    expect([sound, books.current!.sound]).toEqual([books.current!.sound, { format: 'heAac', level: null, kbits: 128, channels: null, sampleRate: 48_000, loudness: null }])
    page.unmount()
  })

  it('plays the version that is chosen, also when it is changed during the preparation', async () => {
    let say: (state: unknown) => void = () => {}
    const { log, page } = await opened({
      listen: (args) => {
        const { id } = args.onState as { id: number }
        const internals = (window as unknown as { __TAURI_INTERNALS__: { runCallback: (id: number, data: unknown) => void } }).__TAURI_INTERNALS__
        say = (message) => internals.runCallback(id, { index: 0, message })
        return new Promise(() => {})
      },
    })
    radio('AAC-LC').click()
    await vi.waitFor(() => expect(text('outlook')).toBeTruthy())
    byTestId('listen')!.click()
    await vi.waitFor(() => expect(log.some((l) => l.cmd === 'listen')).toBe(true))
    await tab('Original')
    expect(log.some((l) => l.cmd === 'listen_to')).toBe(false)
    say({ playing: true, positionMs: 0 })
    await vi.waitFor(() => expect(log.filter((l) => l.cmd === 'listen_to').map((l) => l.args.converted)).toEqual([false]))
    page.unmount()
  })

  it('gives every book the same sound', async () => {
    const requests: SaveRequest[] = []
    const { page, books } = await opened(
      { save_book: (args) => (requests.push(args.request as SaveRequest), savedAs(args.request as SaveRequest)) },
      bookInfo(1),
      bookInfo(2),
      bookInfo(3, { sound: null, problem: { kind: 'protected', name: 'aavd' } }),
    )
    radio('AAC-LC').click()
    await vi.waitFor(() => expect(text('save-all')).toContain('2'))
    byTestId('save-all')!.click()
    await vi.waitFor(() => expect(requests.map((r) => [r.book, r.sound?.format])).toEqual([[1, 'aacLc'], [2, 'aacLc']]))
    await vi.waitFor(() => expect(books.busy).toBe(false))
    await flushPromises()
    expect(byTestId('save-all')).toBeNull()
    page.unmount()
  })
})