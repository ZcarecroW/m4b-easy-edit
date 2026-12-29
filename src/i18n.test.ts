import { globSync, readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import de from './locales/de.json'
import en from './locales/en.json'

function keys(value: unknown, prefix = ''): string[] {
  if (typeof value !== 'object' || value === null) return [prefix]
  return Object.entries(value).flatMap(([key, child]) => keys(child, prefix ? `${prefix}.${key}` : key))
}

describe('locales', () => {
  it('German and English define the same keys', () => {
    expect(keys(en).sort()).toEqual(keys(de).sort())
  })

  it('every literal t()/$t() key in src exists', () => {
    // Production builds print no "[intlify] Not found" warning; catch typos here. Dynamic keys
    // (template literals) are covered at runtime by the missing handler in i18n.ts (debug builds).
    const known = new Set(keys(de))
    const used = globSync('src/**/*.{vue,ts}', { exclude: (f) => f.includes('bindings') })
      .filter((file) => !file.endsWith('.test.ts'))
      .flatMap((file) => [...readFileSync(file, 'utf8').matchAll(/\$?\bt\(\s*['"]([\w.-]+)['"]/g)].map((m) => `${m[1]} (${file})`))
    expect(used.filter((entry) => !known.has(entry.split(' ')[0]!))).toEqual([])
  })
})
