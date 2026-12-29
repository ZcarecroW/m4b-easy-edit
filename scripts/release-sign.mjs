// The owner's part of a release: pnpm release:sign [v1.0.0]
// Takes the files from the draft that .github/workflows/release.yml has made, checks GitHub's proof that exactly this
// workflow built them from exactly the commit this tag has on this PC, signs them with the updater key and adds latest.json, which installed apps
// ask for updates. The key stays on this PC (~/.tauri/m4b-easy-edit.key; TAURI_SIGNING_PRIVATE_KEY_PASSWORD if it has a
// password). Publishing is left to a person.
// The tag is never fetched here: somebody who has taken over the GitHub account could move it to a commit of their own.
import { execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { homedir, tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { verifyUpdate } from './verify-update.mjs'

const REPO = 'ZcarecroW/m4b-easy-edit'
const root = resolve(import.meta.dirname, '..')
const tag = process.argv[2] ?? `v${JSON.parse(readFileSync(join(root, 'package.json'), 'utf8')).version}`
const version = tag.replace(/^v/, '')
const key = process.env.M4B_EASY_EDIT_KEY ?? join(homedir(), '.tauri', 'm4b-easy-edit.key')
/** Which file is for which installation (names of the updater: system-processor-package). */
const KINDS = [
  { ending: '-setup.exe', targets: ['windows-x86_64', 'windows-x86_64-nsis'] },
  { ending: '.AppImage', targets: ['linux-x86_64', 'linux-x86_64-appimage'] },
  { ending: '.deb', targets: ['linux-x86_64-deb'] },
  { ending: '.rpm', targets: ['linux-x86_64-rpm'] },
]
// Thrown, so that the temporary folder goes away in any case
const fail = (message) => {
  throw new Error(message)
}
process.on('uncaughtException', (error) => {
  console.error(`release: ${error.message}`)
  process.exitCode = 1
})
const gh = (...args) => execFileSync('gh', args, { encoding: 'utf8' })

const commit = (() => {
  try {
    return execFileSync('git', ['rev-parse', '--verify', '--end-of-options', `refs/tags/${tag}^{commit}`], { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim()
  } catch {
    return fail(`there is no tag ${tag} on this PC - only what was tagged here is signed`)
  }
})()

if (!existsSync(key)) fail(`the private key ${key} is missing - only the project owner can sign a release`)
const release = JSON.parse(gh('release', 'view', tag, '-R', REPO, '--json', 'isDraft,isPrerelease,body,url'))
if (!release.isDraft) fail(`${tag} is published already`)
if (release.isPrerelease !== version.includes('-')) fail(`${tag}: a version with a suffix has to be a pre-release, every other one not`)

const folder = mkdtempSync(join(tmpdir(), 'm4b-easy-edit-release-'))
try {
  gh('release', 'download', tag, '-R', REPO, '--dir', folder, ...KINDS.flatMap(({ ending }) => ['--pattern', `*${ending}`]))
  const files = readdirSync(folder)
  const platforms = {}
  const upload = []
  for (const { ending, targets } of KINDS) {
    const [name, ...others] = files.filter((file) => file.endsWith(ending))
    if (!name || others.length || !name.includes(version)) fail(`expected one *${ending} of ${version}, found: ${files.join(', ')}`)
    const file = join(folder, name)
    gh('attestation', 'verify', file, '-R', REPO, '--signer-workflow', `${REPO}/.github/workflows/release.yml`, '--source-ref', `refs/tags/${tag}`, '--source-digest', commit, '--signer-digest', commit, '--deny-self-hosted-runners')
    console.log(`${name}: built by GitHub from ${tag}, commit ${commit.slice(0, 12)}`)

    const password = process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? ''
    const tauri = [join(root, 'node_modules/@tauri-apps/cli/tauri.js'), 'signer', 'sign', '-f', key, '-p', password, '--app-version', version, file]
    execFileSync(process.execPath, tauri, { stdio: ['ignore', 'ignore', 'inherit'] })
    verifyUpdate(file, version)
    const signature = readFileSync(`${file}.sig`, 'utf8').trim()
    const url = `https://github.com/${REPO}/releases/download/${tag}/${encodeURIComponent(name)}`
    for (const target of targets) platforms[target] = { signature, url }
    upload.push(`${file}.sig`)
  }
  // What stands below the line is about installing: nothing for people who have the app already.
  const [notes] = release.body.replaceAll('\r\n', '\n').split('\n---\n')
  const latest = { version, notes: notes.trim(), pub_date: new Date().toISOString(), platforms }
  writeFileSync(join(folder, 'latest.json'), `${JSON.stringify(latest, null, 2)}\n`)
  gh('release', 'upload', tag, '-R', REPO, '--clobber', ...upload, join(folder, 'latest.json'))
  console.log(`Signed. Test the installers, then publish the draft: ${release.url}`)
} finally {
  rmSync(folder, { recursive: true, force: true })
}