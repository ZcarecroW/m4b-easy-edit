import { useI18n } from 'vue-i18n'
import { IpcError } from '@/lib/ipc'

/**
 * Shows a failed command as a toast: a translated title per kind (`errors.<kind>`, complete for every `AppErrorKind`, see
 * src/errors.test.ts), and Rust's own English text as the detail.
 */
export function useErrorToast() {
  const { t } = useI18n()
  const toast = useToast()
  return (error: unknown) => {
    const kind = error instanceof IpcError ? error.kind : 'unknown'
    if (kind === 'cancelled') return
    toast.add({
      title: t(`errors.${kind}`),
      description: error instanceof IpcError ? error.message : String(error),
      color: 'error',
      icon: 'nucleo:circle-xmark',
    })
  }
}