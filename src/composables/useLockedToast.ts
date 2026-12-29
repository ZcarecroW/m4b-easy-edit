import { useI18n } from 'vue-i18n'

/** "Not now": a book that is being saved stays as it is. */
export function useLockedToast() {
  const { t } = useI18n()
  const toast = useToast()
  return () => toast.add({ id: 'locked', title: t('save.locked'), description: t('save.lockedText'), icon: 'nucleo:circle-info' })
}
