import { flushPromises } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import { defineComponent, h } from 'vue'
import { useBooksStore } from '@/stores/books'
import { bookInfo, mockRust } from '@/test/books'
import { byTestId, show } from '@/test/mount'
import { useUpdates } from './useUpdates'

afterEach(() => {
  document.body.innerHTML = ''
})

async function start(answers: Parameters<typeof mockRust>[0] = {}) {
  const log = mockRust({
    open_books: () => [1, 2].map((id) => ({ kind: 'book', book: bookInfo(id) })),
    system_state: () => ({ metered: false }),
    ...answers,
  })
  let updates!: ReturnType<typeof useUpdates>
  const page = show(
    defineComponent(() => {
      updates = useUpdates()
      return () => h('div')
    }),
  )
  const books = useBooksStore()
  await books.open(['x'])
  const called = (cmd: string) => log.some((l) => l.cmd === cmd)
  return { page, updates, books, called }
}

it('installs at once when nothing can be lost', async () => {
  const { page, updates, called } = await start()
  await updates.install()
  expect([called('load_update'), called('install_update')]).toEqual([true, true])
  page.unmount()
})

it('asks before typed text is lost, also when it was typed during the download', async () => {
  let loaded: () => void = () => {}
  const { page, updates, books, called } = await start({ load_update: () => new Promise<void>((resolve) => (loaded = resolve)) })
  for (const answer of ['confirm-cancel', 'confirm-ok']) {
    const installing = updates.install()
    await vi.waitFor(() => expect(called('load_update')).toBe(true))
    await flushPromises()
    books.current!.details.title = 'Neu'
    loaded()
    await vi.waitFor(() => expect(byTestId(answer)).not.toBeNull())
    expect(called('install_update')).toBe(false)
    byTestId(answer)!.click()
    await installing
    await vi.waitFor(() => expect(byTestId(answer)).toBeNull())
  }
  expect(called('install_update')).toBe(true)
  page.unmount()
})

it('never installs while a book is being saved', async () => {
  const { page, updates, books, called } = await start({ save_book: () => new Promise(() => {}) })
  void books.save(books.current!, { kind: 'replace' })
  // a second click while the first one is at work
  await Promise.all([updates.install(), updates.install()])
  expect(updates.installing.value).toBe(false)
  expect([called('load_update'), called('install_update')]).toEqual([true, false])
  page.unmount()
})
