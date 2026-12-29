import { flushPromises } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { SaveRequest } from '@/bindings/SaveRequest'
import { useBooksStore } from '@/stores/books'
import { bookInfo, mockRust, savedAs } from '@/test/books'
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