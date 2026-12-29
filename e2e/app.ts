// Shared steps for the E2E specs. Every spec starts with fresh app data and fresh copies of the books (wdio.conf.ts), so
// the first-start dialog (WelcomeDialog.vue) is open when a spec begins.
import { spawnSync } from 'node:child_process'
import { join } from 'node:path'
import { $, $$, browser } from '@wdio/globals'

/** The copies this spec may change; made by crates/m4b/examples/make_books.rs. */
export const BOOKS = process.env.FABULA_E2E_BOOKS!
export const LONG = 'The Time Machine'
export const SHORT = 'Die Verwandlung'
export const DAMAGED = 'Damaged book'
export const bookPath = (name: string) => join(BOOKS, `${name}.m4b`)

export const byId = (id: string) => $(`[data-testid="${id}"]`)

/** Waits for the app, then completes the welcome dialog if it is open. */
export async function passWelcome() {
  await byId('add-books').waitForExist({ timeout: 30000 })
  if (await byId('welcome-start').isExisting()) {
    await byId('welcome-start').click()
    await byId('welcome-start').waitForExist({ reverse: true })
  }
}

/** "Open with" while the app runs: a second start hands its files over and ends. */
export function openWith(...names: string[]) {
  spawnSync(process.env.FABULA_E2E_BINARY!, names.map(bookPath), { timeout: 20000 })
}

export async function openBooks(...names: string[]) {
  const before = await $$('[data-testid="book-row"]').length
  openWith(...names)
  await browser.waitUntil(async () => (await $$('[data-testid="book-row"]').length) === before + names.length, {
    timeoutMsg: `the app does not show ${names.join(', ')}`,
  })
  await byId('book-page').waitForDisplayed()
}

/** 0 = sound, 1 = details, 2 = chapters */
export async function showTab(index: number) {
  await $$('[data-testid="tabs"] [role="tab"]')[index]!.click()
  await byId(['format', 'details', 'chapters'][index]!).waitForDisplayed()
}

/** 0 = as it is, 1 = HE-AAC, 2 = AAC-LC, 3 = xHE-AAC (the card is the label, the radio button in it is hidden) */
export async function chooseFormat(index: number) {
  await $$('[data-testid="format"] label')[index]!.click()
  if (index) await browser.waitUntil(async () => /\d+ kbit/.test(await byId('level-1').getText()))
}

/** Every screen of the app; the specs go through all of them. New ones belong here. Needs an opened book. */
export const screens: { name: string; path: string; page: string; prepare?: () => Promise<void> }[] = [
  {
    name: 'sound',
    path: '/',
    page: 'book-page',
    prepare: async () => {
      await showTab(0)
      await chooseFormat(1)
      if ((await byId('exact').getAttribute('aria-expanded')) === 'false') await byId('exact').click()
      await byId('bitrate').waitForExist()
    },
  },
  { name: 'details', path: '/', page: 'book-page', prepare: () => showTab(1) },
  { name: 'chapters', path: '/', page: 'book-page', prepare: () => showTab(2) },
  { name: 'settings', path: '/settings', page: 'settings-page' },
]

export async function goTo(screen: { path: string; page: string; prepare?: () => Promise<void> }) {
  await browser.execute((p) => {
    window.location.hash = p
  }, `#${screen.path}`)
  await byId(screen.page).waitForDisplayed()
  await screen.prepare?.()
}

/** Calls a Tauri command the frontend's capability allows (e.g. a plugin's getter). */
export function invoke<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  return browser.execute((c, a) => window.__TAURI_INTERNALS__.invoke(c, a), cmd, args) as Promise<T>
}