<script setup lang="ts">
// Light, dark or like the system. A switch between two of them would silently stop following the system.
import type { ToggleGroupItem } from '@nuxt/ui'
import { useColorMode } from '@vueuse/core'
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()
const chosen = useColorMode().store
const items = computed<ToggleGroupItem[]>(() => [
  { value: 'auto', icon: 'nucleo:monitor', 'aria-label': t('settings.system') },
  { value: 'light', icon: 'nucleo:sun', 'aria-label': t('settings.light') },
  { value: 'dark', icon: 'nucleo:moon', 'aria-label': t('settings.dark') },
])
/** A second click on the chosen one takes nothing back. */
function choose(value: unknown) {
  if (value === 'auto' || value === 'light' || value === 'dark') chosen.value = value
}
</script>

<template>
  <UToggleGroup
    type="single"
    :items="items"
    :model-value="chosen"
    size="sm"
    active-color="neutral"
    active-variant="soft"
    :aria-label="t('settings.colorMode')"
    :ui="{ root: 'gap-0.5', item: 'text-muted data-[state=on]:text-highlighted' }"
    data-testid="color-mode-switch"
    @update:model-value="choose"
  />
</template>
