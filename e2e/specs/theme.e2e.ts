// Light and dark mode are equals. axe checks text; this checks the areas: on every screen nothing large is
// bright in dark mode or dark in light mode - and not only in the page. What the window shows behind the
// translucent sidebar comes from the system, and no page can see it: once it was white in dark mode, and every
// other test was green (2026-12-27).
import { execFileSync } from 'node:child_process'
import { resolve } from 'node:path'
import { $, browser, expect } from '@wdio/globals'
import { goTo, openBooks, passWelcome, screens, SHORT } from '../app.ts'

const MODES = ['dark', 'light'] as const
type Mode = (typeof MODES)[number]

async function setMode(mode: Mode) {
  await $(`[data-testid="color-mode-switch"] button:nth-of-type(${mode === 'light' ? 2 : 3})`).click()
  await browser.waitUntil(() => browser.execute((d) => document.documentElement.classList.contains('dark') === d, mode === 'dark'))
}

/** Areas of more than one per cent of the window whose brightness belongs to the other mode. The accent is at home in both. */
const wrongAreas = (mode: Mode) =>
  browser.execute((dark) => {
    const pen = Object.assign(document.createElement('canvas'), { width: 1, height: 1 }).getContext('2d', { willReadFrequently: true })!
    /** Any CSS colour on top of another, as the browser draws it. */
    const on = (below: number[], colour: string) => {
      pen.fillStyle = `rgb(${below.join(' ')})`
      pen.fillRect(0, 0, 1, 1)
      pen.fillStyle = colour
      pen.fillRect(0, 0, 1, 1)
      return [...pen.getImageData(0, 0, 1, 1).data].slice(0, 3)
    }
    const brightness = (c: number[]) => {
      const [r, g, b] = c.map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4))
      return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!
    }
    const probe = document.body.appendChild(Object.assign(document.createElement('i'), { className: 'bg-primary' }))
    const accent = String(on([0, 0, 0], getComputedStyle(probe).backgroundColor))
    probe.remove()
    const found: string[] = []
    const walk = (el: Element, below: number[]) => {
      const style = getComputedStyle(el)
      if (style.visibility === 'hidden' || style.display === 'none' || style.opacity === '0') return
      const colour = on(below, style.backgroundColor)
      const box = el.getBoundingClientRect()
      const width = Math.min(box.right, innerWidth) - Math.max(box.left, 0)
      const height = Math.min(box.bottom, innerHeight) - Math.max(box.top, 0)
      const own = colour.some((v, i) => v !== below[i])
      if (own && String(colour) !== accent && width > 0 && height > 0 && width * height > innerWidth * innerHeight * 0.01) {
        const light = brightness(colour)
        // What lies behind a dialog steps back: darker in both modes.
        const right = el.matches('[data-slot="overlay"]') ? light < brightness(below) : dark ? light < 0.16 : light > 0.5
        if (!right) found.push(`${el.tagName.toLowerCase()}.${String(el.getAttribute('class')).split(' ').slice(0, 5).join('.')} rgb(${colour.join(' ')})`)
      }
      for (const child of el.children) walk(child, colour)
    }
    // The ground of the window is measured below; here it counts as right.
    walk(document.body, dark ? [32, 32, 32] : [243, 243, 243])
    return found
  }, mode === 'dark')

describe('light and dark', () => {
  before(async () => {
    await passWelcome()
    await openBooks(SHORT)
  })

  it('no screen has a bright area in dark mode or a dark one in light mode', async () => {
    const wrong: string[] = []
    for (const mode of MODES) {
      await setMode(mode)
      for (const screen of screens) {
        await goTo(screen)
        await browser.pause(250)
        wrong.push(...(await wrongAreas(mode)).map((area) => `${mode} ${screen.name}: ${area}`))
      }
    }
    expect(wrong).toEqual([])
  })

  it('shows the ground of its mode behind the translucent sidebar', async function () {
    if (process.platform !== 'win32') return this.skip()
    for (const mode of MODES) {
      await setMode(mode)
      await browser.pause(400)
      const place = await browser.execute(() => {
        const side = document.querySelector('[id^="fabula-shell-sidebar"]')!.getBoundingClientRect()
        // Below the menu and its lists, on a spot without text.
        return { x: Math.round((side.right - 6) * devicePixelRatio), y: Math.round(innerHeight * 0.62 * devicePixelRatio) }
      })
      const script = resolve(import.meta.dirname, '../window-pixels.ps1')
      const args = ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', script, '-Exe', process.env.FABULA_E2E_BINARY!, '-Points', `${place.x + 8},${place.y + 31}`]
      const seen = execFileSync('powershell', args, { encoding: 'utf8' }).trim().split(' ').map(Number)
      const brightness = Math.max(...seen)
      expect({ mode, seen, right: mode === 'dark' ? brightness < 80 : brightness > 200 }).toEqual({ mode, seen, right: true })
    }
  })
})
