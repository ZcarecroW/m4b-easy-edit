// Builds the local Iconify collection `nucleo` from the SVGs in icons/nucleo/.
// Export SVGs with the nucleo-icon-workflow skill (`nucleo.mjs get core/<name> --size 24
// --out-dir icons/nucleo`), then run `pnpm icons`. Result: src/icons/nucleo.json, registered
// in src/main.ts, usable everywhere as `nucleo:<name>` (UIcon, `icon` props, ui.icons).
import { mkdir, writeFile } from 'node:fs/promises'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { cleanupSVG, importDirectorySync, isEmptyColor, parseColors, runSVGO } from '@iconify/tools'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const source = resolve(root, 'icons/nucleo')
const target = resolve(root, 'src/icons/nucleo.json')

const iconSet = importDirectorySync(source, { prefix: 'nucleo' })

iconSet.forEachSync((name, type) => {
  if (type !== 'icon') return
  const svg = iconSet.toSVG(name)
  if (!svg) {
    iconSet.remove(name)
    return
  }
  try {
    cleanupSVG(svg)
    // Monotone icons: every colour becomes currentColor so icons follow the text colour.
    parseColors(svg, {
      defaultColor: 'currentColor',
      callback: (_attr, colorStr, color) => (!color || isEmptyColor(color) ? colorStr : 'currentColor'),
    })
    runSVGO(svg)
  } catch (error) {
    console.error(`nucleo:${name} skipped -`, error)
    iconSet.remove(name)
    return
  }
  iconSet.fromSVG(name, svg)
})

await mkdir(dirname(target), { recursive: true })
await writeFile(target, `${JSON.stringify(iconSet.export(), null, 2)}\n`)
console.log(`nucleo: ${iconSet.count()} icons -> ${target}`)
