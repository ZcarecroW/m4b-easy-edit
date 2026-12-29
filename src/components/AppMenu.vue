<script setup lang="ts">
// The menu of the app, at the bottom of the sidebar.
import type { DropdownMenuItem } from '@nuxt/ui'
import { openUrl } from '@tauri-apps/plugin-opener'
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import AboutDialog from '@/components/AboutDialog.vue'
import UpdateDialog from '@/components/UpdateDialog.vue'
import { useErrorToast } from '@/composables/useErrorToast'
import { useUpdates } from '@/composables/useUpdates'
import { modKey } from '@/lib/platform'

const { collapsed = false } = defineProps<{ collapsed?: boolean }>()
const { t } = useI18n()
const router = useRouter()
const showError = useErrorToast()
const updates = useUpdates()
const about = ref(false)

const items = computed<DropdownMenuItem[][]>(() => [
  [
    { label: t('nav.settings'), icon: 'nucleo:gear', kbds: [modKey(), ','], onSelect: () => void router.push('/settings') },
    {
      label: updates.waiting.value ? t('update.menuFound', { version: updates.version.value }) : t('update.menu'),
      icon: updates.waiting.value ? 'nucleo:download' : 'nucleo:refresh',
      onSelect: () => (updates.waiting.value ? (updates.open.value = true) : void updates.check()),
    },
  ],
  [
    { label: t('nav.help'), icon: 'nucleo:arrow-up-right', onSelect: () => void openUrl('https://github.com/ZcarecroW/m4b-easy-edit#readme').catch(showError) },
    { label: t('nav.about'), icon: 'nucleo:circle-info', onSelect: () => (about.value = true) },
  ],
])
</script>

<template>
  <div>
    <UDropdownMenu :items="items" :content="{ align: 'start', side: 'top' }" :ui="{ content: 'min-w-60' }">
      <UButton
        icon="nucleo:menu"
        color="neutral"
        variant="ghost"
        :label="collapsed ? undefined : t('nav.menu')"
        :aria-label="collapsed ? t('nav.menu') : undefined"
        :square="collapsed"
        data-testid="menu"
      >
        <template v-if="updates.waiting.value" #trailing><span class="size-2 rounded-full bg-primary" role="img" :aria-label="t('update.menuFound', { version: updates.version.value })" /></template>
      </UButton>
    </UDropdownMenu>
    <AboutDialog v-model:open="about" />
    <UpdateDialog />
  </div>
</template>