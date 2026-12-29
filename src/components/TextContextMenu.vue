<script setup lang="ts">
// Mounted once (App.vue). Replaces the webview's context menu everywhere - also in dialogs and
// popovers, which Nuxt UI teleports to <body> - with the app's own clipboard menu where it makes
// sense (src/lib/textContextMenu.ts) and with nothing elsewhere. Elements with their own
// UContextMenu mark the trigger `data-context-menu` and are left to it.
// The menu opens at the pointer: a 0×0 anchor is moved there and the menu is opened as controlled.
// Dev builds: Shift+right-click still opens the webview menu (Inspect).
import type { ContextMenuItem } from '@nuxt/ui'
import { nextTick, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue'
import { useI18n } from 'vue-i18n'
import { useErrorToast } from '@/composables/useErrorToast'
import { copyText, pasteText } from '@/lib/clipboard'
import {
  describeTarget,
  insertText,
  restoreSelection,
  selectAll,
  type TextAction,
  type TextTarget,
  textMenuEntries,
} from '@/lib/textContextMenu'

const { t } = useI18n()
const showError = useErrorToast()
const items = shallowRef<ContextMenuItem[]>([])
const open = ref(false)
const point = ref({ x: 0, y: 0 })
let pending: (() => void) | null = null

/** The menu has closed (after its animation): keep focus where the action puts it, then act. */
function onCloseAutoFocus(event: Event) {
  event.preventDefault()
  const action = pending
  pending = null
  action?.()
}

const ICONS: Record<TextAction, string> = {
  cut: 'nucleo:scissors',
  copy: 'nucleo:copy',
  copyValue: 'nucleo:copy',
  paste: 'nucleo:clipboard-notes',
  selectAll: 'nucleo:tool-select',
}
const KBDS: Partial<Record<TextAction, string[]>> = {
  cut: ['meta', 'x'],
  copy: ['meta', 'c'],
  paste: ['meta', 'v'],
  selectAll: ['meta', 'a'],
}

async function run(action: TextAction, target: TextTarget) {
  try {
    switch (action) {
      case 'copy':
        await copyText(target.selected)
        break
      case 'copyValue':
        await copyText(target.copyValue ?? '')
        break
      case 'cut':
        await copyText(target.selected)
        insertText(target, '')
        break
      case 'paste':
        insertText(target, await pasteText())
        break
      case 'selectAll':
        selectAll(target)
        break
    }
  } catch (error) {
    showError(error)
  }
  if (action === 'copy' || action === 'copyValue') restoreSelection(target)
}

async function onContextMenu(event: MouseEvent) {
  if (import.meta.env.DEV && event.shiftKey) return // webview menu with Inspect
  const start = event.target instanceof Element ? event.target : null
  if (start?.closest('[data-context-menu]')) return // the element's own UContextMenu
  event.preventDefault() // never the webview menu
  const target = describeTarget(start)
  if (!target) {
    open.value = false
    return
  }
  items.value = textMenuEntries(target).map((entry) =>
    entry === '-'
      ? { type: 'separator' as const }
      : {
          label: t(`textMenu.${entry.action}`),
          icon: ICONS[entry.action],
          kbds: KBDS[entry.action],
          disabled: entry.disabled,
          // runs once the menu is gone (onCloseAutoFocus) - before that, Reka moves focus again
          onSelect: () => (pending = () => void run(entry.action, target)),
        },
  )
  // Keyboard (Menu key, Shift+F10) reports 0/0: open at the element instead.
  const rect = target.element.getBoundingClientRect()
  point.value = event.clientX || event.clientY ? { x: event.clientX, y: event.clientY } : { x: rect.left + 8, y: rect.bottom }
  // A menu that is still open (right-click while open) closes first, then opens at the new point.
  open.value = false
  await nextTick()
  open.value = true
}

onMounted(() => document.addEventListener('contextmenu', onContextMenu, { capture: true }))
onBeforeUnmount(() => document.removeEventListener('contextmenu', onContextMenu, { capture: true }))
</script>

<template>
  <UContextMenu
    v-model:open="open"
    :items="items"
    :content="{ onCloseAutoFocus }"
  >
    <div
      class="pointer-events-none fixed size-0"
      :style="{ left: `${point.x}px`, top: `${point.y}px` }"
      aria-hidden="true"
      data-testid="text-menu-anchor"
    />
  </UContextMenu>
</template>
