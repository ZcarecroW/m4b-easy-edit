import { mockIPC } from '@tauri-apps/api/mocks'
import { describe, expect, it } from 'vitest'
import type { AppInfo } from '@/bindings/AppInfo'
import { api, IpcError } from './ipc'

const info: AppInfo = { version: '1.0.0', os: 'windows', updatesItself: true, arch: 'x86_64' }

describe('ipc', () => {
  it('returns typed command results', async () => {
    mockIPC((cmd) => (cmd === 'app_info' ? info : undefined))
    await expect(api.appInfo()).resolves.toEqual(info)
  })

  it('maps serialized Rust errors to IpcError with kind', async () => {
    mockIPC(() => {
      throw { kind: 'damaged', message: 'the file ends in the middle' }
    })
    const error = await api.openBooks(['a.m4b']).catch((e: unknown) => e)
    expect(error).toBeInstanceOf(IpcError)
    expect(error).toMatchObject({ kind: 'damaged', message: 'the file ends in the middle' })
  })

  it('passes camelCase arguments to Rust', async () => {
    let received: Record<string, unknown> | undefined
    mockIPC((_cmd, args) => {
      received = args as Record<string, unknown>
    })
    await api.loudness(5, 3, 1, () => {})
    expect(received).toMatchObject({ job: 5, book: 3, channels: 1 })
    expect(received).toHaveProperty('onProgress')
  })
})