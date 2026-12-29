<script setup lang="ts">
// Title, author, picture … - everything players show about a book.
import { open } from '@tauri-apps/plugin-dialog'
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import BookCover from '@/components/BookCover.vue'
import { useErrorToast } from '@/composables/useErrorToast'
import { useLockedToast } from '@/composables/useLockedToast'
import { type Entry, useBooksStore } from '@/stores/books'

const { entry } = defineProps<{ entry: Entry }>()
const { t } = useI18n()
const books = useBooksStore()
const showError = useErrorToast()
const showLocked = useLockedToast()
const picture = computed(() => books.picture(entry))
const loading = ref(false)

async function choose() {
  const path = await open({ title: t('details.choosePicture'), filters: [{ name: t('details.pictures'), extensions: ['jpg', 'jpeg', 'png', 'webp'] }] })
  if (typeof path !== 'string') return
  loading.value = true
  try {
    if (!(await books.choosePicture(entry, path))) showLocked()
  } catch (error) {
    showError(error)
  } finally {
    loading.value = false
  }
}
</script>

<template>
  <div class="grid items-start gap-6 md:grid-cols-[auto_1fr]" data-testid="details">
    <div class="space-y-3">
      <BookCover :picture="picture" size="lg" />
      <div class="flex w-44 flex-col gap-2">
        <UButton icon="nucleo:image" color="neutral" variant="outline" block :loading="loading" :label="t('details.choosePicture')" @click="choose" />
        <UButton v-if="picture !== null" color="neutral" variant="ghost" block :label="t('details.removePicture')" data-testid="remove-picture" @click="books.removePicture(entry)" />
        <p class="text-xs text-muted">{{ t('details.pictureHint') }}</p>
      </div>
    </div>

    <div class="surface grid gap-4 p-5 sm:grid-cols-6">
      <UFormField :label="t('details.title')" class="sm:col-span-6"><UInput v-model="entry.details.title" class="w-full" data-testid="title" /></UFormField>
      <UFormField :label="t('details.author')" class="sm:col-span-3"><UInput v-model="entry.details.author" class="w-full" data-testid="author" /></UFormField>
      <UFormField :label="t('details.narrator')" class="sm:col-span-3"><UInput v-model="entry.details.narrator" class="w-full" data-testid="narrator" /></UFormField>
      <UFormField :label="t('details.series')" class="sm:col-span-4"><UInput v-model="entry.details.series" class="w-full" data-testid="series" /></UFormField>
      <UFormField :label="t('details.part')" class="sm:col-span-2"><UInput v-model="entry.details.part" class="w-full" data-testid="part" /></UFormField>
      <UFormField :label="t('details.year')" class="sm:col-span-2"><UInput v-model="entry.details.year" class="w-full" data-testid="year" /></UFormField>
      <UFormField :label="t('details.genre')" class="sm:col-span-2"><UInput v-model="entry.details.genre" class="w-full" data-testid="genre" /></UFormField>
      <UFormField :label="t('details.publisher')" class="sm:col-span-2"><UInput v-model="entry.details.publisher" class="w-full" data-testid="publisher" /></UFormField>
      <UFormField :label="t('details.description')" class="sm:col-span-6"><UTextarea v-model="entry.details.description" :rows="6" autoresize :maxrows="16" class="w-full" data-testid="description" /></UFormField>
    </div>
  </div>
</template>