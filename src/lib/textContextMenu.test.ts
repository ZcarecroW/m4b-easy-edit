import { afterEach, describe, expect, it } from 'vitest'
import { describeTarget, textMenuEntries } from './textContextMenu'

function mount(html: string) {
  document.body.innerHTML = html
}
const actions = (html: string, selector: string) => {
  mount(html)
  const target = describeTarget(document.querySelector(selector))
  return target ? textMenuEntries(target).map((e) => (e === '-' ? '-' : `${e.action}${e.disabled ? '(off)' : ''}`)) : null
}

afterEach(() => {
  document.body.innerHTML = ''
  window.getSelection()?.removeAllRanges()
})

describe('text context menu', () => {
  it('offers nothing on chrome, buttons and plain text', () => {
    expect(actions('<button id="b">Save</button>', '#b')).toBeNull()
    expect(actions('<p id="p">Label</p>', '#p')).toBeNull()
    expect(actions('<div class="selectable"><span id="s">no selection</span></div>', '#s')).toBeNull()
  })

  it('offers the clipboard in text fields, paste only when nothing is selected', () => {
    expect(actions('<input id="i" value="abc">', '#i')).toEqual(['cut(off)', 'copy(off)', 'paste', '-', 'selectAll'])
    mount('<input id="i" value="abcdef">')
    const input = document.querySelector<HTMLInputElement>('#i')!
    input.setSelectionRange(1, 3)
    const target = describeTarget(input)!
    expect(target.selected).toBe('bc')
    expect(textMenuEntries(target)).toContainEqual({ action: 'cut', disabled: false })
  })

  it('never copies out of passwords and never edits read-only fields', () => {
    expect(actions('<input id="i" type="password" value="x">', '#i')).toEqual(['cut(off)', 'copy(off)', 'paste', '-', 'selectAll'])
    expect(actions('<textarea id="t" readonly>x</textarea>', '#t')).toEqual(['cut(off)', 'copy(off)', 'paste(off)', '-', 'selectAll'])
    expect(actions('<input id="i" disabled>', '#i')).toBeNull()
    expect(actions('<input id="i" type="checkbox">', '#i')).toBeNull()
  })

  it('copies a data-copy-value and selected .selectable text', () => {
    expect(actions('<span id="v" data-copy-value="v1.2.3">Version 1.2.3</span>', '#v')).toEqual(['copyValue'])
    mount('<div class="selectable"><p id="p">Hello world</p></div>')
    const range = document.createRange()
    range.selectNodeContents(document.querySelector('#p')!)
    window.getSelection()!.addRange(range)
    expect(textMenuEntries(describeTarget(document.querySelector('#p'))!)).toEqual([{ action: 'copy', disabled: false }])
  })
})
