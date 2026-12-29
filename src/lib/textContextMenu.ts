// What a right-click may offer, decided per target. The browser's own menu (Back, Reload, Print,
// Inspect …) never shows; the app's menu offers clipboard actions only where they make sense:
// - text fields (input, textarea) and contenteditable: cut / copy / paste / select all
// - elements with `data-copy-value="…"` (an ID, a path, a version): copy that value
// - selected text inside `.selectable` content: copy
// Everything else (chrome, buttons, lists, empty space) gets no menu - unless the element sits in
// its own UContextMenu marked with `data-context-menu`, which then decides.

export type TextAction = 'cut' | 'copy' | 'paste' | 'selectAll' | 'copyValue'

export interface TextTarget {
  kind: 'field' | 'editable' | 'value' | 'text'
  element: HTMLElement
  /** Selected text at the moment of the right-click. */
  selected: string
  /** Field selection (input/textarea) to restore before cut/paste. */
  start: number
  end: number
  /** contenteditable / page selection to restore. */
  range: Range | null
  readonly: boolean
  /** Passwords can be pasted into, never copied out of. */
  secret: boolean
  copyValue: string | null
}

const TEXT_INPUTS = new Set(['text', 'search', 'email', 'url', 'tel', 'password', 'number', ''])

function isTextField(el: Element): el is HTMLInputElement | HTMLTextAreaElement {
  if (el instanceof HTMLTextAreaElement) return true
  return el instanceof HTMLInputElement && TEXT_INPUTS.has(el.type)
}

function fieldSelection(field: HTMLInputElement | HTMLTextAreaElement) {
  // number inputs have no selection API (selectionStart throws/returns null)
  try {
    const start = field.selectionStart ?? 0
    const end = field.selectionEnd ?? start
    return { start, end, selected: field.value.slice(start, end) }
  } catch {
    return { start: 0, end: 0, selected: '' }
  }
}

function pageSelection(): { selected: string; range: Range | null } {
  const selection = window.getSelection()
  if (!selection || selection.rangeCount === 0 || selection.isCollapsed) return { selected: '', range: null }
  return { selected: selection.toString(), range: selection.getRangeAt(0).cloneRange() }
}

/** Classifies the right-clicked element; null = no menu. */
export function describeTarget(start: EventTarget | null): TextTarget | null {
  if (!(start instanceof Element)) return null
  const base = { range: null, readonly: false, secret: false, copyValue: null, start: 0, end: 0, selected: '' }

  const field = start.closest('input, textarea')
  if (field && isTextField(field)) {
    if (field.disabled) return null
    return {
      ...base,
      kind: 'field',
      element: field,
      ...fieldSelection(field),
      readonly: field.readOnly,
      secret: field instanceof HTMLInputElement && field.type === 'password',
    }
  }

  const editable = start.closest<HTMLElement>('[contenteditable="true"], [contenteditable=""], [contenteditable="plaintext-only"]')
  if (editable) return { ...base, kind: 'editable', element: editable, ...pageSelection() }

  const valueEl = start.closest<HTMLElement>('[data-copy-value]')
  if (valueEl) return { ...base, kind: 'value', element: valueEl, copyValue: valueEl.dataset.copyValue ?? '', ...pageSelection() }

  const text = start.closest<HTMLElement>('.selectable')
  if (text) {
    const sel = pageSelection()
    if (sel.selected && sel.range && text.contains(sel.range.commonAncestorContainer)) return { ...base, kind: 'text', element: text, ...sel }
  }
  return null
}

export interface TextMenuEntry {
  action: TextAction
  disabled: boolean
}

/** Menu entries for a target, in display order ('-' = separator). */
export function textMenuEntries(target: TextTarget): (TextMenuEntry | '-')[] {
  const hasSelection = target.selected.length > 0
  switch (target.kind) {
    case 'field':
    case 'editable':
      return [
        { action: 'cut', disabled: !hasSelection || target.readonly || target.secret },
        { action: 'copy', disabled: !hasSelection || target.secret },
        { action: 'paste', disabled: target.readonly },
        '-',
        { action: 'selectAll', disabled: false },
      ]
    case 'value':
      return hasSelection
        ? [{ action: 'copy', disabled: false }, { action: 'copyValue', disabled: false }]
        : [{ action: 'copyValue', disabled: false }]
    case 'text':
      return [{ action: 'copy', disabled: !hasSelection }]
  }
}

/** Puts the caret/selection back where it was when the menu opened (the menu took focus). */
export function restoreSelection(target: TextTarget) {
  target.element.focus({ preventScroll: true })
  if (target.kind === 'field') {
    const field = target.element as HTMLInputElement | HTMLTextAreaElement
    try {
      field.setSelectionRange(target.start, target.end)
    } catch {
      // number inputs: no selection API
    }
  } else if (target.range) {
    const selection = window.getSelection()
    selection?.removeAllRanges()
    selection?.addRange(target.range)
  }
}

/**
 * Replaces the selection with `text` the way typing would: `insertText` keeps the field's undo
 * history and fires `input` (v-model updates). Fallback for engines without it.
 */
export function insertText(target: TextTarget, text: string) {
  restoreSelection(target)
  const field = target.kind === 'field' ? (target.element as HTMLInputElement | HTMLTextAreaElement) : null
  const before = field?.value
  // execCommand is deprecated but the only edit that keeps undo; test DOMs lack it or report
  // success without editing - check that the field really changed.
  const inserted = typeof document.execCommand === 'function' && document.execCommand('insertText', false, text)
  if (inserted && (!field || field.value !== before)) return
  if (field) {
    field.setRangeText(text, target.start, target.end, 'end')
    field.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: text }))
  }
}

export function selectAll(target: TextTarget) {
  target.element.focus({ preventScroll: true })
  if (target.kind === 'field') {
    ;(target.element as HTMLInputElement | HTMLTextAreaElement).select()
    return
  }
  const range = document.createRange()
  range.selectNodeContents(target.element)
  const selection = window.getSelection()
  selection?.removeAllRanges()
  selection?.addRange(range)
}
