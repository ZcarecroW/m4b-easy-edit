import { readFileSync } from 'node:fs'
import { formatHex, oklch, wcagContrast } from 'culori'
import { describe, expect, it } from 'vitest'
import { checks, contrast, css, over, palette, strongest, styleSheet } from './palette.mjs'

/** Accents all around the colour circle, light and dark, strong and weak, and the greys. */
const accents = [
  ...Array.from({ length: 24 }, (_, i) => i * 15).flatMap((h) => [0.35, 0.55, 0.75, 0.9].flatMap((l) => [0.35, 1].map((share) => formatHex({ mode: 'oklch', l, c: strongest(l, h) * share, h })!))),
  '#000000',
  '#808080',
  '#ffffff',
]

describe('the colours of an app', () => {
  it('can be read with every accent, on every level, in light and dark mode', () => {
    const failed = accents.flatMap((accent) => checks(palette(accent)).filter(([, measured, wanted]) => measured < wanted).map(([what, measured]) => `${accent} ${what}: ${measured.toFixed(2)}`))
    expect(failed).toEqual([])
    // much to calculate: more than the usual 5 seconds when the computer is busy
  }, 60_000)

  it('has levels that can be told apart, and states that show on each of them', () => {
    for (const accent of accents) {
      const { dark, light } = palette(accent)
      const lightness = (c: unknown) => oklch(css(c as never))!.l
      expect(lightness(dark.raised) - lightness(dark.canvas)).toBeGreaterThan(0.03)
      expect(lightness(dark.overlay) - lightness(dark.raised)).toBeGreaterThan(0.03)
      expect(lightness(light.raised)).toBeGreaterThan(lightness(light.canvas))
      for (const mode of [dark, light]) for (const level of [mode.canvas, mode.raised, mode.overlay]) expect(contrast(over(level, mode.layer, mode.opacity.hover), level)).toBeGreaterThan(1.1)
    }
  })

  it('keeps the strength of the accent in dark mode', () => {
    for (const accent of ['#0f766e', '#f0621d', '#2f6fed', '#7c3aed', '#16a34a', '#ff003d']) {
      const { fill } = palette(accent).dark
      expect(fill.c / strongest(fill.l, fill.h)).toBeGreaterThan(0.7)
    }
  })

  it('fills with the accent itself wherever text on it can be read', () => {
    for (const accent of ['#0f766e', '#f0621d', '#f0a623', '#7c3aed']) expect(formatHex(css(palette(accent).light.fill))).toBe(accent)
    expect(wcagContrast(css(palette('#facc15').light.on), '#facc15')).toBeGreaterThan(4.5)
  })

  it('is what stands in the style sheet: nobody has changed it by hand', () => {
    const { accent } = JSON.parse(readFileSync('brand.json', 'utf8')) as { accent: string }
    expect(readFileSync('src/theme/accent.css', 'utf8').replaceAll('\r\n', '\n')).toBe(styleSheet(accent, palette(accent)))
  })
})
