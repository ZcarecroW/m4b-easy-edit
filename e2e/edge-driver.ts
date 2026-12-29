// Windows: provide msedgedriver matching the installed WebView2 runtime.
// WebdriverIO's own `edgedriver` package downloads the official binary for exactly that version.
import { execFileSync } from 'node:child_process'
import { join } from 'node:path'
import { download } from 'edgedriver'

const WEBVIEW2_CLIENT = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'

/** Installed WebView2 runtime version (machine-wide or per-user install). */
export function webView2Version(): string | undefined {
  for (const hive of [
    `HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\${WEBVIEW2_CLIENT}`,
    `HKCU\\Software\\Microsoft\\EdgeUpdate\\Clients\\${WEBVIEW2_CLIENT}`,
  ]) {
    try {
      const out = execFileSync('reg', ['query', hive, '/v', 'pv'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] })
      const version = /pv\s+REG_SZ\s+([\d.]+)/.exec(out)?.[1]
      if (version && version !== '0.0.0.0') return version
    } catch {
      // key not present in this hive
    }
  }
  return undefined
}

/** True when this process runs with a high integrity level (elevated / admin). */
export function isElevated(): boolean {
  try {
    // System32's whoami: in Git Bash `whoami` on PATH is MSYS's (prints the user name, no groups)
    const whoami = join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', 'whoami.exe')
    const out = execFileSync(whoami, ['/groups'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] })
    return out.includes('S-1-16-12288') || out.includes('S-1-16-16384') // High / System
  } catch {
    return false
  }
}

/** Path to a cached msedgedriver for the WebView2 version, or undefined off Windows. */
export async function ensureEdgeDriver(cacheDir: string): Promise<string | undefined> {
  if (process.platform !== 'win32') return undefined
  const version = webView2Version()
  if (!version) throw new Error('WebView2 runtime not found - install it or run the app once')
  return download(version, join(cacheDir, version))
}
