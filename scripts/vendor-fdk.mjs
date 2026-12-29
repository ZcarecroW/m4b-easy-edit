#!/usr/bin/env node
// Copies Fraunhofer's codecs (github.com/mstorsjo/fdk-aac) into vendor/fdk-aac, byte for byte:
//
//   node scripts/vendor-fdk.mjs v3.0.0
//
// Afterwards write the new tag and commit into vendor/README.md and run `pnpm check`.
import { execFileSync } from 'node:child_process'
import { cpSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const tag = process.argv[2]
if (!/^v\d+\.\d+\.\d+$/.test(tag ?? '')) {
  console.error('Usage: node scripts/vendor-fdk.mjs <tag>, for example v3.0.0')
  process.exit(1)
}

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const target = join(root, 'vendor', 'fdk-aac')
const clone = mkdtempSync(join(tmpdir(), 'm4b-easy-edit-fdk-'))
try {
  // Without autocrlf: Git for Windows would change every line ending, and "unmodified" would not be true.
  const git = (...args) => execFileSync('git', ['-c', 'core.autocrlf=false', '-c', 'advice.detachedHead=false', ...args], { encoding: 'utf8' })
  git('clone', '--quiet', '--depth', '1', '--branch', tag, 'https://github.com/mstorsjo/fdk-aac.git', clone)
  const commit = git('-C', clone, 'rev-parse', 'HEAD').trim()
  rmSync(target, { recursive: true, force: true })
  cpSync(clone, target, {
    recursive: true,
    filter: (path) => !/[\\/]\.git(hub)?([\\/]|$)/.test(path.slice(clone.length)),
  })
  console.log(`vendor/fdk-aac is now ${tag}, commit ${commit}`)
} finally {
  rmSync(clone, { recursive: true, force: true })
}
