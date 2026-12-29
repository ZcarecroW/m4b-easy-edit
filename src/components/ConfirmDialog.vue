<script setup lang="ts">
// The app's confirmation dialog - opened through useConfirm(), never window.confirm()/alert() or the
// dialog plugin's ask()/confirm()/message(): those show the webview's or the OS's message box.
import { useI18n } from 'vue-i18n'

const props = defineProps<{
  title: string
  description?: string
  confirmLabel?: string
  cancelLabel?: string
  /** Destructive action: red button, focus starts on Cancel. */
  danger?: boolean
}>()
const emit = defineEmits<{ close: [confirmed: boolean] }>()
const { t } = useI18n()
</script>

<template>
  <UModal
    :title="props.title"
    :description="props.description"
    :close="false"
    :ui="{ footer: 'justify-end' }"
  >
    <template #footer>
      <UButton color="neutral" variant="ghost" :autofocus="props.danger" data-testid="confirm-cancel" @click="emit('close', false)">
        {{ props.cancelLabel ?? t('confirm.cancel') }}
      </UButton>
      <UButton
        :color="props.danger ? 'error' : 'primary'"
        :autofocus="!props.danger"
        data-testid="confirm-ok"
        @click="emit('close', true)"
      >
        {{ props.confirmLabel ?? t('confirm.ok') }}
      </UButton>
    </template>
  </UModal>
</template>
