// Accessibility and theming of the real app window (fabula-quality references/accessibility.md):
// axe-core WCAG 2.2 A/AA on every screen in light + dark and de + en, keyboard paths, color-scheme,
// forced colors (Windows contrast themes) via CDP emulation. Add each new screen and overlay here.
// Linux (WebKitWebDriver, no CDP): light/dark come from the app's own setting as on Windows; "system"
// is compared with what WebKitGTK reports (GTK settings, e.g. GTK_THEME=Adwaita:dark); forced colors skip.
import { $, $$, browser, expect } from '@wdio/globals'
import { Key } from 'webdriverio'
import { axe, describeIssues, emulateMedia, focused, hasCdp } from '../a11y.ts'
import { byId, goTo, openBooks, passWelcome, screens, SHORT } from '../app.ts'

const settings = screens.find((screen) => screen.name === 'settings')!
const sound = screens.find((screen) => screen.name === 'sound')!

/** Nuxt UI USelect: click the trigger, then find and click the option in one waitUntil. */
async function pickOption(trigger: string, index: number) {
  await $(`[data-testid="${trigger}"]`).click()
  await browser.waitUntil(async () => {
    const option = (await $$('[role="option"]'))[index]
    if (!option || !(await option.getText())) return false
    await option.click()
    return true
  })
  await browser.waitUntil(async () => (await $$('[role="listbox"]').length) === 0)
}

const setMode = async (mode: 'system' | 'light' | 'dark') => {
  await goTo(settings)
  await pickOption('color-mode', { system: 0, light: 1, dark: 2 }[mode])
}
const setLang = async (lang: 'de' | 'en') => {
  await goTo(settings)
  await pickOption('language', { de: 1, en: 2 }[lang])
  await browser.waitUntil(async () => (await browser.execute(() => document.documentElement.lang)) === lang)
}

const issues: string[] = []
async function scan(label: string, rules?: Record<string, { enabled: boolean }>) {
  // axe cannot see Mica behind the translucent sidebar and would assume white: scan the solid
  // fallback (data-effects="off", as on Linux) instead.
  const prev = await browser.execute(() => {
    const p = document.documentElement.dataset.effects ?? ''
    document.documentElement.dataset.effects = 'off'
    return p
  })
  await browser.pause(150)
  issues.push(...describeIssues(label, await axe({ rules })))
  await browser.execute((p) => {
    document.documentElement.dataset.effects = p
  }, prev)
}

describe('accessibility', () => {
  before(async () => {
    // The first-start dialog is open now: scan it (both themes), then complete it.
    await $('[data-testid="welcome-dialog"]').waitForDisplayed({ timeout: 30000 })
    await emulateMedia({ 'prefers-reduced-motion': 'reduce' })
    for (const [index, mode] of [
      [1, 'light'],
      [2, 'dark'],
    ] as const) {
      // its colour mode choice (card radio: the visible card is the label; the radio itself is sr-only)
      await $$('[data-testid="welcome-dialog"] [role="radiogroup"] label')[index]!.click()
      await browser.waitUntil(() => browser.execute((d) => document.documentElement.classList.contains('dark') === d, mode === 'dark'))
      await scan(`${mode} welcome dialog`)
    }
    await passWelcome()
    for (const mode of ['light', 'dark'] as const) {
      await setMode(mode)
      await goTo({ path: '/', page: 'empty-page' })
      await scan(` without books`)
    }
    await emulateMedia({})
    await openBooks(SHORT)
  })

  it('has no axe WCAG 2.2 A/AA violations in light + dark, de + en', async () => {
    // Overlays appear without animation, so axe never sees a half-transparent frame.
    await emulateMedia({ 'prefers-reduced-motion': 'reduce' })
    for (const mode of ['light', 'dark'] as const) {
      await setMode(mode)
      for (const lang of ['de', 'en'] as const) {
        await setLang(lang)
        for (const screen of screens) {
          await goTo(screen)
          await scan(`${mode}/${lang} ${screen.name}`)
        }
        await $('[data-testid="color-mode"]').click()
        await $('[role="listbox"]').waitForDisplayed()
        // Reka UI hides the page with aria-hidden (no `inert`) while a Select/DropdownMenu is
        // open; axe then flags #app (unovue/reka-ui#2324). Everything else is checked.
        await scan(`${mode}/${lang} settings, select open`, { 'aria-hidden-focus': { enabled: false } })
        await browser.keys('Escape')
        await browser.waitUntil(async () => !(await $('[role="listbox"]').isExisting()))
        await byId('menu').click()
        await $('[role="menu"]').waitForDisplayed()
        await scan(`${mode}/${lang} menu`, { 'aria-hidden-focus': { enabled: false } })
        // Updates cannot be reached in this build (tauri.e2e.conf.json): the dialog says so.
        await $$('[role="menuitem"]')[1]!.click()
        await byId('update-again').waitForDisplayed()
        await scan(`${mode}/${lang} updates`)
        await browser.keys('Escape')
        await byId('update-again').waitForExist({ reverse: true })
        await byId('menu').click()
        await $$('[role="menuitem"]')[3]!.click()
        await byId('about-dialog').waitForDisplayed()
        await scan(`${mode}/${lang} about`)
        await byId('show-licences').click()
        await browser.waitUntil(async () => (await byId('licences').getText()).includes('Fraunhofer'))
        await scan(`${mode}/${lang} licences`)
        await browser.keys('Escape')
        await byId('licences').waitForExist({ reverse: true })
        await browser.keys('Escape')
        await byId('about-dialog').waitForExist({ reverse: true })
      }
    }
    await emulateMedia({})
    expect(issues).toEqual([])
  })

  it('themes scrollbars and form controls with color-scheme', async () => {
    await setMode('dark')
    expect(await browser.execute(() => getComputedStyle(document.documentElement).colorScheme)).toBe('dark')
    await setMode('light')
    expect(await browser.execute(() => getComputedStyle(document.documentElement).colorScheme)).toBe('light')
  })

  it('"system" follows the OS theme (emulated, Windows settings untouched)', async () => {
    await setMode('system')
    if (!hasCdp) {
      // No emulation: the page must match whatever the OS reports right now.
      const osDark = await browser.execute(() => matchMedia('(prefers-color-scheme: dark)').matches)
      await browser.waitUntil(() => browser.execute((d) => document.documentElement.classList.contains('dark') === d, osDark))
      return
    }
    await emulateMedia({ 'prefers-color-scheme': 'dark' })
    await browser.waitUntil(() => browser.execute(() => document.documentElement.classList.contains('dark')))
    await emulateMedia({ 'prefers-color-scheme': 'light' })
    await browser.waitUntil(() => browser.execute(() => !document.documentElement.classList.contains('dark')))
    await emulateMedia({})
  })

  it('reaches every control by Tab with a visible focus ring, and Ctrl+, opens the settings', async () => {
    await goTo(sound)
    await browser.execute(() => (document.activeElement as HTMLElement | null)?.blur())
    const stops: { desc: string; ring: boolean }[] = []
    // Once around: the first stop is where the last click was.
    for (let i = 0; i < 60 && (i < 2 || stops.at(-1)!.desc !== stops[0]!.desc); i++) {
      await browser.keys('Tab')
      stops.push(await focused())
    }
    for (const control of ['#add-books', '#book-row', '#menu', '#volume', '#exact', '#listen', '#save-mode', '#save[', '#save-more'])
      expect({ control, reached: stops.some((s) => s.desc.includes(control)) }).toEqual({ control, reached: true })
    expect(stops.filter((s) => s.desc !== 'body' && !s.ring).map((s) => s.desc)).toEqual([])
    await browser.execute(() => (document.activeElement as HTMLElement | null)?.blur())
    await browser.keys(['Control', ','])
    await browser.keys(['Control'])
    await $('[data-testid="settings-page"]').waitForDisplayed()
  })

  it('changes the quality with the arrow keys', async () => {
    await goTo(sound)
    await browser.execute(() => document.querySelector<HTMLElement>('[data-testid="levels"] [aria-checked="true"]')!.focus())
    // as long as a finger needs: Reka UI selects while the key is down
    await browser.action('key').down(Key.ArrowRight).pause(120).up(Key.ArrowRight).perform()
    const checked = () => browser.execute(() => [...document.querySelectorAll('[data-testid="levels"] [role="radio"]')].map((r) => r.getAttribute('aria-checked')).indexOf('true'))
    await browser.waitUntil(async () => (await checked()) === 2)
  })

  it('keeps controls and their state visible in forced colors (Windows contrast themes)', async function () {
    if (!hasCdp) this.skip() // contrast themes are a Windows feature; WebKitGTK has no forced-colors mode
    await goTo(sound)
    await emulateMedia({ 'forced-colors': 'active', 'prefers-color-scheme': 'dark' })
    const current = await browser.execute(() => getComputedStyle(document.querySelector('[data-testid="book-row"][aria-current="page"]')!).backgroundColor)
    await goTo(settings)
    const styles = await browser.execute(() => {
      const select = getComputedStyle(document.querySelector('[data-testid="color-mode"]')!)
      const sidebar = document.querySelector('.fabula-shell')
      return {
        forced: matchMedia('(forced-colors: active)').matches,
        selectBorder: select.borderTopWidth,
        sidebarBg: sidebar ? getComputedStyle(sidebar).backgroundColor : 'none',
      }
    })
    await emulateMedia({})
    expect(styles.forced).toBe(true)
    // Nuxt UI draws borders with box-shadow, which forced colors removes (desktop.css restores them).
    expect(styles.selectBorder).toBe('1px')
    // Mica shows through transparent areas; contrast themes need an opaque Canvas.
    expect(styles.sidebarBg).toMatch(/^rgb\(/)
    expect(current).not.toMatch(/rgba\(.*, 0\)|transparent/)
  })

  describe('error collector', () => {
    it('collected no uncaught errors or missing translations', async () => {
      expect(await browser.execute(() => window.__fabulaErrors)).toEqual([])
    })
  })
})
