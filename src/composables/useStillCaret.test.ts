import { mount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { useStillCaret } from './useStillCaret'

beforeEach(() => vi.useFakeTimers())
afterEach(() => vi.useRealTimers())

it('lets the caret rest after five seconds, until something is typed or clicked', () => {
  const field = document.body.appendChild(document.createElement('textarea'))
  const wrapper = mount({ setup: () => (useStillCaret(), () => null) })
  vi.advanceTimersByTime(6000)
  expect(document.querySelector('[data-caret]'), 'no field, no caret').toBeNull()
  field.focus()
  vi.advanceTimersByTime(4900)
  expect(field.dataset.caret).toBeUndefined()
  vi.advanceTimersByTime(200)
  expect(field.dataset.caret).toBe('still')
  field.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', bubbles: true }))
  expect(field.dataset.caret).toBeUndefined()
  vi.advanceTimersByTime(3000)
  document.dispatchEvent(new Event('pointerdown'))
  vi.advanceTimersByTime(3000)
  expect(field.dataset.caret, 'counted from the last one').toBeUndefined()
  vi.advanceTimersByTime(2100)
  expect(field.dataset.caret).toBe('still')
  wrapper.unmount()
  field.remove()
})
