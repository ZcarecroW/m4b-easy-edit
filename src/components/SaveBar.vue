<script setup lang="ts">
// Always at the bottom: what will happen, where it goes, and the one button that does it.
import type { DropdownMenuItem } from '@nuxt/ui'
import { revealItemInDir } from '@tauri-apps/plugin-opener'
import { computed, nextTick } from 'vue'
import { useI18n } from 'vue-i18n'
import { useErrorToast } from '@/composables/useErrorToast'
import { useOutlook } from '@/composables/useOutlook'
import { useSaveBooks } from '@/composables/useSaveBooks'
import { formatBytes, formatLength } from '@/lib/format'
import { modKey } from '@/lib/platform'
import { chaptersChanged, detailsChanged, edited, type Entry, outcome, useBooksStore } from '@/stores/books'
import { useSettingsStore } from '@/stores/settings'

const { entry } = defineProps<{ entry: Entry }>()
const { t, te, locale } = useI18n()
const books = useBooksStore()
const settings = useSettingsStore()
const showError = useErrorToast()
const saving = useSaveBooks()
const outlook = useOutlook(() => entry)

const size = (bytes: number) => formatBytes(bytes, locale.value)
const ready = computed(() => entry.sound !== null || edited(entry))
const result = computed(() => outcome(entry))
const all = computed(() => saving.allFor(entry))

const summary = computed(() => {
  if (entry.sound && outlook.value) {
    const [before, after] = [entry.info.fileSize, outlook.value.bytes]
    const percent = Math.round((after / before - 1) * 100)
    return t('save.size', { before: size(before), after: size(after), percent: `${percent > 0 ? '+' : '−'}${Math.abs(percent)}` })
  }
  const parts = [detailsChanged(entry) && t('save.details'), chaptersChanged(entry) && t('save.chapters')].filter(Boolean)
  return parts.length ? t('save.changed', { what: parts.join(', ') }) : t('save.nothing')
})

/** Calculated anew with every step forward. */
const rest = computed(() => {
  const work = entry.work
  if (!work || work.progress < 0.03) return ''
  const passed = Date.now() - work.since
  // the first seconds say nothing about the rest
  return passed < 2000 ? '' : t('save.rest', { time: formatLength(Math.max(1000, (passed / work.progress) * (1 - work.progress))) })
})

const failure = computed(() => {
  const error = result.value.failure
  if (!error) return null
  const key = `errors.${error.kind}`
  return te(key) ? t(key) : error.message
})
const notes = computed(() => {
  const { saved } = result.value
  if (!saved) return []
  return [
    saved.damaged > 0 && t('save.damaged', { n: saved.damaged }, saved.damaged),
    saved.notReplaced === 'damaged' && t('save.notReplacedDamaged'),
    saved.notReplaced && saved.notReplaced !== 'damaged' && t('save.notReplaced', { reason: t(`errors.${saved.notReplaced}`) }),
    saved.otherName && t('save.otherName', { reason: t(`errors.${saved.otherName}`) }),
    saved.originalKept && t('save.originalKept', { path: saved.originalKept }),
  ].filter(Boolean) as string[]
})

const modes = computed(() => [
  { value: 'beside', label: t('save.beside') },
  { value: 'replace', label: t('save.replace') },
])
const more = computed<DropdownMenuItem[]>(() => [
  { label: t('save.as'), icon: 'nucleo:floppy-disk', disabled: !ready.value, onSelect: () => void saving.saveAs(entry).catch(showError) },
  { label: t('save.discard'), icon: 'nucleo:undo', disabled: !edited(entry), onSelect: () => books.reset(entry) },
])

const allLabel = computed(() => (all.value.some((e) => e.sound) || entry.sound ? 'save.all' : 'save.allSave'))

async function save() {
  if (books.busy) return
  // With Ctrl+S the caret is still in a field, and some take over their text only when it leaves (start of a chapter).
  const field = document.activeElement
  if (field instanceof HTMLInputElement) {
    field.blur()
    await nextTick()
    if (!ready.value) field.focus()
  }
  if (ready.value) await saving.save(entry).catch(showError)
}
defineShortcuts({ meta_s: { usingInput: true, handler: save } })
</script>

<template>
  <footer class="border-t border-default bg-default px-6 py-3" data-testid="save-bar">
    <div class="mx-auto flex w-full max-w-4xl flex-wrap items-center gap-x-4 gap-y-2">
      <div v-if="entry.work" class="min-w-0 flex-1 basis-60 space-y-1.5" role="status">
        <div class="flex justify-between gap-4 text-sm">
          <span class="truncate text-highlighted">{{ t(`save.${entry.work.phase}`) }}</span>
          <span class="shrink-0 tabular-nums text-muted">{{ Math.round(entry.work.progress * 100) }} %{{ rest && ` · ${rest}` }}</span>
        </div>
        <UProgress :model-value="entry.work.progress * 100" size="sm" data-testid="progress" />
      </div>
      <div v-else class="min-w-0 flex-1 basis-60 text-sm" role="status" aria-live="polite">
        <p v-if="failure" class="flex items-center gap-2 text-highlighted" data-testid="failure">
          <UIcon name="nucleo:circle-warning" class="size-5 shrink-0 text-error" /><span class="wrap-anywhere">{{ failure }}</span>
        </p>
        <div v-else-if="result.saved" class="flex items-center gap-2" data-testid="saved">
          <UIcon name="nucleo:circle-check" class="size-5 shrink-0 text-success" />
          <div class="min-w-0">
            <p class="text-highlighted wrap-anywhere">{{ result.saved.fileName }}</p>
            <p class="text-xs text-toned">
              {{ t('save.done', { size: size(result.saved.bytes) }) }} ·
              <ULink as="button" class="font-medium text-primary hover:underline" data-testid="reveal" @click="revealItemInDir(result.saved.path).catch(showError)">{{ t('save.reveal') }}</ULink>
            </p>
            <p v-for="note in notes" :key="note" class="text-xs text-toned wrap-anywhere">{{ note }}</p>
          </div>
        </div>
        <p v-else class="truncate" :class="ready ? 'text-highlighted' : 'text-muted'" data-testid="summary">{{ entry.waiting ? t('list.waiting') : summary }}</p>
      </div>

      <UButton v-if="books.busy" color="neutral" variant="outline" :label="t('confirm.cancel')" data-testid="cancel" @click="books.cancel" />
      <template v-else>
        <USelect v-model="settings.saveMode" :items="modes" :aria-label="t('save.where')" class="w-48 shrink-0" data-testid="save-mode" />
        <UButton v-if="ready && all.some((e) => e !== entry)" color="neutral" variant="outline" :label="t(allLabel, { n: all.length }, all.length)" data-testid="save-all" @click="saving.saveAll(entry)" />
        <UFieldGroup>
          <UTooltip :text="t('save.save')" :kbds="[modKey(), 'S']">
            <UButton icon="nucleo:floppy-disk" :label="entry.sound ? t('save.convert') : t('save.save')" :disabled="!ready" data-testid="save" @click="save" />
          </UTooltip>
          <UDropdownMenu :items="more" :content="{ align: 'end', side: 'top' }">
            <UButton icon="nucleo:chevron-up" :aria-label="t('save.more')" data-testid="save-more" />
          </UDropdownMenu>
        </UFieldGroup>
      </template>
    </div>
  </footer>
</template>