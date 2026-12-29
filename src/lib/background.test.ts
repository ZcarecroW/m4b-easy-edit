import { describe, expect, it } from 'vitest'
import { parseView } from './background'

describe('parseView', () => {
  it('reads a saved view', () => {
    expect(parseView('{"path":"/settings","state":{"tab":"zoom"}}')).toEqual({ path: '/settings', state: { tab: 'zoom' } })
    expect(parseView('{"path":"/"}')).toEqual({ path: '/', state: {} })
  })
  it('ignores missing, broken or foreign values', () => {
    expect(parseView(null)).toBeNull()
    expect(parseView('not json')).toBeNull()
    expect(parseView('{"path":"https://example.com"}')).toBeNull()
  })
})
