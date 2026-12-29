#!/usr/bin/env node
// Copies the app version into src-tauri/Cargo.toml ([package] version) and refreshes Cargo.lock.
// package.json stays the single source of truth (tauri.conf.json reads it via "version": "../package.json").
//
//   node scripts/sync-cargo-version.mjs [version] [path/to/Cargo.toml]
//
// version defaults to package.json "version"; the manifest defaults to src-tauri/Cargo.toml.
// Used as the bumpp `execute` hook (see fabula-release references/github-releases.md), works standalone too.
// Only the `version = "..."` line of the [package] table is touched (no global find-and-replace,
// so dependencies that happen to share the old version string stay untouched).
import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'

const version = process.argv[2] ?? JSON.parse(readFileSync('package.json', 'utf8')).version
const manifest = process.argv[3] ?? 'src-tauri/Cargo.toml'

if (!/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/.test(version)) {
  throw new Error(`Not a semver version: "${version}"`)
}

const text = readFileSync(manifest, 'utf8')
const eol = text.includes('\r\n') ? '\r\n' : '\n'
const lines = text.split(/\r?\n/)

let inPackage = false
let found = false
let changed = false
for (let i = 0; i < lines.length; i++) {
  const header = lines[i].match(/^\s*\[\[?([^\]]+)\]\]?\s*(?:#.*)?$/)
  if (header) {
    inPackage = header[1].trim() === 'package'
    continue
  }
  if (!inPackage) continue
  if (/^\s*version\.workspace\s*=/.test(lines[i]) || /^\s*version\s*=\s*\{/.test(lines[i])) {
    throw new Error(`${manifest}: [package] version is inherited from the workspace - bump the workspace manifest instead`)
  }
  const m = lines[i].match(/^(\s*version\s*=\s*")([^"]*)(".*)$/)
  if (m) {
    found = true
    if (m[2] !== version) {
      lines[i] = `${m[1]}${version}${m[3]}`
      changed = true
    }
    inPackage = false // first version line of [package] only
  }
}

if (!found) throw new Error(`${manifest}: no version = "..." line in [package]`)

if (changed) {
  writeFileSync(manifest, lines.join(eol))
  // Rewrites only the workspace members' entries in Cargo.lock (documented use of --workspace).
  execFileSync('cargo', ['update', '--workspace', '--offline', '--manifest-path', manifest], { stdio: 'inherit' })
  console.log(`${manifest}: version -> ${version}`)
} else {
  console.log(`${manifest}: already at ${version}`)
}
