import { useI18n } from 'vue-i18n'
import { useConfirm } from '@/composables/useConfirm'
import { useBooksStore } from '@/stores/books'

/** The program ends, by closing the window or for an update: asks before that stops a running job or loses what was typed. */
export function useMayLeave() {
  const { t } = useI18n()
  const books = useBooksStore()
  const confirm = useConfirm()

  return async (): Promise<boolean> => {
    // those that are being saved or wait for it included: what was typed exists only here until that is done
    const n = books.unsaved.length
    const unsaved = t('quit.unsavedText', { n }, n)
    if (books.busy) {
      const description = n ? `${t('quit.busyText')} ${unsaved}` : t('quit.busyText')
      return confirm({ title: t('quit.busyTitle'), description, confirmLabel: t('quit.quit'), danger: true })
    }
    if (n) return confirm({ title: t('quit.unsavedTitle'), description: unsaved, confirmLabel: t('quit.discard'), danger: true })
    return true
  }
}
