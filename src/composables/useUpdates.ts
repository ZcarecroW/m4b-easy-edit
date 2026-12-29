import { createSharedComposable } from '@vueuse/core'
import { computed, ref, shallowRef } from 'vue'
import { useI18n } from 'vue-i18n'
import type { UpdateState } from '@/bindings/UpdateState'
import { useConfirm } from '@/composables/useConfirm'
import { useErrorToast } from '@/composables/useErrorToast'
import { useMayLeave } from '@/composables/useMayLeave'
import { useSystemState } from '@/composables/useSystemState'
import { api } from '@/lib/ipc'
import { useBooksStore } from '@/stores/books'

/**
 * Updates of the app. Looking for them, loading and installing happens in Rust (src-tauri/src/updates.rs), also while
 * nobody looks at the window; here is what the user sees of it.
 */
export const useUpdates = createSharedComposable(() => {
  const { t } = useI18n()
  const toast = useToast()
  const showError = useErrorToast()
  const confirm = useConfirm()
  const system = useSystemState()
  const books = useBooksStore()
  const mayLeave = useMayLeave()

  const state = shallowRef<UpdateState>({ state: 'idle' })
  /** The dialog with the news of the version. */
  const open = ref(false)
  const installing = ref(false)
  let announced = ''

  const version = computed(() => ('version' in state.value ? state.value.version : null))
  const waiting = computed(() => state.value.state === 'available' || state.value.state === 'ready')

  /** Found by itself: said once per version, without getting in the way. */
  function announce(next: UpdateState) {
    if ((next.state !== 'available' && next.state !== 'ready') || open.value || announced === `${next.state} ${next.version}`) return
    announced = `${next.state} ${next.version}`
    toast.add({
      id: 'update',
      title: t(next.state === 'ready' ? 'update.ready' : 'update.available', { version: next.version }),
      description: next.state === 'ready' ? t('update.readyText') : undefined,
      icon: 'nucleo:download',
      duration: 15_000,
      actions: [{ label: t('update.show'), color: 'neutral', variant: 'outline', onClick: () => (open.value = true) }],
    })
  }

  function receive(next: UpdateState) {
    state.value = next
    announce(next)
  }

  async function refresh() {
    receive(await api.updateState())
  }

  /** "Check for updates" in the menu: opens the dialog, which shows whatever comes out. */
  async function check() {
    open.value = true
    try {
      state.value = await api.checkForUpdate()
    } catch {
      // the dialog shows the state "failed"
      state.value = await api.updateState()
    }
  }

  /**
   * Loading can take minutes, and people go on working: whether the app may end now is asked after it. While a book is being
   * saved nothing happens - the update is then installed when the app is closed.
   */
  async function install() {
    if (installing.value) return
    installing.value = true
    try {
      const { metered } = await system.refresh()
      if (
        metered &&
        state.value.state === 'available' &&
        !(await confirm({ title: t('settings.meteredTitle'), description: t('settings.meteredText'), confirmLabel: t('settings.meteredOk') }))
      )
        return
      await api.loadUpdate()
      if (books.busy || !(await mayLeave())) return
      await api.installUpdate()
    } catch (error) {
      showError(error)
    } finally {
      installing.value = false
    }
  }

  return { state, version, waiting, open, installing, receive, refresh, check, install }
})