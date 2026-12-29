<script setup lang="ts">
// First start: one useful choice. Everything stays changeable in the settings.
import { useColorMode } from '@vueuse/core'
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import appIcon from '@/assets/app-icon.svg'
import { useSettingsStore } from '@/stores/settings'

const { t } = useI18n()
const settings = useSettingsStore()
const colorModeChoice = useColorMode().store

const open = computed({
  get: () => !settings.welcomeDone,
  set: (value) => {
    if (!value) settings.welcomeDone = true
  },
})

const colorModes = computed(() => [
  { label: t('settings.system'), value: 'auto' },
  { label: t('settings.light'), value: 'light' },
  { label: t('settings.dark'), value: 'dark' },
])
</script>

<template>
  <!-- title/description also give the dialog its accessible name (visually hidden with #content) -->
  <UModal
    v-model:open="open"
    :title="t('welcome.title', { app: t('app.name') })"
    :description="t('welcome.intro')"
    :dismissible="false"
    :close="false"
  >
    <template #content>
      <div class="flex flex-col gap-5 p-6" data-testid="welcome-dialog">
        <div class="flex items-center gap-4">
          <img :src="appIcon" alt="" class="size-14 shrink-0" draggable="false" />
          <div>
            <h2 class="text-lg font-semibold text-highlighted">{{ t('welcome.title', { app: t('app.name') }) }}</h2>
            <p class="text-sm text-muted">{{ t('welcome.intro') }}</p>
          </div>
        </div>

        <UFormField :label="t('settings.colorMode')">
          <URadioGroup v-model="colorModeChoice" :items="colorModes" orientation="horizontal" variant="card" indicator="hidden" />
        </UFormField>

        <p class="text-xs text-muted">{{ t('welcome.later') }}</p>

        <div class="flex justify-end">
          <UButton size="md" autofocus data-testid="welcome-start" @click="settings.welcomeDone = true">{{ t('welcome.start') }}</UButton>
        </div>
      </div>
    </template>
  </UModal>
</template>