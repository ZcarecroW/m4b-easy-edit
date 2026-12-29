<script setup lang="ts">
// The picture of a book, or a drawn one in the app's colour.
import { ref, watch } from 'vue'
import { pictureUrl } from '@/lib/ipc'

const { picture, size = 'md' } = defineProps<{ picture: number | null; size?: 'sm' | 'md' | 'lg' }>()
const broken = ref(false)
watch(() => picture, () => (broken.value = false))
const box = { sm: 'size-10 rounded-sm', md: 'size-24 rounded-md', lg: 'size-44 rounded-lg' }
const icon = { sm: 'size-5', md: 'size-9', lg: 'size-14' }
</script>

<template>
  <div class="relative grid shrink-0 place-items-center overflow-hidden shadow-md" :class="box[size]">
    <img
      v-if="picture !== null && !broken"
      :src="pictureUrl(picture)"
      alt=""
      draggable="false"
      class="size-full object-cover"
      @error="broken = true"
    />
    <div v-else class="grid size-full place-items-center bg-linear-to-br from-accent-600 to-accent-900 text-white" data-testid="drawn-cover">
      <UIcon name="nucleo:book" :class="icon[size]" />
    </div>
    <!-- a fine edge: white pictures vanish on a white page, black ones on a dark page -->
    <div class="pointer-events-none absolute inset-0 rounded-[inherit] ring ring-inset ring-default" />
  </div>
</template>