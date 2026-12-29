import { describe, expect, it, vi } from 'vitest'
import { createApp, defineComponent, h } from 'vue'
import { createMemoryHistory, createRouter } from 'vue-router'
import { createI18n } from 'vue-i18n'
import { installErrorCollector, missingKeyHandler, routerErrorHandler, vueErrorHandler } from './errorCollector'

describe('error collector', () => {
  it('records uncaught errors and unhandled rejections once installed', () => {
    const target = new EventTarget() as unknown as Window
    const errors = installErrorCollector(target)
    expect(installErrorCollector(target)).toBe(errors) // idempotent

    target.dispatchEvent(new ErrorEvent('error', { error: new TypeError("Cannot assign to read only property 'constructor'") }))
    const rejection = new Event('unhandledrejection') as PromiseRejectionEvent
    Object.defineProperty(rejection, 'reason', { value: { kind: 'db', message: 'locked' } })
    target.dispatchEvent(rejection)

    expect(errors).toEqual([
      { source: 'error', message: "TypeError: Cannot assign to read only property 'constructor'" },
      { source: 'unhandledrejection', message: '{"kind":"db","message":"locked"}' },
    ])
  })

  it('records errors that Vue catches inside components', () => {
    window.__fabulaErrors = []
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const Broken = defineComponent(() => () => {
      throw new Error('render failed')
    })
    const app = createApp(() => h(Broken))
    app.config.errorHandler = vueErrorHandler
    app.mount(document.createElement('div'))
    expect(window.__fabulaErrors).toEqual([{ source: 'vue', message: 'Error: render failed (render function)' }])
  })

  it('records lazy routes that fail to load (Vue Router only logs them)', async () => {
    window.__fabulaErrors = []
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const router = createRouter({
      history: createMemoryHistory(),
      routes: [
        { path: '/', component: { render: () => null } },
        {
          path: '/report',
          component: () => Promise.reject(new TypeError("Cannot assign to read only property 'constructor' of object")),
        },
      ],
    })
    router.onError(routerErrorHandler)
    await router.push('/').catch(() => {})
    await router.push('/report').catch(() => {})
    expect(window.__fabulaErrors).toEqual([
      { source: 'router', message: "TypeError: Cannot assign to read only property 'constructor' of object" },
    ])
  })

  it('records missing translations through the vue-i18n missing handler', () => {
    window.__fabulaErrors = []
    const i18n = createI18n({ legacy: false, locale: 'de', fallbackLocale: 'en', messages: { de: { a: 'A' }, en: { a: 'A', b: 'B' } }, missing: missingKeyHandler })
    expect(i18n.global.t('a')).toBe('A')
    i18n.global.t('b') // only in en: falls back, still reported for de
    expect(window.__fabulaErrors).toEqual([{ source: 'i18n', message: 'missing key "b" in "de"' }])
    delete window.__fabulaErrors
  })
})
