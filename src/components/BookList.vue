<script setup lang="ts">
// The opened books in the sidebar, each with what is happening to it.
import { useI18n } from 'vue-i18n'
import { useRoute } from 'vue-router'
import BookCover from '@/components/BookCover.vue'
import { useCloseBook } from '@/composables/useCloseBook'
import { bookTitle, FORMAT_NAMES } from '@/lib/format'
import { edited, type Entry, outcome, useBooksStore } from '@/stores/books'

const { collapsed = false } = defineProps<{ collapsed?: boolean }>()
const { t } = useI18n()
const books = useBooksStore()
const closeBook = useCloseBook()
const route = useRoute()

function facts(entry: Entry): string {
  if (entry.waiting) return t('list.waiting')
  if (entry.work) return `${Math.round(entry.work.progress * 100)} %`
  const { sound, problem, kbits } = entry.info
  return sound ? `${FORMAT_NAMES[sound.format]} · ${kbits} kbit/s` : t(`problem.${problem?.kind ?? 'unknown'}.short`)
}
</script>

<template>
  <ul class="space-y-1" :aria-label="t('list.title')" data-testid="book-list">
    <li v-for="entry in books.entries" :key="entry.info.id" class="group relative">
      <UTooltip :text="bookTitle(entry.info, entry.details.title)" :disabled="!collapsed" :content="{ side: 'right' }">
        <button
          type="button"
          class="fabula-row flex w-full items-center gap-3 rounded-md p-1.5 text-start"
          :class="collapsed ? 'justify-center' : 'pe-9'"
          :aria-current="route.path === '/' && entry.info.id === books.selected ? 'page' : undefined"
          :aria-label="collapsed ? bookTitle(entry.info, entry.details.title) : undefined"
          data-testid="book-row"
          @click="books.selected = entry.info.id"
        >
          <BookCover :picture="books.picture(entry)" size="sm" />
          <span v-if="!collapsed" class="min-w-0 flex-1">
            <span class="line-clamp-2 text-sm text-highlighted wrap-anywhere">{{ bookTitle(entry.info, entry.details.title) }}</span>
            <span class="block truncate text-xs text-muted">{{ facts(entry) }}</span>
          </span>
        </button>
      </UTooltip>

      <template v-if="!collapsed">
        <span class="pointer-events-none absolute inset-y-0 end-2.5 grid place-items-center group-focus-within:opacity-0 group-hover:opacity-0">
          <UIcon v-if="entry.work" name="nucleo:spinner-loader" class="size-4 animate-spin text-primary" />
          <UIcon v-else-if="outcome(entry).failure" name="nucleo:circle-warning" class="size-4 text-error" :aria-label="t('list.failed')" />
          <UIcon v-else-if="outcome(entry).saved" name="nucleo:circle-check" class="size-4 text-success" :aria-label="t('list.saved')" />
          <span v-else-if="edited(entry)" class="size-2 rounded-full bg-primary" role="img" :aria-label="t('list.edited')" />
        </span>
        <span class="absolute inset-y-0 end-1.5 grid place-items-center opacity-0 group-focus-within:opacity-100 group-hover:opacity-100">
          <UButton
            icon="nucleo:xmark"
            size="xs"
            color="neutral"
            variant="ghost"
            :aria-label="t('list.close', { title: bookTitle(entry.info, entry.details.title) })"
            :disabled="!!entry.work"
            data-testid="close-book"
            @click="closeBook(entry)"
          />
        </span>
      </template>
    </li>
  </ul>
</template>