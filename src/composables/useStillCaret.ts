import { useEventListener, useTimeoutFn } from '@vueuse/core'

/**
 * Lets the caret rest after five seconds without input, as Windows does in its own text fields (SPI_GETCARETTIMEOUT).
 * A browser blinks forever, and every blink draws the window anew: with a text field in focus that was half of what the
 * app did while nobody used it. `[data-caret="still"]` is read in desktop.css.
 *
 * On the field itself, not on the root: there the next key press would style every element of the page again
 * (17 ms with 900 sentences, against 0.5 ms).
 */
export function useStillCaret() {
  let resting: HTMLElement | null = null
  const { start } = useTimeoutFn(() => {
    const field = document.activeElement
    if (!(field instanceof HTMLElement) || !field.matches('input, textarea, [contenteditable]')) return
    resting = field
    field.dataset.caret = 'still'
  }, 5000)
  function wake() {
    delete resting?.dataset.caret
    resting = null
    start()
  }
  useEventListener(document, ['keydown', 'pointerdown', 'focusin'], wake, { capture: true, passive: true })
  useEventListener(window, 'focus', wake)
}
