// End-to-end tests against the real app (WebdriverIO + @wdio/tauri-service).
// Provider 'external' = tauri-driver + the platform WebDriver (msedgedriver on Windows,
// WebKitWebDriver on Linux). macOS needs the embedded provider (tauri-plugin-wdio-webdriver 2 in the
// app, never in a release build) - see fabula-quality.
//
// Run: pnpm test:e2e   (pnpm build:e2e = debug binary without installer, then the specs)
import { execFileSync } from 'node:child_process'
import { cpSync, existsSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { delimiter, dirname, join, resolve } from 'node:path'
import { browser } from '@wdio/globals'
import { ensureEdgeDriver, isElevated } from './edge-driver.ts'

const root = resolve(import.meta.dirname, '..')
// A shared CARGO_TARGET_DIR (several apps, one build cache) moves the binary out of src-tauri/target.
const targetDir = process.env.CARGO_TARGET_DIR ? resolve(root, process.env.CARGO_TARGET_DIR) : join(root, 'src-tauri', 'target')
const binary = join(targetDir, 'debug', process.platform === 'win32' ? 'm4b-easy-edit.exe' : 'm4b-easy-edit')
if (!existsSync(binary)) throw new Error(`App binary not found: ${binary} - run "pnpm build:e2e" first`)
process.env.FABULA_E2E_BINARY = binary // theme.e2e.ts looks at its window
// The E2E binary keeps its data next to the exe (e2e/tauri.e2e.conf.json: appDirectoriesOverride),
// so tests never touch the user's real app data. Each run starts empty.
const appData = join(dirname(binary), 'e2e-data')
// Audiobooks to work with (pnpm build:e2e:books), and the copies every spec gets.
const madeBooks = join(root, 'src-tauri', 'target', 'e2e-books')
if (!existsSync(madeBooks)) throw new Error(`Test books not found: ${madeBooks} - run "pnpm build:e2e:books" first`)
const books = join(dirname(binary), 'e2e-books')
process.env.FABULA_E2E_BOOKS = books
function startAnew() {
  rmSync(appData, { recursive: true, force: true })
  rmSync(books, { recursive: true, force: true })
  cpSync(madeBooks, books, { recursive: true })
}

// WebView2 >= 150 ignores WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS in elevated processes, so
// msedgedriver cannot open its debug port (tauri-apps/wry#1782). Fail early with a clear hint.
if (process.platform === 'win32' && isElevated()) {
  throw new Error(
    'E2E tests cannot run elevated on Windows (WebView2 >= 150 drops the WebDriver debug port). ' +
      'Run them from a normal, non-admin terminal - or from an elevated one via `explorer.exe <script.cmd>` / `gsudo --integrity Medium`.',
  )
}

const nativeDriverPath = await ensureEdgeDriver(join(tmpdir(), 'fabula-msedgedriver'))
// The service's version check looks for msedgedriver on PATH, so put the matched one first.
if (nativeDriverPath) process.env.PATH = `${dirname(nativeDriverPath)}${delimiter}${process.env.PATH ?? ''}`

export const config: WebdriverIO.Config = {
  runner: 'local',
  specs: [join(import.meta.dirname, 'specs', '**', '*.e2e.ts')],
  maxInstances: 1,
  capabilities: [
    {
      browserName: 'tauri',
      'tauri:options': { application: binary },
    } as WebdriverIO.Capabilities,
  ],
  services: [
    [
      '@wdio/tauri-service',
      {
        driverProvider: 'external',
        autoInstallTauriDriver: true, // cargo install tauri-driver when missing
        autoDownloadEdgeDriver: true, // fallback; the driver matched in edge-driver.ts is found first
        ...(nativeDriverPath ? { nativeDriverPath } : {}),
      },
    ],
  ],
  // Without tauri-plugin-wdio the service logs harmless warnings; the results are what counts.
  logLevel: 'error',
  waitforTimeout: 15000,
  connectionRetryTimeout: 120000,
  connectionRetryCount: 2,
  framework: 'mocha',
  reporters: ['spec'],
  mochaOpts: { ui: 'bdd', timeout: 60000 },
  // @wdio/tauri-service does not always stop the tauri-driver it spawned (each one keeps
  // a console window open on Windows). Kill this run's drivers when the run ends.
  // Every spec file starts with empty app data and untouched books (nothing of one spec must leak into
  // the next one); runs in the worker before its session starts the app.
  beforeSession: startAnew,
  // Not in `before`: WebdriverIO runs that at the same time as the service's own `before`, and
  // WebKitWebDriver 2.52 (Ubuntu 24.04) never answers one of two scripts that overlap - 120 s of waiting,
  // and the app of that session outlives it, so the next session cannot start.
  beforeSuite: async () => {
    // @wdio/tauri-service 2.0 looks for the focused window through tauri-plugin-wdio before every
    // element command - 5 s of waiting each time when the app does not contain the plugin (ours does
    // not). An explicit choice of the window switches that off for the session.
    await browser.switchToWindow(await browser.getWindowHandle())
    // Test files are compiled with esbuild's `keepNames`: named functions inside browser.execute() call
    // `__name`, which the service's script wrapper does not bring along (2.0).
    await browser.execute('window.__name ??= (fn) => fn')
  },
  before: (_capabilities, _specs, browser) => {
    if (process.platform !== 'linux') return
    // WebKitWebDriver (Linux) returns '' from Get Element Text for every element with `overflow: hidden`
    // (WebKit bug 270215) - Tailwind `truncate`, Nuxt UI labels, select options. getText() and with it
    // expect(...).toHaveText() then fall back to the element's innerText.
    browser.overwriteCommand(
      'getText',
      async function (this: WebdriverIO.Element, original: () => Promise<string>) {
        const text = await original()
        return text || browser.execute((el: unknown) => (el as HTMLElement).innerText, this)
      },
      { attachToElement: true },
    )
  },
  onComplete: () => {
    killSpawnedDrivers()
    for (const folder of [appData, books]) rmSync(folder, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 })
  },
}

function killSpawnedDrivers() {
  try {
    if (process.platform === 'win32') {
      const filter = `Name='tauri-driver.exe' and ParentProcessId=${process.pid}`
      execFileSync('powershell', ['-NoProfile', '-Command', `Get-CimInstance Win32_Process -Filter "${filter}" | ForEach-Object { taskkill /F /T /PID $_.ProcessId }`], { stdio: 'ignore' })
    } else {
      execFileSync('pkill', ['-P', String(process.pid), 'tauri-driver'], { stdio: 'ignore' })
    }
  } catch {
    // nothing left to kill
  }
}
