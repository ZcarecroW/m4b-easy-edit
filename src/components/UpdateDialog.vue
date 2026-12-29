<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useUpdates } from '@/composables/useUpdates'
import { plainNotes } from '@/lib/format'
import { useBooksStore } from '@/stores/books'

const { t, locale } = useI18n()
const { state, open, check, install } = useUpdates()
const books = useBooksStore()

const title = computed(() => {
  const s = state.value
  switch (s.state) {
    case 'available':
    case 'downloading':
      return t('update.available', { version: s.version })
    case 'ready':
      return t('update.ready', { version: s.version })
    case 'current':
      return t('update.current')
    case 'failed':
      return t('update.failed')
    default:
      return t('update.checking')
  }
})
const notes = computed(() => ('notes' in state.value ? plainNotes(state.value.notes, locale.value) : ''))
const loading = computed(() => state.value.state === 'downloading')
</script>

<template>
  <UModal v-model:open="open" :title="title" :description="t('update.title')" :ui="{ description: 'sr-only', footer: 'justify-end' }">
    <template #body>
      <div class="space-y-4" data-testid="update-dialog">
        <UProgress v-if="state.state === 'checking' || state.state === 'idle'" size="sm" :aria-label="t('update.checking')" />
        <template v-else-if="state.state === 'downloading'">
          <p class="text-sm text-toned">{{ t('update.downloading', { percent: Math.round(state.progress * 100) }) }}</p>
          <UProgress :model-value="state.progress * 100" size="sm" />
        </template>
        <p v-else-if="state.state === 'failed'" class="text-sm text-toned wrap-anywhere">{{ t('update.failedText') }}<br /><span class="text-muted">{{ state.message }}</span></p>
        <p v-else-if="state.state === 'current'" class="text-sm text-toned">{{ t('update.currentText') }}</p>
        <div v-if="notes" class="selectable max-h-72 overflow-y-auto text-sm whitespace-pre-line text-toned" tabindex="0" role="region" :aria-label="t('update.news')">{{ notes }}</div>
        <p v-if="books.busy" class="text-sm text-toned">{{ t('update.busy') }}</p>
      </div>
    </template>
    <template #footer>
      <UButton color="neutral" variant="outline" :label="t('update.close')" @click="open = false" />
      <UButton v-if="state.state === 'failed'" icon="nucleo:refresh" :label="t('update.again')" data-testid="update-again" @click="check" />
      <UButton
        v-if="state.state === 'available' || state.state === 'ready' || loading"
        icon="nucleo:download"
        :loading="loading"
        :disabled="books.busy"
        :label="t('update.install')"
        data-testid="install-update"
        @click="install"
      />
    </template>
  </UModal>
</template>