// `pnpm release` (prompt) or `pnpm release patch|minor|major|1.4.0`:
// bumps package.json, syncs Cargo.toml/Cargo.lock, writes CHANGELOG.md, commits, tags vX.Y.Z and
// pushes - the tag starts .github/workflows/release.yml. Needs a clean working tree.
import { execSync } from 'node:child_process'
import { defineConfig } from 'bumpp'

export default defineConfig({
  files: ['package.json'],
  commit: 'chore(release): v{version}',
  tag: 'v{version}',
  push: true,
  all: true, // include Cargo.toml, Cargo.lock and CHANGELOG.md written by the hook below
  execute: (operation) => {
    const version = operation.state.newVersion
    execSync(`node scripts/sync-cargo-version.mjs ${version}`, { stdio: 'inherit' })
    execSync(`pnpm exec git-cliff --tag v${version} -o CHANGELOG.md`, { stdio: 'inherit' })
  },
})
