<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import { de, en } from '@nuxt/ui/locale'
import { computed } from 'vue'
import AppShell from '@/components/AppShell.vue'
import TextContextMenu from '@/components/TextContextMenu.vue'
import WelcomeDialog from '@/components/WelcomeDialog.vue'
import { useStillCaret } from '@/composables/useStillCaret'

const { locale } = useI18n()
// Nuxt UI's own strings (e.g. "No data", close labels) follow the app language.
const uiLocale = computed(() => (locale.value === 'de' ? de : en))
useStillCaret()
</script>

<template>
  <!-- Messages at the top: at the bottom right they would lie over the button that saves. -->
  <UApp :locale="uiLocale" :tooltip="{ delayDuration: 400 }" :toaster="{ position: 'top-right' }">
    <AppShell />
    <TextContextMenu />
    <WelcomeDialog />
  </UApp>
</template>
