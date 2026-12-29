// Collects the licence texts of everything that is linked or bundled into the program, for the file that is installed
// with it (src-tauri/LICENCES.txt, opened by "About"): `pnpm licences` after dependencies have changed. MIT, BSD, Apache
// and Fraunhofer's licence all ask for that. `--check` writes nothing and fails if the file is out of date (CI).
import { execFileSync } from 'node:child_process'
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { build } from 'vite'

const root = resolve(import.meta.dirname, '..')
const target = join(root, 'src-tauri/LICENCES.txt')
const read = (file) => readFileSync(file, 'utf8').replaceAll('\r\n', '\n').trim()

/** The licence files of a package. Of "MIT OR Apache-2.0" the shorter one is chosen: MIT. */
function texts(folder) {
  const files = readdirSync(folder, { withFileTypes: true })
    .filter((one) => one.isFile() && /^(licen[cs]e|copying|notice|copyright|unlicen[cs]e|ofl)/i.test(one.name) && !/\.(rs|js|ts|html|json|spdx)$/i.test(one.name))
    .map((one) => one.name)
    .sort()
  const mit = files.filter((name) => /mit/i.test(name))
  const chosen = mit.length ? [...mit, ...files.filter((name) => /^(notice|copyright)/i.test(name))] : files
  return chosen.map((name) => read(join(folder, name)))
}

/** Crates that are linked into the program: no build scripts, no test helpers. */
function crates(platform) {
  const metadata = JSON.parse(
    execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', platform, '--manifest-path', join(root, 'src-tauri/Cargo.toml')], {
      maxBuffer: 1 << 28,
      encoding: 'utf8',
    }),
  )
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]))
  const linked = new Set()
  const open = [metadata.resolve.root]
  while (open.length) {
    const id = open.pop()
    if (linked.has(id)) continue
    linked.add(id)
    for (const dep of nodes.get(id)?.deps ?? []) if (dep.dep_kinds.some((kind) => kind.kind === null)) open.push(dep.pkg)
  }
  return metadata.packages
    .filter((one) => linked.has(one.id) && one.source !== null)
    .map((one) => ({ name: `${one.name} ${one.version}`, licence: one.license ?? 'see its source', from: one.repository, folder: dirname(one.manifest_path) }))
}

/** npm packages of which something is in the built interface. */
async function modules() {
  const files = new Set()
  await build({
    root,
    logLevel: 'error',
    build: { write: false },
    plugins: [{ name: 'which-packages', generateBundle() { for (const id of this.getModuleIds()) files.add(id) } }],
  })
  // Tailwind puts its own style sheet in without telling the bundler.
  files.add(join(root, 'node_modules/tailwindcss/package.json'))
  const found = new Map()
  for (const id of files) {
    const file = id.replace(/^\0/, '').split('?')[0].replaceAll('\\', '/')
    if (!file.includes('/node_modules/')) continue
    let folder = dirname(file)
    while (folder.includes('/node_modules/') && !(existsSync(join(folder, 'package.json')) && JSON.parse(readFileSync(join(folder, 'package.json'), 'utf8')).version)) folder = dirname(folder)
    if (!folder.includes('/node_modules/')) continue
    const { name, version, license, homepage } = JSON.parse(readFileSync(join(folder, 'package.json'), 'utf8'))
    found.set(`${name} ${version}`, { name: `${name} ${version}`, licence: license ?? 'see its source', from: homepage, folder })
  }
  return [...found.values()]
}

const fraunhofer = ['NOTICE', 'xhe-aac/NOTICE', 'rust/NOTICE'].map((file) => read(join(root, 'vendor/fdk-aac', file)))
const packages = new Map()
for (const one of [...crates('x86_64-pc-windows-msvc'), ...crates('x86_64-unknown-linux-gnu'), ...(await modules())]) packages.set(one.name, one)

// The same text only once
const groups = new Map([
  ['fraunhofer', { names: ['Fraunhofer FDK AAC 3.0.0 (audio codecs)', 'complete source code: https://github.com/ZcarecroW/m4b-easy-edit/tree/main/vendor/fdk-aac'], text: [...new Set(fraunhofer)].join('\n\n') }],
])
const bare = []
for (const one of [...packages.values()].sort((a, b) => (a.name < b.name ? -1 : 1))) {
  const own = texts(one.folder)
  if (!own.length) bare.push(`${one.name} (${one.licence}) ${one.from ?? ''}`.trim())
  for (const text of own) {
    const key = text.replace(/\s+/g, ' ').toLowerCase()
    const group = groups.get(key) ?? { text, names: [] }
    if (!group.names.includes(one.name)) group.names.push(one.name)
    groups.set(key, group)
  }
}
const line = '-'.repeat(100)
const parts = [...groups.values()].map(({ text, names }) => `${line}\n${names.join('\n')}\n${line}\n\n${text}\n`)
const content = `M4B Easy Edit itself: MIT licence, https://github.com/ZcarecroW/m4b-easy-edit
Symbols: Nucleo (https://nucleoapp.com), used under a licence for this program.
It is built on the work of these ${packages.size + 1} projects. Their licences:

${parts.join('\n')}
${line}\nWithout a licence file of their own; the licence they name is in brackets\n${line}\n\n${bare.join('\n')}\n`

const old = existsSync(target) ? readFileSync(target, 'utf8').replaceAll('\r\n', '\n') : ''
console.log(`${packages.size + 1} projects, ${groups.size} licence texts, ${bare.length} without one, ${Math.round(content.length / 1024)} KB`)
if (process.argv.includes('--check')) {
  if (old !== content) {
    console.error('src-tauri/LICENCES.txt is out of date: run `pnpm licences` and commit it.')
    process.exit(1)
  }
} else if (old !== content) writeFileSync(target, content)