import UApp from '@nuxt/ui/components/App.vue'
import ui from '@nuxt/ui/vue-plugin'
import { mockIPC } from '@tauri-apps/api/mocks'
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h } from 'vue'
import { i18n } from '@/i18n'
import TextContextMenu from './TextContextMenu.vue'

const Host = defineComponent(
  () => () =>
    h(UApp, null, {
      default: () => [h('input', { id: 'field', value: 'hello world', 'aria-label': 'field' }), h('button', { id: 'chrome' }, 'Save'), h(TextContextMenu)],
    }),
)

function rightClick(el: Element) {
  const event = new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 20, clientY: 20 })
  el.dispatchEvent(event)
  return event
}
const menuItem = (label: string) =>
  [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((item) => item.textContent?.includes(label))

afterEach(() => {
  document.body.innerHTML = ''
  vi.unstubAllGlobals()
})

describe('TextContextMenu', () => {
  it('suppresses the webview menu on chrome and opens nothing', async () => {
    const wrapper = mount(Host, { global: { plugins: [ui, i18n] }, attachTo: document.body })
    const event = rightClick(document.querySelector('#chrome')!)
    await flushPromises()
    expect(event.defaultPrevented).toBe(true)
    expect(document.querySelector('[role="menu"]')).toBeNull()
    wrapper.unmount()
  })

  it('copies the selection of a text field through the clipboard plugin', async () => {
    i18n.global.locale.value = 'en'
    vi.stubGlobal('isTauri', true) // what Tauri sets in a real webview; mockIPC does not
    const calls: { cmd: string; args: unknown }[] = []
    mockIPC((cmd, args) => {
      calls.push({ cmd, args })
      return cmd === 'plugin:clipboard-manager|read_text' ? 'pasted' : null
    })
    const wrapper = mount(Host, { global: { plugins: [ui, i18n] }, attachTo: document.body })
    const field = document.querySelector<HTMLInputElement>('#field')!
    field.setSelectionRange(0, 5)
    expect(rightClick(field).defaultPrevented).toBe(true)
    await vi.waitFor(() => expect(menuItem('Copy')).toBeDefined())
    menuItem('Copy')!.click()
    await vi.waitFor(() =>
      expect(calls).toContainEqual({ cmd: 'plugin:clipboard-manager|write_text', args: expect.objectContaining({ text: 'hello' }) }),
    )

    // paste replaces the selection (happy-dom has no execCommand('insertText'): the fallback path)
    await vi.waitFor(() => expect(document.querySelector('[role="menu"]')).toBeNull())
    field.setSelectionRange(6, 11)
    rightClick(field)
    await vi.waitFor(() => expect(menuItem('Paste')).toBeDefined())
    menuItem('Paste')!.click()
    await vi.waitFor(() => expect(field.value).toBe('hello pasted'))
    wrapper.unmount()
  })
})
