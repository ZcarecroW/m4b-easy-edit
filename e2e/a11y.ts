// Accessibility helpers for the E2E specs (fabula-quality references/accessibility.md).
// - axe-core (Deque, MPL-2.0) is injected into the app's webview and run with the WCAG 2.2 A/AA
//   tags. @axe-core/webdriverio is not used: it does not support WebdriverIO 10 yet and its
//   default mode opens a blank browser window, which a Tauri webview cannot do.
// - CDP emulation (WebView2 only): msedgedriver's Chromium endpoint, proxied by tauri-driver,
//   emulates dark mode, forced colors (Windows contrast themes), more contrast and reduced
//   motion for this test process only - never change the Windows settings for a test.
//   WebKitWebDriver (Linux) has no CDP: `emulateMedia` then only applies reduced motion (as CSS),
//   and specs skip what needs real emulation (`hasCdp`).
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { browser } from '@wdio/globals'
import type { RunOptions } from 'axe-core'

const axeSource = readFileSync(createRequire(import.meta.url).resolve('axe-core/axe.min.js'), 'utf8')

/** WCAG 2.2 level A + AA: axe tags each rule with the WCAG version that introduced it. */
export const WCAG22_AA = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa']

export interface A11yIssue {
  rule: string
  impact: string | null
  help: string
  nodes: string[]
}

/**
 * Runs axe-core on the current screen and returns the violations, compacted for assertions.
 * `include`/`exclude` are CSS selectors (portalled overlays live under <body>, so the default
 * scans the whole document including open dialogs, menus and toasts).
 */
export async function axe(opts: { include?: string[]; exclude?: string[]; rules?: RunOptions['rules'] } = {}): Promise<A11yIssue[]> {
  // Injected per page load (reloads drop it). WebDriver scripts run outside the page CSP.
  await browser.execute(`if (!window.axe) { ${axeSource}\n}`)
  return browser.execute(
    async (include, exclude, rules, tags) => {
      const axe = (window as unknown as { axe: typeof import('axe-core') }).axe
      const context = { include: include.length ? include : [['html']], exclude }
      const result = await axe.run(context as never, { runOnly: { type: 'tag', values: tags }, resultTypes: ['violations'], rules })
      return result.violations.map((v) => ({
        rule: v.id,
        impact: v.impact ?? null,
        help: v.help,
        nodes: v.nodes.slice(0, 8).map((node) => `${node.target.join(' ')} ${node.html.replace(/\s+/g, ' ').slice(0, 120)} :: ${(node.failureSummary ?? '').replace(/\s+/g, ' ').slice(0, 240)}`),
      }))
    },
    opts.include ?? [],
    opts.exclude ?? [],
    opts.rules ?? {},
    WCAG22_AA,
  )
}

/** One line per violation, for `expect(lines).toEqual([])` diffs that say what is wrong. */
export function describeIssues(label: string, issues: A11yIssue[]): string[] {
  return issues.map((i) => `[${label}] ${i.rule} (${i.impact}): ${i.help}\n    ${i.nodes.join('\n    ')}`)
}

/**
 * CDP exists only behind msedgedriver (WebView2, Windows). On Linux tauri-driver proxies WebKitWebDriver,
 * which answers `/chromium/send_command_and_get_result` with "Unknown command".
 */
export const hasCdp = process.platform === 'win32'

/** Sends a Chrome DevTools Protocol command to the app's WebView2 (Windows only). */
export async function cdp<T = unknown>(method: string, params: Record<string, unknown> = {}): Promise<T> {
  const { protocol = 'http', hostname = '127.0.0.1', port = 4444 } = browser.options
  const url = `${protocol}://${hostname}:${port}/session/${browser.sessionId}/chromium/send_command_and_get_result`
  const response = await fetch(url, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ cmd: method, params }),
  })
  const body = (await response.json()) as { value: T & { message?: string } }
  if (!response.ok) throw new Error(`CDP ${method} failed: ${body.value?.message ?? response.status}`)
  return body.value
}

export type MediaFeatures = Partial<
  Record<'prefers-color-scheme' | 'forced-colors' | 'prefers-contrast' | 'prefers-reduced-motion', string>
>

/**
 * Emulates CSS media features; each call replaces the previous set, `{}` resets to the OS values.
 * Without CDP (WebKitGTK) only `prefers-reduced-motion: reduce` is applied - as the app's own
 * reduced-motion rules (theme/desktop.css) in a style element; other features throw, so a spec
 * that needs them must skip on `!hasCdp`.
 */
export async function emulateMedia(features: MediaFeatures): Promise<void> {
  if (hasCdp) {
    await cdp('Emulation.setEmulatedMedia', {
      features: Object.entries(features).map(([name, value]) => ({ name, value })),
    })
    return
  }
  const unsupported = Object.keys(features).filter((name) => name !== 'prefers-reduced-motion')
  if (unsupported.length) throw new Error(`emulateMedia(${unsupported.join(', ')}) needs CDP (WebView2) - skip this test when !hasCdp`)
  await browser.execute((reduce) => {
    let style = document.getElementById('e2e-reduced-motion')
    if (!reduce) return style?.remove()
    if (!style) {
      style = document.createElement('style')
      style.id = 'e2e-reduced-motion'
      document.head.append(style)
    }
    style.textContent =
      '*,*::before,*::after{animation-duration:0.01ms!important;animation-iteration-count:1!important;transition:none!important;scroll-behavior:auto!important}'
  }, features['prefers-reduced-motion'] === 'reduce')
}

/** What the keyboard focus is on, plus whether a focus indicator is painted. */
export async function focused(): Promise<{ desc: string; ring: boolean; inDialog: boolean }> {
  return browser.execute(() => {
    const el = document.activeElement as HTMLElement | null
    if (!el || el === document.body) return { desc: 'body', ring: false, inDialog: false }
    // Nuxt UI paints some focus rings on ::before (navigation links) - check the pseudo-elements too.
    const painted = (s: CSSStyleDeclaration) =>
      (s.outlineStyle !== 'none' && Number.parseFloat(s.outlineWidth) > 0) ||
      (s.boxShadow !== 'none' && s.boxShadow !== '' && !/^(rgba\(0, 0, 0, 0\) 0px 0px 0px 0px(, )?)+$/.test(s.boxShadow))
    const ring = painted(getComputedStyle(el)) || painted(getComputedStyle(el, '::before')) || painted(getComputedStyle(el, '::after'))
    const name = el.getAttribute('aria-label') ?? el.textContent?.trim().slice(0, 40) ?? ''
    const id = el.dataset.testid ? `#${el.dataset.testid}` : ''
    return {
      desc: `${el.tagName.toLowerCase()}${id}[${el.getAttribute('role') ?? ''}] "${name}"`,
      ring,
      inDialog: !!el.closest('[role="dialog"],[role="alertdialog"]'),
    }
  })
}
