import { flushPromises } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import { mockRust } from '@/test/books'
import { byTestId, show } from '@/test/mount'
import SettingsPage from './SettingsPage.vue'

afterEach(() => {
  document.body.innerHTML = ''
})

it('tells Rust when and how to look for updates', async () => {
  const log = mockRust({ update_policy: () => ({ atStart: true, everyHours: 24, install: false }) })
  const page = show(SettingsPage)
  await vi.waitFor(() => expect(byTestId('update-at-start')).not.toBeNull())
  expect(log.some((l) => l.cmd === 'set_update_policy')).toBe(false)
  byTestId('update-install')!.click()
  await flushPromises()
  byTestId('update-at-start')!.click()
  await flushPromises()
  expect(log.filter((l) => l.cmd === 'set_update_policy').map((l) => l.args.policy)).toEqual([
    { atStart: true, everyHours: 24, install: true },
    { atStart: false, everyHours: 24, install: true },
  ])
  page.unmount()
})