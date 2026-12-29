import { describe, expect, it } from 'vitest'
import { formatBytes, formatLength, formatRate, formatTime, parseTime, plainNotes } from './format'

describe('format', () => {
  it('writes sizes, lengths and rates', () => {
    // happy-dom is neither Windows nor a Mac: steps of 1000
    expect(formatBytes(851_234_567, 'de')).toBe('851 MB')
    expect(formatBytes(4_200_000, 'de')).toBe('4,2 MB')
    expect(formatBytes(900, 'en')).toBe('900 B')
    expect(formatLength(51_720_000)).toBe('14 h 22 min')
    expect(formatLength(3_600_000)).toBe('1 h')
    expect(formatLength(200_400)).toBe('3 min 20 s')
    expect(formatRate(44_100, 'de')).toBe('44,1 kHz')
    expect(formatRate(22_050, 'en')).toBe('22.05 kHz')
  })

  it('reads the times it writes', () => {
    for (const ms of [0, 3_723_000, 3_723_500, 59_900, 360_000_000]) expect(parseTime(formatTime(ms))).toBe(ms)
    expect(formatTime(3_723_500)).toBe('1:02:03.5')
  })

  it('understands different ways to write a time and refuses the rest', () => {
    expect(parseTime('62:03')).toBe(3_723_000)
    expect(parseTime(' 90,5 ')).toBe(90_500)
    for (const text of ['', 'abc', '1:2:3:4', '1:-2', '1.5:00', '99999999999']) expect(parseTime(text)).toBeNull()
  })
})

it('release notes read well without Markdown, in the language of the app', () => {
  const notes = 'New.\n\n- **Faster:** see [here](https://a.b)\n- `x`\n\n<!-- de -->\n\n**Deutsch:** Neu.\n\n- Schneller\n'
  expect(plainNotes(notes, 'en')).toBe('New.\n\n• Faster: see here\n• x')
  expect(plainNotes(notes, 'de')).toBe('Neu.\n\n• Schneller')
  expect(plainNotes('Only English', 'de')).toBe('Only English')
})
