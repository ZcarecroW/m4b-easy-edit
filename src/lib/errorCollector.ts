// Collects uncaught errors of the webview in `window.__fabulaErrors`, so E2E specs can assert
// that a flow produced none (`browser.execute(() => window.__fabulaErrors)`). Catches what the
// devtools console would show and nobody sees in a release window: module evaluation errors
// (e.g. `freezePrototype` TypeErrors at import), uncaught exceptions, unhandled rejections and
// errors that Vue catches in components and failed route loads (both never reach `window`: Vue and
// Vue Router only log them - see `vueErrorHandler` and `router.onError(routerErrorHandler)`).

export interface CollectedError {
  source: 'error' | 'unhandledrejection' | 'vue' | 'router' | 'i18n'
  message: string
}

declare global {
  interface Window {
    __fabulaErrors?: CollectedError[]
  }
}

export function describeError(error: unknown): string {
  if (error instanceof Error) return `${error.name}: ${error.message}`
  if (typeof error === 'string') return error
  try {
    return JSON.stringify(error) ?? String(error)
  } catch {
    return String(error)
  }
}

export function recordError(source: CollectedError['source'], error: unknown, target: Window = window) {
  ;(target.__fabulaErrors ??= []).push({ source, message: describeError(error) })
}

/** Idempotent; returns the live array. */
export function installErrorCollector(target: Window = window): CollectedError[] {
  if (target.__fabulaErrors) return target.__fabulaErrors
  const errors: CollectedError[] = []
  target.__fabulaErrors = errors
  target.addEventListener('error', (event: ErrorEvent) => {
    errors.push({ source: 'error', message: describeError(event.error ?? event.message) })
  })
  target.addEventListener('unhandledrejection', (event: PromiseRejectionEvent) => {
    errors.push({ source: 'unhandledrejection', message: describeError(event.reason) })
  })
  return errors
}

/** `app.config.errorHandler`: Vue swallows component errors (console only) - record them too. */
export function vueErrorHandler(error: unknown, _instance: unknown, info: string) {
  recordError('vue', error instanceof Error ? new Error(`${error.message} (${info})`) : error)
  console.error(error)
}

/** `router.onError`: a lazy route whose chunk throws at import (e.g. a library that breaks under
 * `freezePrototype`) only logs "Uncaught error during route navigation" - record it. */
export function routerErrorHandler(error: unknown) {
  recordError('router', error)
  console.error(error)
}

/** vue-i18n `missing` handler for debug builds: a missing key fails the E2E error check (production
 * bundles contain no `[intlify] Not found` warning). With a handler set vue-i18n no longer warns, so
 * the console hint for `pnpm tauri dev` is logged here. */
export function missingKeyHandler(locale: string, key: string) {
  recordError('i18n', `missing key "${key}" in "${locale}"`)
  console.warn(`[i18n] missing key "${key}" in "${locale}"`)
}