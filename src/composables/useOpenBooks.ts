import { open } from '@tauri-apps/plugin-dialog'
import { useI18n } from 'vue-i18n'
import { useErrorToast } from '@/composables/useErrorToast'
import { useBooksStore } from '@/stores/books'

/** Opening audiobooks: chosen in a dialog, dropped, or handed over at the start. */
export function useOpenBooks() {
  const { t, te } = useI18n()
  const books = useBooksStore()
  const toast = useToast()
  const showError = useErrorToast()

  /** Without paths: the files the program was started with. */
  async function openPaths(paths?: string[]) {
    try {
      await books.open(paths)
    } catch (error) {
      showError(error)
      return
    }
    // One message for each file that cannot be opened, but not a hundred.
    const refused = books.refused.splice(0)
    for (const { fileName, failure } of refused.slice(0, 4)) {
      const key = `errors.${failure.kind}`
      toast.add({ title: fileName, description: te(key) ? t(key) : failure.message, color: 'error', icon: 'nucleo:circle-xmark' })
    }
    if (refused.length > 4) toast.add({ title: t('open.moreRefused', { n: refused.length - 4 }), color: 'error', icon: 'nucleo:circle-xmark' })
  }

  async function choose() {
    const chosen = await open({
      multiple: true,
      title: t('open.dialog'),
      filters: [{ name: t('open.filter'), extensions: ['m4b', 'm4a', 'mp4'] }],
    })
    if (chosen) await openPaths(Array.isArray(chosen) ? chosen : [chosen])
  }

  return { openPaths, choose }
}