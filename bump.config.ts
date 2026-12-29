// `pnpm release` (prompt) or `pnpm release patch|minor|major|1.4.0`: bumps package.json, syncs Cargo.toml/Cargo.lock,
// commits, tags vX.Y.Z and pushes - the tag starts .github/workflows/release.yml. Needs a clean working tree.
import { execSync } from 'node:child_process'
import { existsSync } from 'node:fs'
import { defineConfig } from 'bumpp'

export default defineConfig({
  files: ['package.json'],
  commit: 'Version {version}',
  tag: 'v{version}',
  push: true,
  all: true, // include Cargo.toml and Cargo.lock, written by the hook below
  execute: (operation) => {
    const version = operation.state.newVersion
    const notes = `.github/release-notes/v${version}.md`
    if (!existsSync(notes)) throw new Error(`Write ${notes} first: people read it in the app before they update.`)
    execSync(`node scripts/sync-cargo-version.mjs ${version}`, { stdio: 'inherit' })
  },
})