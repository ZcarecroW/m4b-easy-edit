import UApp from '@nuxt/ui/components/App.vue'
import ui from '@nuxt/ui/vue-plugin'
import { mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { type Component, h } from 'vue'
import { createMemoryHistory, createRouter } from 'vue-router'
import { i18n } from '@/i18n'

/** Puts a page or component into the app's surroundings: Nuxt UI, texts, stores, router. */
export function show(component: Component, props: Record<string, unknown> = {}) {
  const pinia = createPinia()
  setActivePinia(pinia)
  i18n.global.locale.value = 'en'
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/:all(.*)*', component: { render: () => null } }] })
  return mount(() => h(UApp, null, { default: () => h(component, props) }), {
    global: { plugins: [pinia, router, i18n, ui] },
    attachTo: document.body,
  })
}

export const byTestId = <T extends HTMLElement>(id: string) => document.querySelector<T>(`[data-testid="${id}"]`)
export const text = (id: string) => byTestId(id)?.textContent?.replace(/\s+/g, ' ').trim()