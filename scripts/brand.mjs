#!/usr/bin/env node
// Brands the app from one accent colour and one Nucleo glyph:
//
//   pnpm brand --accent "#2f6fed" --glyph camera     (glyph = icons/nucleo/<name>.svg)
//   pnpm brand                                       (re-run with the values saved in brand.json)
//
// Writes
//   src/theme/accent.css     every colour of the app for light and dark mode, measured (palette.mjs)
//   src-tauri/app-icon.svg   1024 px icon: rounded square in the accent colour, glyph on top
//   src/assets/app-icon.svg  the same icon for the title bar and the welcome dialog
//   src-tauri/icons/*        every installer/taskbar/dock size, via `tauri icon`
//   brand.json               the inputs, so the icon and palette can be rebuilt
//
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { formatHex, toGamut, wcagContrast } from 'culori'
import { checks, css, palette, styleSheet } from './palette.mjs'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const brandFile = join(root, 'brand.json')

function parseArgs(argv) {
  const out = {}
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === '--no-icons') out.noIcons = true
    else if (argv[i].startsWith('--')) out[argv[i].slice(2)] = argv[++i]
  }
  return out
}

const args = parseArgs(process.argv.slice(2))
const saved = existsSync(brandFile) ? JSON.parse(readFileSync(brandFile, 'utf8')) : {}
const accentHex = (args.accent ?? saved.accent ?? '').trim().toLowerCase()
const glyph = (args.glyph ?? saved.glyph ?? 'sparkle').trim()

if (!/^#[0-9a-f]{6}$/.test(accentHex)) {
  console.error('Usage: pnpm brand --accent "#RRGGBB" [--glyph <icons/nucleo name>] [--no-icons]')
  process.exit(1)
}

// --- colours -------------------------------------------------------------------------------

const colours = palette(accentHex)
const { accent, hue, ink } = colours
const at = (step) => colours.scale.find(([s]) => s === step)[1]
for (const [what, measured, wanted] of checks(colours)) {
  if (measured < wanted) console.warn(`WARNING: ${what} has ${measured.toFixed(2)}:1 with ${accentHex}, ${wanted}:1 is wanted - pick another accent`)
}
writeFileSync(join(root, 'src/theme/accent.css'), styleSheet(accentHex, colours))

// --- icon ----------------------------------------------------------------------------------

const glyphFile = join(root, 'icons/nucleo', `${glyph}.svg`)
if (!existsSync(glyphFile)) {
  console.error(`Glyph not found: ${glyphFile} - export it with the nucleo-icon-workflow skill first.`)
  process.exit(1)
}
const glyphSvg = readFileSync(glyphFile, 'utf8')
const viewBox = /viewBox="([^"]+)"/.exec(glyphSvg)?.[1] ?? '0 0 24 24'
const inner = glyphSvg.replace(/^[\s\S]*?<svg[^>]*>/, '').replace(/<\/svg>\s*$/, '')
// White glyph unless the accent is so light that dark ink reads better (3:1 = graphics, WCAG 1.4.11).
const glyphColor = wcagContrast('#ffffff', accent) >= 3 ? '#ffffff' : formatHex(css(ink[900]))
const top = formatHex(toGamut('rgb', 'oklch')({ mode: 'oklch', l: Math.min(accent.l + 0.07, 0.97), c: (accent.c ?? 0) * 0.95, h: hue }))

// Rounded square on a 1024 canvas with a 64 px margin: fills the Windows taskbar and the Linux
// launcher like other apps and keeps a margin in the macOS Dock.
const icon = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
  <defs>
    <linearGradient id="fabula-accent" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="${top}"/>
      <stop offset="1" stop-color="${accentHex}"/>
    </linearGradient>
  </defs>
  <rect x="64" y="64" width="896" height="896" rx="208" fill="url(#fabula-accent)"/>
  <svg x="256" y="256" width="512" height="512" viewBox="${viewBox}">${inner.replaceAll('currentColor', glyphColor)}</svg>
</svg>
`
writeFileSync(join(root, 'src-tauri/app-icon.svg'), icon)
mkdirSync(join(root, 'src/assets'), { recursive: true })
writeFileSync(join(root, 'src/assets/app-icon.svg'), icon)
writeFileSync(brandFile, `${JSON.stringify({ accent: accentHex, glyph }, null, 2)}\n`)

if (!args.noIcons) {
  const cli = join(root, 'node_modules/@tauri-apps/cli/tauri.js')
  execFileSync(process.execPath, [cli, 'icon', 'src-tauri/app-icon.svg'], { cwd: root, stdio: 'inherit' })
  // Desktop only: `tauri icon` also writes mobile sets.
  for (const dir of ['android', 'ios']) rmSync(join(root, 'src-tauri/icons', dir), { recursive: true, force: true })

  // Windows installer sidebar (welcome + finish page, MUI 164x314, BMP): accent gradient with the
  // app icon instead of NSIS's default artwork. resvg renders, Jimp writes the BMP NSIS needs.
  const { Resvg } = await import('@resvg/resvg-js')
  const { Jimp, JimpMime } = await import('jimp')
  const iconBody = icon.replace(/^<svg[^>]*>/, '').replace(/<\/svg>\s*$/, '')
  const sidebar = `<svg xmlns="http://www.w3.org/2000/svg" width="164" height="314" viewBox="0 0 164 314">
  <defs>
    <linearGradient id="fabula-sidebar" x1="0" y1="0" x2="0.35" y2="1">
      <stop offset="0" stop-color="${formatHex(at(600))}"/>
      <stop offset="1" stop-color="${formatHex(at(900))}"/>
    </linearGradient>
  </defs>
  <rect width="164" height="314" fill="url(#fabula-sidebar)"/>
  <svg x="30" y="72" width="104" height="104" viewBox="0 0 1024 1024">${iconBody}</svg>
</svg>`
  const png = new Resvg(sidebar).render().asPng()
  const bmp = await (await Jimp.read(Buffer.from(png))).getBuffer(JimpMime.bmp)
  mkdirSync(join(root, 'src-tauri/windows'), { recursive: true })
  writeFileSync(join(root, 'src-tauri/windows/installer-sidebar.bmp'), bmp)
}

console.log(`accent ${accentHex}: filled ${css(colours.light.fill)} (light) and ${css(colours.dark.fill)} (dark); glyph ${glyph} in ${glyphColor}`)
