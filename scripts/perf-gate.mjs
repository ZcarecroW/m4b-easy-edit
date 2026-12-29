#!/usr/bin/env node
// Performance gate: measures the release build against perf-budget.json; exit code 1 stops the
// release (`pnpm release` runs it first).
//   pnpm perf                 build, then measure
//   pnpm perf --skip-build    measure the last release build
// Sizes are checked on every system; start, memory, idle CPU and unloading on Windows
// (scripts/perf-probe.ps1). Do not use the computer meanwhile (about two minutes).
// A copy under another name is measured, so an installed one can go on running. What the app must find in its data
// folder to start as usual (settings that skip the welcome and ask no server, for example) lies in scripts/perf-seed.
import { execFileSync, execSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { gzipSync } from 'node:zlib'

const root = resolve(import.meta.dirname, '..')
const read = (path) => JSON.parse(readFileSync(join(root, path), 'utf8'))
const budget = read('perf-budget.json')
const rows = []
/** `limit`: a budget number (at most) or true (must hold). */
function check(label, value, limit, unit = '') {
  const ok = limit === true ? value === true : typeof value === 'number' && value <= limit
  rows.push({ label, value: value ?? 'not measured', limit: limit === true ? 'yes' : `≤ ${limit}`, unit, ok })
}

if (!process.argv.includes('--skip-build')) execSync('pnpm bundle:local', { cwd: root, stdio: 'inherit' })

// First screen: what index.html loads itself (lazy routes and import() do not count).
const html = readFileSync(join(root, 'dist/index.html'), 'utf8')
const scripts = [...html.matchAll(/(?:src|href)="(?:\.?\/)?(assets\/[^"]+\.js)"/g)].map((m) => m[1])
const gzip = [...new Set(scripts)].reduce((sum, file) => sum + gzipSync(readFileSync(join(root, 'dist', file))).length, 0)
check('JavaScript of the first screen (gzip)', scripts.length ? Math.round(gzip / 1024) : undefined, budget.initialJsGzipKB, 'KB')

const target = process.env.CARGO_TARGET_DIR ? resolve(root, process.env.CARGO_TARGET_DIR) : join(root, existsSync(join(root, 'Cargo.toml')) ? 'target' : 'src-tauri/target')
const bundle = join(target, 'release/bundle')
const { version } = read('package.json')
const installers = existsSync(bundle)
  ? readdirSync(bundle, { recursive: true }).filter((f) => f.includes(version) && /(-setup\.exe|\.dmg|\.AppImage|\.deb)$/.test(f))
  : []
for (const file of installers) {
  check(file.split(/[\\/]/).pop(), Math.round(statSync(join(bundle, file)).size / 104857.6) / 10, budget.installerMB, 'MB')
}
if (!installers.length) check(`Installer ${version}`, undefined, budget.installerMB, 'MB')

if (process.platform === 'win32') {
  const name = /^name = "(.+)"$/m.exec(readFileSync(join(root, 'src-tauri/Cargo.toml'), 'utf8'))[1]
  const dir = mkdtempSync(join(tmpdir(), 'fabula-perf-'))
  const copy = join(target, 'release', `${name}-perf.exe`)
  const seed = join(root, 'scripts/perf-seed')
  try {
    const out = join(dir, 'perf.json')
    copyFileSync(join(target, 'release', `${name}.exe`), copy)
    execFileSync(
      'pwsh',
      ['-NoProfile', '-File', join(root, 'scripts/perf-probe.ps1'), '-Exe', copy, ...(existsSync(seed) ? ['-Seed', seed] : []), '-IdleSeconds', '15', '-Json', out],
      { stdio: ['ignore', 'ignore', 'inherit'] },
    )
    const m = JSON.parse(readFileSync(out, 'utf8'))
    check('First start', m.coldStartMs, budget.coldStartMs, 'ms')
    check('Start (median)', m.warmStartMsMedian, budget.warmStartMsMedian, 'ms')
    check('Memory with interface', m.privateMBMedian, budget.privateMBMedian, 'MB')
    check('CPU while idle (median)', m.idleCpuPctMedian, budget.idleCpuPctMedian, '% of a core')
    check('Minimized for long: interface unloaded', m.minimized.unloaded, true)
    check('Minimized for long: still in the taskbar', m.minimized.inTaskbar, true)
    check('Minimized for long: memory', m.minimized.privateMB, budget.minimizedPrivateMB, 'MB')
    check('Minimized for long: efficiency mode', m.minimized.efficiency, true)
    check('Back from the taskbar', m.minimized.restoreMs, budget.restoreMs, 'ms')
    check('Full speed again', m.minimized.efficiencyAfterRestore === false, true)
    check('Unloaded and back four times without hanging', m.minimized.rounds === 4, true)
  } finally {
    rmSync(copy, { force: true })
    rmSync(dir, { recursive: true, force: true })
  }
} else console.log('Start, memory and idle CPU are measured on Windows only.')

console.log(rows.map((r) => `${r.ok ? '✓' : '✗'} ${r.label}: ${r.value === true ? 'yes' : r.value === false ? 'no' : r.value} ${r.unit} (${r.limit})`).join('\n'))
const failed = rows.filter((r) => !r.ok).length
if (failed) {
  console.error(`\n${failed} of ${rows.length} limits missed (perf-budget.json) - no release.`)
  process.exit(1)
}
