// The main ways through the app, with real files.
import { createHash } from 'node:crypto'
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs'
import { $$, browser, expect } from '@wdio/globals'
import { BOOKS, bookPath, byId, chooseFormat, DAMAGED, LONG, openBooks, openWith, passWelcome, SHORT, showTab } from '../app.ts'

const hash = (name: string) => createHash('sha256').update(readFileSync(bookPath(name))).digest('hex')
const files = () => readdirSync(BOOKS).sort()

/** Replaces what is in a field. (Not with browser.keys(text): that holds all keys at once, and WebKit loses double letters.) */
async function write(field: ReturnType<typeof byId>, text: string) {
  await field.click()
  await browser.keys(['Control', 'a'])
  await browser.keys(['Control'])
  await browser.keys('Backspace')
  await field.addValue(text)
}

describe('M4B Easy Edit', () => {
  const before_: Record<string, string> = {}

  before(async () => {
    await passWelcome()
    for (const name of [LONG, SHORT]) before_[name] = hash(name)
  })

  it('opens books handed over by the system, the very first one included', async () => {
    await expect(byId('empty-page')).toBeDisplayed()
    await openBooks(SHORT)
    await expect(byId('facts')).toHaveText(expect.stringContaining('48 kbit/s'))
    await expect(byId('save')).toBeDisabled()
    await openBooks(LONG)
    await expect(byId('facts')).toHaveText(expect.stringContaining('128 kbit/s'))
    // the same file once more is the same book
    openWith(LONG)
    await browser.pause(500)
    await expect($$('[data-testid="book-row"]')).toBeElementsArrayOfSize(2)
  })

  it('says so when a file cannot be opened', async () => {
    openWith(DAMAGED)
    const toast = $$('li[data-swipe-direction] [data-slot="title"]')[0]!
    await toast.waitForDisplayed()
    await expect(toast).toHaveText(`${DAMAGED}.m4b`)
    await expect($$('[data-testid="book-row"]')).toBeElementsArrayOfSize(2)
  })

  it('stops a conversion and leaves nothing behind', async () => {
    const all = files()
    await chooseFormat(3)
    await byId('save').click()
    await byId('progress').waitForDisplayed()
    await byId('cancel').click()
    await byId('summary').waitForDisplayed()
    expect(files()).toEqual(all)
  })

  it('converts a book into a new file; the original stays as it is', async () => {
    await $$('[data-testid="book-row"]')[0]!.click()
    await expect(byId('facts')).toHaveText(expect.stringContaining('48 kbit/s'))
    await chooseFormat(1)
    await byId('level-0').click()
    await browser.waitUntil(async () => (await byId('outlook').getText()).includes('24 kbit/s'))
    await byId('save').click()
    await byId('saved').waitForDisplayed({ timeout: 60000 })
    const made = bookPath(`${SHORT} (HE-AAC 24)`)
    expect(existsSync(made)).toBe(true)
    expect(statSync(made).size).toBeLessThan(statSync(bookPath(SHORT)).size * 0.8)
    expect(hash(SHORT)).toBe(before_[SHORT])
    await openBooks(`${SHORT} (HE-AAC 24)`)
    await expect(byId('facts')).toHaveText(expect.stringMatching(/HE-AAC.*24 kbit\/s/s))
  })

  it('changes title and chapters without touching the sound', async () => {
    await $$('[data-testid="book-row"]')[0]!.click()
    await chooseFormat(0)
    await showTab(1)
    await write(byId('title'), 'Ein anderer Titel')
    await showTab(2)
    await write($$('[data-testid="chapter-title"]')[1]!, 'Mitte')
    await byId('add-chapter').click()
    await expect($$('[data-testid="chapter"]')).toBeElementsArrayOfSize(4)
    await byId('save').click()
    await byId('saved').waitForDisplayed({ timeout: 30000 })
    const made = (await byId('saved').getText()).match(/[„“"]?(Die Verwandlung[^“”"]*\.m4b)/)![1]!
    await openBooks(made.replace(/\.m4b$/, ''))
    await expect(byId('title')).not.toExist()
    await showTab(1)
    await expect(byId('title')).toHaveValue('Ein anderer Titel')
    await showTab(2)
    await expect($$('[data-testid="chapter"]')).toBeElementsArrayOfSize(4)
    await expect($$('[data-testid="chapter-title"]')[1]!).toHaveValue('Mitte')
    expect(hash(SHORT)).toBe(before_[SHORT])
  })

  it('Ctrl+S also saves the start of a chapter that is still being typed', async () => {
    const all = files()
    await write($$('input[data-testid="chapter-start"], [data-testid="chapter-start"] input')[1]!, '0:00:02')
    await browser.keys(['Control', 's'])
    await browser.keys(['Control'])
    await browser.waitUntil(() => files().length === all.length + 1, { timeout: 30000 })
    await byId('saved').waitForDisplayed({ timeout: 30000 })
    const made = files().find((name) => !all.includes(name))!
    await openBooks(made.replace(/\.m4b$/, ''))
    await showTab(2)
    const starts = await $$('input[data-testid="chapter-start"], [data-testid="chapter-start"] input').map((input) => input.getValue())
    expect(starts[1]).toMatch(/^0:(00:)?02/)
  })

  it('puts the new book in the place of the original when that is wanted', async () => {
    // (the originals of tests go to a folder of the test, not to the recycle bin of the user)
    const all = files()
    await $$('[data-testid="book-row"]')[0]!.click()
    await showTab(0)
    await chooseFormat(1)
    await byId('level-0').click()
    await byId('save-mode').click()
    await $$('[role="option"]')[1]!.click()
    await browser.waitUntil(async () => (await $$('[role="listbox"]').length) === 0)
    await byId('save').click()
    await browser.waitUntil(async () => (await byId('facts').getText()).includes('24 kbit/s'), { timeout: 60000 })
    await expect(byId('saved')).toHaveText(expect.stringContaining(`${SHORT}.m4b`))
    // Converted once is enough: nothing is left to do.
    await expect(byId('save')).toBeDisabled()
    expect(files()).toEqual(all)
    expect(hash(SHORT)).not.toBe(before_[SHORT])
  })

  it('asks before typed text is lost, and closes books', async () => {
    await showTab(1)
    await write(byId('author'), 'Jemand')
    const rows = () => $$('[data-testid="book-row"]').length
    const count = await rows()
    // the opened one, which is the first
    const close = async () => {
      await $$('[data-testid="book-row"]')[0]!.moveTo()
      await $$('[data-testid="close-book"]')[0]!.click()
    }
    await close()
    await byId('confirm-cancel').waitForDisplayed()
    await byId('confirm-cancel').click()
    await byId('confirm-cancel').waitForExist({ reverse: true })
    expect(await rows()).toBe(count)
    await close()
    await byId('confirm-ok').waitForDisplayed()
    await byId('confirm-ok').click()
    await browser.waitUntil(async () => (await rows()) === count - 1)
  })

  it('collected no uncaught errors in the webview', async () => {
    // src/lib/errorCollector.ts: window errors, unhandled rejections, Vue and Vue Router errors.
    expect(await browser.execute(() => window.__fabulaErrors)).toEqual([])
    // Self-test: the collector listens in this window - else "empty" proves nothing. Errors from
    // WebDriver-injected code are "muted" ("Script error.") and muted rejections fire no
    // `unhandledrejection`, so only a thrown error can be probed from here.
    await browser.execute(() => {
      setTimeout(() => {
        throw new Error('e2e probe')
      })
    })
    await browser.waitUntil(async () => (await browser.execute(() => window.__fabulaErrors?.length)) === 1, {
      timeoutMsg: 'error collector missed the probe',
    })
  })
})