<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import BookHeader from '@/components/BookHeader.vue'
import ChaptersTab from '@/components/ChaptersTab.vue'
import DetailsTab from '@/components/DetailsTab.vue'
import SaveBar from '@/components/SaveBar.vue'
import SoundTab from '@/components/SoundTab.vue'
import { useOpenBooks } from '@/composables/useOpenBooks'
import { bookTitle } from '@/lib/format'
import { modKey } from '@/lib/platform'
import { chaptersChanged, detailsChanged, useBooksStore } from '@/stores/books'

const { t } = useI18n()
const books = useBooksStore()
const { choose } = useOpenBooks()

const locked = computed(() => !!books.current?.work || !!books.current?.waiting)

const tab = ref<'sound' | 'details' | 'chapters'>('sound')
const tabs = computed(() => {
  const entry = books.current
  return [
    { value: 'sound', label: t('tabs.sound'), icon: 'nucleo:waveform-lines' },
    { value: 'details', label: t('tabs.details'), icon: 'nucleo:pen', changed: !!entry && detailsChanged(entry) },
    { value: 'chapters', label: t('tabs.chapters', { n: entry?.chapters.length ?? 0 }), icon: 'nucleo:ordered-list', changed: !!entry && chaptersChanged(entry) },
  ]
})
</script>

<template>
  <UDashboardPanel id="book">
    <template #header>
      <!-- Only for narrow windows (or a large zoom): it has the button for the hidden sidebar. -->
      <UDashboardNavbar class="lg:hidden" :title="books.current ? bookTitle(books.current.info, books.current.details.title) : t('app.name')" />
    </template>

    <template #body>
      <!-- No number as the key: Vue gives the v-else branch the key 1, and the first book has the number 1. -->
      <div v-if="books.current" :key="`book-${books.current.info.id}`" class="mx-auto w-full max-w-4xl space-y-6" :class="tab === 'chapters' && 'flex min-h-0 flex-1 flex-col'" data-testid="book-page">
        <BookHeader :entry="books.current" />
        <UTabs v-model="tab" :items="tabs" :content="false" class="w-full max-w-xl" data-testid="tabs">
          <template #trailing="{ item }">
            <span v-if="item.changed" class="size-1.5 rounded-full bg-primary" role="img" :aria-label="t('list.edited')" />
          </template>
        </UTabs>
        <!-- What is being saved stays as it is until that is done. -->
        <div :inert="locked" :class="[locked && 'opacity-60', tab === 'chapters' && 'flex min-h-0 flex-1 flex-col']">
          <SoundTab v-if="tab === 'sound'" :entry="books.current" />
          <DetailsTab v-else-if="tab === 'details'" :entry="books.current" />
          <ChaptersTab v-else :entry="books.current" />
        </div>
      </div>

      <div v-else class="grid min-h-full place-items-center" data-testid="empty-page">
        <div class="flex max-w-md flex-col items-center gap-5 text-center">
          <div class="grid size-20 place-items-center rounded-xl bg-linear-to-br from-accent-600 to-accent-900 text-white shadow-lg">
            <UIcon name="nucleo:headphones" class="size-10" />
          </div>
          <div class="space-y-1.5">
            <h1 class="text-2xl font-semibold tracking-tight text-highlighted">{{ t('empty.title') }}</h1>
            <p class="text-muted">{{ t('empty.text') }}</p>
          </div>
          <UButton icon="nucleo:folder-open" size="lg" :loading="books.opening > 0" data-testid="choose-books" @click="choose">
            {{ t('empty.button') }}
          </UButton>
          <p class="text-xs text-muted"><UKbd :value="modKey()" /> <UKbd value="O" /></p>
        </div>
      </div>
    </template>

    <template v-if="books.current" #footer>
      <SaveBar :entry="books.current" />
    </template>
  </UDashboardPanel>
</template>