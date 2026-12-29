// All colours of an app from its one accent colour, for light and dark mode (`pnpm brand` writes them to
// src/theme/accent.css). They are measured here, not judged by eye: palette.test.ts runs through accents of
// every hue and checks what `checks` promises.
//
// Two things decide whether dark mode looks as good as light mode:
// - Colour strength. What a screen can show depends on lightness and hue. A step keeps the *share* of it that
//   the accent has. Copying the accent's chroma instead gave a teal of 47 % strength in dark mode: a grey one.
// - Levels. The higher something lies, the lighter it is, in both modes. Lines and states are translucent, so
//   they show on every level.
import { displayable, formatHex, interpolate, oklch, parse, rgb, wcagContrast } from 'culori'

const STEPS = [50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 950]
/** Lightness of Tailwind's coloured scales, and the strength of each step relative to the strongest. */
const LIGHTNESS = [0.971, 0.936, 0.885, 0.808, 0.72, 0.65, 0.58, 0.505, 0.444, 0.396, 0.28]
const STRENGTH = [0.06, 0.13, 0.25, 0.46, 0.72, 0.9, 1, 0.99, 0.84, 0.66, 0.4]
/** Lightness and share of the tint of the greys. */
const INK = [
  [50, 0.977, 0.25],
  [100, 0.955, 0.4],
  [200, 0.91, 0.6],
  [300, 0.85, 0.8],
  [400, 0.64, 1],
  [500, 0.5, 1.1],
  [600, 0.44, 1.1],
  [700, 0.38, 1.1],
  [800, 0.29, 1.1],
  [900, 0.22, 1],
  [950, 0.17, 0.9],
]
const WHITE = '#ffffff'

/** The strongest colour a screen shows at this lightness and hue. */
export function strongest(l, h) {
  let [low, high] = [0, 0.4]
  for (let i = 0; i < 24; i++) {
    const c = (low + high) / 2
    if (displayable({ mode: 'oklch', l, c, h })) low = c
    else high = c
  }
  return low
}
/** What the eye sees when `top` lies on `base` with this opacity (browsers mix the RGB values). */
export const over = (base, top, opacity) => interpolate([rgb(parse(css(base))), rgb(parse(css(top)))], 'rgb')(opacity)
const round = (n, digits) => Number((n ?? 0).toFixed(digits))
/** As it is written into the style sheet; all measuring uses these rounded values, too. */
export const css = (c) => (typeof c === 'string' ? c : c.mode === 'rgb' ? formatHex(c) : `oklch(${round(c.l, 4)} ${round(c.c, 4)} ${round(c.h, 1)})`)
export const contrast = (a, b) => wcagContrast(css(a), css(b))

export function palette(hex) {
  const accent = oklch(parse(hex))
  const hue = accent.h ?? 0
  const share = Math.min(1, (accent.c ?? 0) / Math.max(0.001, strongest(accent.l, hue)))
  const peak = share * Math.max(...Array.from({ length: 60 }, (_, i) => strongest(0.4 + i * 0.01, hue)))
  const colour = (l, strength = 1) => ({ mode: 'oklch', l, c: Math.min(peak * strength, strongest(l, hue) * Math.min(1, share * 0.98)), h: hue })

  const anchor = LIGHTNESS.reduce((best, l, i) => (Math.abs(l - accent.l) < Math.abs(LIGHTNESS[best] - accent.l) ? i : best), 0)
  const scale = STEPS.map((step, i) => {
    if (i === anchor) return [step, accent]
    // The accent keeps its place; the distance to it fades out towards both ends, so no step passes another.
    const weight = i < anchor ? i / anchor : (STEPS.length - 1 - i) / (STEPS.length - 1 - anchor)
    return [step, colour(LIGHTNESS[i] + (accent.l - LIGHTNESS[anchor]) * weight, STRENGTH[i])]
  })

  // The greys carry a hint of the accent. Orange to yellow-green turns brown and muddy when it is dark, and a
  // grey accent has no colour to give.
  const muddy = hue > 15 && hue < 125
  const tint = (muddy ? 0.005 : 0.01) * Math.min(1, share * 1.4)
  const grey = (l, k = 1) => ({ mode: 'oklch', l, c: Math.min(tint * k, strongest(l, hue)), h: hue })
  const ink = Object.fromEntries(INK.map(([step, l, k]) => [step, grey(l, k)]))

  const light = {
    shell: grey(0.955, 0.5),
    canvas: grey(0.985, 0.22),
    raised: WHITE,
    overlay: WHITE,
    muted: grey(0.965, 0.35),
    layer: ink[900],
    opacity: { hover: 0.06, track: 0.14, line: 0.11, lineFaint: 0.07, lineControl: 0.21, lineStrong: 0.36 },
    text: { highlighted: ink[950], default: ink[800], toned: ink[700], muted: ink[500], dimmed: ink[400] },
    signal: {
      secondary: { mode: 'oklch', l: 0.48, c: 0.15, h: 295 },
      info: { mode: 'oklch', l: 0.49, c: 0.13, h: 245 },
      success: { mode: 'oklch', l: 0.46, c: 0.11, h: 155 },
      warning: { mode: 'oklch', l: 0.48, c: 0.1, h: 65 },
      error: { mode: 'oklch', l: 0.51, c: 0.19, h: 26 },
    },
  }
  const dark = {
    shell: grey(0.165, 0.8),
    canvas: grey(0.205, 0.9),
    raised: grey(0.242),
    overlay: grey(0.282, 1.1),
    muted: grey(0.172, 0.8),
    layer: WHITE,
    opacity: { hover: 0.075, track: 0.16, line: 0.095, lineFaint: 0.06, lineControl: 0.19, lineStrong: 0.34 },
    text: { highlighted: ink[50], default: grey(0.9, 0.4), toned: grey(0.81, 0.6), muted: grey(0.725, 0.8), dimmed: grey(0.58, 0.9) },
    signal: {
      secondary: { mode: 'oklch', l: 0.78, c: 0.11, h: 295 },
      info: { mode: 'oklch', l: 0.78, c: 0.1, h: 240 },
      success: { mode: 'oklch', l: 0.79, c: 0.14, h: 155 },
      warning: { mode: 'oklch', l: 0.83, c: 0.13, h: 82 },
      error: { mode: 'oklch', l: 0.755, c: 0.135, h: 22 },
    },
  }

  // The accent as a filled area: the accent itself wherever text on it can be read. A light accent (yellow,
  // orange) gets dark text instead of turning brown; one that is only a little too light gets darker.
  const lightFill = (() => {
    if (contrast(WHITE, accent) >= 4.6) return { fill: accent, on: WHITE }
    for (let l = accent.l; l > accent.l - 0.075; l -= 0.005) if (contrast(WHITE, colour(l)) >= 4.6) return { fill: colour(l), on: WHITE }
    return { fill: accent, on: ink[950] }
  })()
  const darkFill = (() => {
    if (contrast(ink[950], accent) >= 5.5) return { fill: accent, on: ink[950] }
    for (let l = 0.74; l < 0.95; l += 0.005) if (contrast(ink[950], colour(l, 0.86)) >= 7) return { fill: colour(l, 0.86), on: ink[950] }
    return { fill: colour(0.95), on: ink[950] }
  })()
  Object.assign(light, lightFill)
  Object.assign(dark, darkFill)
  // A warning as an area is amber in both modes; as text on white it has to be brown.
  light.warning = { mode: 'oklch', l: 0.8, c: 0.15, h: 75 }
  dark.warning = dark.signal.warning
  // Red with white text in both modes: dark text on salmon does not say danger.
  light.danger = light.signal.error
  dark.danger = { mode: 'oklch', l: 0.57, c: 0.19, h: 26 }
  // The accent as text: the nearest lightness that is readable everywhere.
  light.primary = (() => {
    for (let l = Math.min(accent.l, 0.6); l > 0.2; l -= 0.005) if (readable(light, colour(l)) >= 4.5) return colour(l)
    return ink[950]
  })()
  dark.primary = (() => {
    for (let l = Math.max(accent.l, 0.76); l < 0.97; l += 0.005) if (readable(dark, colour(l, 0.86)) >= 4.5) return colour(l, 0.86)
    return ink[50]
  })()
  return { accent, anchor: STEPS[anchor], scale, ink, light, dark, tint, hue }
}

/** Everything text can lie on, at rest and under the pointer. */
const grounds = (mode) => [mode.canvas, mode.raised, mode.overlay, mode.muted].flatMap((ground) => [ground, over(ground, mode.layer, mode.opacity.hover)])
/** Lowest contrast of a coloured text: on every ground and on a tint of its own colour (badges, notices). */
function readable(mode, colour) {
  const own = [mode.canvas, mode.raised, mode.overlay].map((ground) => over(ground, colour, 0.12))
  return Math.min(...[...grounds(mode), ...own].map((ground) => contrast(colour, ground)))
}

/** What `pnpm brand` promises: [what, measured, wanted]. */
export function checks({ light, dark, ink }) {
  return [
    ['light', light],
    ['dark', dark],
  ].flatMap(([name, mode]) => [
    ...Object.entries(mode.text).map(([key, colour]) => [`${name}: text-${key}`, Math.min(...grounds(mode).map((ground) => contrast(colour, ground))), key === 'dimmed' ? 2.6 : 4.5]),
    ...Object.entries({ primary: mode.primary, ...mode.signal }).map(([key, colour]) => [`${name}: text-${key}`, readable(mode, colour), 4.5]),
    [`${name}: text on the accent`, contrast(mode.on, mode.fill), 4.5],
    [`${name}: text on a warning`, contrast(ink[950], mode.warning), 4.5],
    [`${name}: text on danger`, contrast(WHITE, mode.danger), 4.5],
    // Filled buttons in the other colours.
    ...Object.entries(mode.signal).map(([key, colour]) => [`${name}: text on ${key}`, contrast(name === 'light' ? WHITE : ink[950], colour), 4.5]),
  ])
}

/** src/theme/accent.css */
export function styleSheet(hex, colours) {
  const { scale, ink, light, dark, anchor } = colours
  const mode = (m, inverted) => {
    const layer = (opacity) => (m.layer === WHITE ? `rgb(255 255 255 / ${opacity})` : css(m.layer).replace(')', ` / ${opacity})`))
    return `  /* Levels, from the window up to what floats. */
  --fabula-shell: ${css(m.shell)};
  --ui-bg: ${css(m.canvas)};
  --fabula-raised: ${css(m.raised)};
  --fabula-overlay: ${css(m.overlay)};
  /* An area that steps back: code, a list's head. */
  --ui-bg-muted: ${css(m.muted)};

  /* States and lines lie on any level. */
  --ui-bg-elevated: ${layer(m.opacity.hover)};
  --ui-bg-accented: ${layer(m.opacity.track)};
  --ui-bg-inverted: ${css(m === light ? ink[900] : ink[100])};
  --ui-border: ${layer(m.opacity.line)};
  --ui-border-muted: ${layer(m.opacity.lineFaint)};
  --ui-border-accented: ${layer(m.opacity.lineControl)};
  --fabula-line-strong: ${layer(m.opacity.lineStrong)};

  --ui-text-highlighted: ${css(m.text.highlighted)};
  --ui-text: ${css(m.text.default)};
  --ui-text-toned: ${css(m.text.toned)};
  --ui-text-muted: ${css(m.text.muted)};
  --ui-text-dimmed: ${css(m.text.dimmed)};
  --ui-text-inverted: ${css(inverted)};

  /* The accent as text, icon and focus ring; as a filled area; text on that area. */
  --ui-primary: ${css(m.primary)};
  --fabula-accent: ${css(m.fill)};
  --fabula-on-accent: ${css(m.on)};
  /* Amber and red as areas: dark text on the one, white on the other. */
  --fabula-warning: ${css(m.warning)};
  --fabula-danger: ${css(m.danger)};

${Object.entries(m.signal).map(([key, colour]) => `  --ui-${key}: ${css(colour)};`).join('\n')}`
  }
  const worst = checks(colours).filter(([what]) => !what.includes('dimmed')).reduce((a, b) => (b[1] < a[1] ? b : a))
  return `/*
 * The colours of this app, light and dark - generated by \`pnpm brand\` from ${hex} (brand.json, scripts/palette.mjs).
 * Do not edit by hand: change the accent with \`pnpm brand --accent "#RRGGBB"\`.
 * ${hex} is step ${anchor} of the scale. Measured: every text colour keeps 4.5:1 (WCAG 1.4.3) on every level, also
 * under the pointer; the lowest is ${worst[1].toFixed(2)}:1 (${worst[0]}).
 */
@theme static {
${scale.map(([step, colour]) => `  --color-accent-${step}: ${css(colour)}; /* ${formatHex(colour)} */`).join('\n')}

${Object.entries(ink).map(([step, colour]) => `  --color-ink-${step}: ${css(colour)};`).join('\n')}
}

:root,
.light {
${mode(light, WHITE)}
}

.dark {
${mode(dark, ink[950])}
}
`
}
