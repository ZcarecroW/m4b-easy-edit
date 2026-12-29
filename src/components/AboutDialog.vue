<script setup lang="ts">
// Who made this, and out of what. The licence texts lie beside the program (pnpm licences).
import { computedAsync } from '@vueuse/core'
import { resolveResource } from '@tauri-apps/api/path'
import { openPath, openUrl } from '@tauri-apps/plugin-opener'
import { useI18n } from 'vue-i18n'
import appIcon from '@/assets/app-icon.svg'
import { useErrorToast } from '@/composables/useErrorToast'
import { api } from '@/lib/ipc'

const open = defineModel<boolean>('open', { required: true })
const { t } = useI18n()
const showError = useErrorToast()
const info = computedAsync(() => api.appInfo().catch(() => null), null)

async function licences() {
  await openPath(await resolveResource('LICENCES.txt'))
}
</script>

<template>
  <UModal v-model:open="open" :title="t('app.name')" :description="t('about.text')" :ui="{ footer: 'justify-end' }">
    <template #body>
      <div class="space-y-4 text-sm text-toned" data-testid="about-dialog">
        <div class="flex items-center gap-4">
          <img :src="appIcon" alt="" class="size-14 shrink-0" draggable="false" />
          <p v-if="info" class="selectable" :data-copy-value="info.version">{{ t('about.version', { version: info.version }) }}<br /><span class="text-muted">{{ info.os }} · {{ info.arch }}</span></p>
        </div>
        <p>{{ t('about.licence') }}</p>
        <p>{{ t('about.fraunhofer') }}</p>
      </div>
    </template>
    <template #footer>
      <UButton color="neutral" variant="ghost" :label="t('about.licences')" @click="licences().catch(showError)" />
      <UButton color="neutral" variant="outline" :label="t('about.source')" trailing-icon="nucleo:arrow-up-right" @click="openUrl('https://github.com/ZcarecroW/m4b-easy-edit').catch(showError)" />
      <UButton :label="t('update.close')" @click="open = false" />
    </template>
  </UModal>
</template>