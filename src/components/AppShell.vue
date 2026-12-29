<script setup lang="ts">
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import AppMenu from '@/components/AppMenu.vue'
import BookList from '@/components/BookList.vue'
import ColorModeSwitch from '@/components/ColorModeSwitch.vue'
import { useConfirm } from '@/composables/useConfirm'
import { useErrorToast } from '@/composables/useErrorToast'
import { useOpenBooks } from '@/composables/useOpenBooks'
import { useSystemState } from '@/composables/useSystemState'
import { useUiHold } from '@/composables/useUiHold'
import { useUpdates } from '@/composables/useUpdates'
import { useZoom } from '@/composables/useZoom'
import { rememberView, startBackgroundEvents } from '@/lib/background'
import { api } from '@/lib/ipc'
import { modKey } from '@/lib/platform'
import { useBooksStore } from '@/stores/books'

const { t } = useI18n()
const router = useRouter()
const zoom = useZoom()
const system = useSystemState()
const books = useBooksStore()
const updates = useUpdates()
const { openPaths, choose } = useOpenBooks()
const showError = useErrorToast()
const confirm = useConfirm()

async function chooseBooks() {
  await router.push('/')
  await choose()
}

// Keys are written as the character they produce (Nuxt UI matches `event.key`): 'meta_,' -
// 'meta_comma' never fires. Avoid ctrl_alt_* / meta_alt_*: on Windows Ctrl+Alt = AltGr, so on German
// layouts ctrl_alt_q/e/7… never fire (WebView2 reports @ € { without Ctrl/Alt) - use meta_shift_*.
// Zoom: '+' on German layouts, '=' (the unshifted plus key) on US layouts.
// `usingInput`: they work while the caret is in a text field too. Without it they also stay dead on
// Linux once a focused field is removed (WebKit fires no blur, Nuxt UI goes on seeing the field).
defineShortcuts({
  meta_o: { usingInput: true, handler: () => void chooseBooks() },
  'meta_,': { usingInput: true, handler: () => router.push('/settings') },
  'meta_+': { usingInput: true, handler: () => zoom.zoomIn() },
  'meta_=': { usingInput: true, handler: () => zoom.zoomIn() },
  'meta_-': { usingInput: true, handler: () => zoom.zoomOut() },
  meta_0: { usingInput: true, handler: () => zoom.reset() },
})

// A book being saved reports its progress to this interface, "save all" is run by it: leave it alone. What was
// typed but not saved: freeze it, but do not unload it.
useUiHold(() => books.busy, 'running')
useUiHold(() => books.unsaved.length > 0)

// The interface is unloaded while nobody looks (minimized for long) and rebuilt when opened.
// Remember the view; replay events Rust queued meanwhile (`handlers`); re-read live data after a
// freeze (`onResync`).
rememberView(router, () => ({ book: books.selected }))

/** Files are held over the window. */
const dropping = ref(false)
const PICTURE = /\.(jpe?g|png|webp)$/i

async function drop(paths: string[]) {
  const picture = paths.find((path) => PICTURE.test(path))
  try {
    if (picture && books.current) await books.choosePicture(books.current, picture)
  } catch (error) {
    showError(error)
  }
  const rest = paths.filter((path) => !PICTURE.test(path))
  if (rest.length) {
    await router.push('/')
    await openPaths(rest)
  }
}

/** Closing the window would end a running job and lose what was typed. */
async function mayClose() {
  if (books.busy) {
    return confirm({ title: t('quit.busyTitle'), description: t('quit.busyText'), confirmLabel: t('quit.quit'), danger: true })
  }
  if (books.unsaved.length) {
    return confirm({
      title: t('quit.unsavedTitle'),
      description: t('quit.unsavedText', { n: books.unsaved.length }, books.unsaved.length),
      confirmLabel: t('quit.discard'),
      danger: true,
    })
  }
  return true
}

let unlisten: (() => void)[] = []
onMounted(async () => {
  if (!isTauri()) return
  try {
    await books.restore()
    const launched = async () => openPaths(await api.takeLaunchFiles())
    unlisten = [
      ...(await startBackgroundEvents({ 'app://open': launched, 'app://update': updates.receive }, () => {
        void system.refresh()
        void updates.refresh()
      })),
      await getCurrentWebview().onDragDropEvent(({ payload }) => {
        dropping.value = payload.type === 'enter' || payload.type === 'over'
        if (payload.type === 'drop') void drop(payload.paths)
      }),
      await getCurrentWindow().onCloseRequested(async (event) => {
        event.preventDefault()
        if (await mayClose()) await getCurrentWindow().destroy()
      }),
    ]
    await updates.refresh()
    await launched()
  } catch (error) {
    showError(error)
  }
})
onBeforeUnmount(() => unlisten.forEach((u) => u()))
</script>

<template>
  <UDashboardGroup storage="local" storage-key="fabula-shell" unit="px" class="fabula-shell">
    <UDashboardSidebar collapsible resizable :min-size="230" :default-size="280" :max-size="400">
      <template #default="{ collapsed }">
        <UTooltip :text="t('open.button')" :kbds="[modKey(), 'O']">
          <UButton
            icon="nucleo:plus"
            color="neutral"
            variant="outline"
            :label="collapsed ? undefined : t('open.button')"
            :aria-label="collapsed ? t('open.button') : undefined"
            :square="collapsed"
            :loading="books.opening > 0"
            block
            data-testid="add-books"
            @click="chooseBooks"
          />
        </UTooltip>
        <BookList class="mt-2" :collapsed="collapsed" @click="router.push('/')" />
      </template>

      <template #footer="{ collapsed }">
        <div class="flex w-full items-center justify-between gap-2">
          <AppMenu :collapsed="collapsed" />
          <ColorModeSwitch v-if="!collapsed" />
        </div>
      </template>
    </UDashboardSidebar>

    <RouterView />

    <div
      v-if="dropping"
      class="pointer-events-none fixed inset-3 z-50 grid place-items-center rounded-xl border-2 border-dashed border-primary bg-(--fabula-veil)"
      data-testid="drop-hint"
    >
      <div class="level-overlay flex items-center gap-3 rounded-lg px-6 py-4 shadow-lg">
        <UIcon name="nucleo:download" class="size-6 text-primary" />
        <span class="text-base font-medium text-highlighted">{{ t('open.drop') }}</span>
      </div>
    </div>
  </UDashboardGroup>
</template>