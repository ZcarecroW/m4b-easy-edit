import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import de from './locales/de.json'

it('every kind of error from Rust has words of its own', () => {
  const kinds = [...readFileSync('src/bindings/AppErrorKind.ts', 'utf8').matchAll(/"(\w+)"/g)].map((m) => m[1]!)
  expect(kinds.length).toBeGreaterThan(10)
  expect(kinds.filter((kind) => !(kind in de.errors))).toEqual([])
})