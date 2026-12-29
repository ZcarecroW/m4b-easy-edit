#!/usr/bin/env node
// Checks an update file the way installed apps do: its signature must belong to the public key in tauri.conf.json,
// fit the file and name the version. A release signed with another key would be refused by every installed copy.
//   node scripts/verify-update.mjs <installer.exe> <version>     (the signature lies beside it: <installer.exe>.sig)
// Format: minisign (https://jedisct1.github.io/minisign/), written by `tauri build` / `tauri signer sign`.
import { createHash, createPublicKey, verify } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'

const root = resolve(import.meta.dirname, '..')
const lines = (base64) => Buffer.from(base64, 'base64').toString('utf8').trim().split(/\r?\n/)

/** Throws with the reason when an installed app would refuse the update. */
export function verifyUpdate(file, version) {
  const config = JSON.parse(readFileSync(join(root, 'src-tauri/tauri.conf.json'), 'utf8'))
  const [, publicLine] = lines(config.plugins.updater.pubkey)
  const publicKey = Buffer.from(publicLine, 'base64')
  // "Ed" + key id (8 bytes) + Ed25519 key (32 bytes); node wants it as DER.
  const key = createPublicKey({ key: Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), publicKey.subarray(10)]), format: 'der', type: 'spki' })

  const [, signatureLine, trusted, globalLine] = lines(readFileSync(`${file}.sig`, 'utf8').trim())
  const signature = Buffer.from(signatureLine, 'base64')
  if (!signature.subarray(2, 10).equals(publicKey.subarray(2, 10))) throw new Error('signed with another key than the one in tauri.conf.json')
  if (signature.subarray(0, 2).toString() !== 'ED') throw new Error('unknown kind of signature')
  const hash = createHash('blake2b512').update(readFileSync(file)).digest()
  if (!verify(null, hash, key, signature.subarray(10))) throw new Error('the signature does not fit the file')
  const comment = trusted.replace(/^trusted comment: /, '')
  const signed = Buffer.concat([signature.subarray(10), Buffer.from(comment, 'utf8')])
  if (!verify(null, signed, key, Buffer.from(globalLine, 'base64'))) throw new Error('the comment of the signature was changed')
  if (!comment.split('\t').includes(`version:${version}`)) throw new Error(`the signature does not name version ${version}: ${comment}`)
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const [file, version] = process.argv.slice(2)
  try {
    verifyUpdate(file, version)
    console.log(`installed apps will accept ${file} as ${version}`)
  } catch (error) {
    console.error(`update refused: ${error.message}`)
    process.exit(1)
  }
}
