import { useI18n } from 'vue-i18n'
import { useConfirm } from '@/composables/useConfirm'
import { bookTitle } from '@/lib/format'
import { type Entry, unsaved, useBooksStore } from '@/stores/books'

/** Closes a book; asks first when something typed would be lost. */
export function useCloseBook() {
  const { t } = useI18n()
  const books = useBooksStore()
  const confirm = useConfirm()
  return async (entry: Entry) => {
    if (entry.work) return
    if (
      unsaved(entry) &&
      !(await confirm({
        title: t('close.title'),
        description: t('close.text', { title: bookTitle(entry.info, entry.details.title) }),
        confirmLabel: t('close.discard'),
        danger: true,
      }))
    )
      return
    books.close(entry.info.id)
  }
}