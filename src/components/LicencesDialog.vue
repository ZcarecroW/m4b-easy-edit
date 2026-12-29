<script setup lang="ts">
// The licences of everything the program is made of. Shown here and not by the system: not everybody has a program for
// text files.
import { ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useErrorToast } from '@/composables/useErrorToast'
import { api } from '@/lib/ipc'

const open = defineModel<boolean>('open', { required: true })
const { t } = useI18n()
const showError = useErrorToast()
const text = ref('')
watch(open, async (isOpen) => {
  if (!isOpen || text.value) return
  try {
    text.value = await api.licences()
  } catch (error) {
    open.value = false
    showError(error)
  }
})
</script>

<template>
  <UModal v-model:open="open" :title="t('about.licences')" :description="t('about.licence')" :ui="{ content: 'max-w-3xl' }">
    <template #body>
      <pre class="selectable h-[60vh] overflow-y-auto font-mono text-xs whitespace-pre-wrap text-toned wrap-anywhere" tabindex="0" role="region" :aria-label="t('about.licences')" data-testid="licences">{{ text }}</pre>
    </template>
  </UModal>
</template>