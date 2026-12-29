import ConfirmDialog from '@/components/ConfirmDialog.vue'

export interface ConfirmOptions {
  title: string
  description?: string
  confirmLabel?: string
  cancelLabel?: string
  danger?: boolean
}

/**
 * Asks in the app's own dialog; resolves true only for the confirm button (Esc, Cancel → false).
 *
 *   const confirm = useConfirm()
 *   if (await confirm({ title: deleteTitle, description: fileName, danger: true })) …
 *
 * Call it in setup (it uses Nuxt UI's useOverlay), then use the returned function anywhere.
 */
export function useConfirm() {
  const dialog = useOverlay().create(ConfirmDialog)
  return async (options: ConfirmOptions): Promise<boolean> => (await dialog.open(options).result) === true
}
