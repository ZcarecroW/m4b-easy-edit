<script setup lang="ts">
// What the opened file is: picture, title and the facts about its sound.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import BookCover from '@/components/BookCover.vue'
import { bookTitle, FORMAT_NAMES, formatBytes, formatLength, formatRate } from '@/lib/format'
import { type Entry, useBooksStore } from '@/stores/books'

const { entry } = defineProps<{ entry: Entry }>()
const { t, locale } = useI18n()
const books = useBooksStore()

const people = computed(() => {
  const { author, narrator } = entry.details
  return [author, narrator && t('header.readBy', { name: narrator })].filter(Boolean).join(' · ')
})
const facts = computed(() => {
  const { sound, kbits, durationMs, fileSize } = entry.info
  const channels = (n: number) => (n === 1 ? t('sound.mono') : n === 2 ? t('sound.stereo') : t('header.channels', { n }))
  return [
    ...(sound
      ? [FORMAT_NAMES[sound.format], `${kbits} kbit/s`, channels(sound.channels), formatRate(sound.sampleRate, locale.value)]
      : []),
    formatLength(durationMs),
    formatBytes(fileSize, locale.value),
  ]
})
</script>

<template>
  <header class="flex items-center gap-5">
    <BookCover :picture="books.picture(entry)" />
    <div class="min-w-0 space-y-1.5">
      <h1 class="text-xl font-semibold tracking-tight text-highlighted wrap-anywhere">{{ bookTitle(entry.info, entry.details.title) }}</h1>
      <p v-if="people" class="truncate text-toned">{{ people }}</p>
      <ul class="flex flex-wrap gap-1.5" :aria-label="t('header.facts')" data-testid="facts">
        <li v-for="fact in facts" :key="fact"><UBadge color="neutral" variant="subtle" :label="fact" /></li>
      </ul>
      <p class="text-xs text-muted wrap-anywhere" :data-copy-value="entry.info.path">{{ entry.info.path }}</p>
    </div>
  </header>
</template>