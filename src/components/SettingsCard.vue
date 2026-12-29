<script setup lang="ts">
// A group of settings: its title above, one row per setting, the control at the right edge.
// Rows are `UFormField orientation="horizontal"` (also around a USwitch: its label is the row's).
defineProps<{ title: string; description?: string }>()
</script>

<template>
  <section class="space-y-3">
    <div class="space-y-0.5">
      <h2 class="heading">{{ title }}</h2>
      <p v-if="description" class="max-w-prose text-sm text-muted">{{ description }}</p>
    </div>
    <div class="surface divide-y divide-default *:px-5 *:py-4"><slot /></div>
  </section>
</template>
