<script setup lang="ts">
// Names and beginnings of the chapters. Only the rows in sight exist: some books have hundreds.
import { useVirtualList } from '@vueuse/core'
import { computed, onScopeDispose, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useErrorToast } from '@/composables/useErrorToast'
import { formatLength, formatTime, parseTime } from '@/lib/format'
import { api } from '@/lib/ipc'
import { chaptersChanged, type Entry } from '@/stores/books'

const ROW = 48
const LISTEN_MS = 8000

const { entry } = defineProps<{ entry: Entry }>()
const { t } = useI18n()
const showError = useErrorToast()

const chapters = computed(() => entry.chapters)
const { list, containerProps, wrapperProps, scrollTo } = useVirtualList(chapters, { itemHeight: ROW, overscan: 8 })
/** As high as the chapters need, less if the window has less room, but never fewer than six rows. */
const height = computed(() => ({
  height: `${chapters.value.length * ROW + 2}px`,
  minHeight: `${Math.min(chapters.value.length, 6) * ROW + 2}px`,
}))

function sort() {
  entry.chapters.sort((a, b) => a.startMs - b.startMs)
  const first = entry.chapters[0]
  // a chapter track has no gap at the beginning
  if (first) first.startMs = 0
}

/** Times that are being typed and are not valid (yet). */
const wrong = ref<Record<number, string>>({})
watch(() => entry.info.id, () => (wrong.value = {}))

function setStart(index: number, text: string) {
  const ms = parseTime(text)
  const taken = entry.chapters.some((c, i) => i !== index && c.startMs === ms)
  if (ms === null || ms >= entry.info.durationMs || taken) {
    wrong.value[index] = text
    return
  }
  delete wrong.value[index]
  entry.chapters[index]!.startMs = ms
  sort()
}

function remove(index: number) {
  entry.chapters.splice(index, 1)
  wrong.value = {}
  sort()
}

/** In the middle of the longest chapter: there one is most likely missing. */
function add() {
  const starts = entry.chapters.map((c) => c.startMs)
  const lengths = starts.map((s, i) => (starts[i + 1] ?? entry.info.durationMs) - s)
  const longest = lengths.indexOf(Math.max(...lengths))
  const startMs = starts.length ? Math.round((starts[longest]! + lengths[longest]! / 2) / 1000) * 1000 : 0
  if (startMs >= entry.info.durationMs || starts.includes(startMs)) return
  entry.chapters.push({ startMs, title: t('chapters.numbered', { n: entry.chapters.length + 1 }) })
  sort()
  scrollTo(entry.chapters.findIndex((c) => c.startMs === startMs))
}

function number() {
  entry.chapters.forEach((chapter, i) => (chapter.title = t('chapters.numbered', { n: i + 1 })))
}

const lengthOf = (index: number) => (entry.chapters[index + 1]?.startMs ?? entry.info.durationMs) - entry.chapters[index]!.startMs

/** Does the chapter begin where it should? */
const playing = ref<number | null>(null)
async function listen(startMs: number) {
  if (playing.value === startMs) return stop()
  playing.value = startMs
  try {
    await api.listen({ book: entry.info.id, sound: null, startMs, lengthMs: LISTEN_MS, converted: false }, () => undefined)
  } catch (error) {
    showError(error)
  } finally {
    if (playing.value === startMs) playing.value = null
  }
}
function stop() {
  playing.value = null
  void api.stopListening()
}
onScopeDispose(() => playing.value !== null && stop())
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col gap-4" data-testid="chapters">
    <div class="flex flex-wrap items-center gap-2">
      <UButton icon="nucleo:plus" color="neutral" variant="outline" :label="t('chapters.add')" data-testid="add-chapter" @click="add" />
      <UButton icon="nucleo:ordered-list" color="neutral" variant="outline" :label="t('chapters.number')" :disabled="!chapters.length" data-testid="number-chapters" @click="number" />
      <UButton
        v-if="chaptersChanged(entry)"
        icon="nucleo:undo"
        color="neutral"
        variant="ghost"
        :label="t('chapters.reset')"
        data-testid="reset-chapters"
        @click="entry.chapters = entry.info.chapters.map((c) => ({ ...c }))"
      />
    </div>

    <UEmpty v-if="!chapters.length" icon="nucleo:ordered-list" :title="t('chapters.none')" :description="t('chapters.noneText')" />
    <div v-else class="surface overflow-hidden" :style="height">
      <div v-bind="containerProps" class="h-full" role="region" :aria-label="t('chapters.title')" tabindex="0">
        <ul v-bind="wrapperProps" class="divide-y divide-default">
          <li v-for="{ data: chapter, index } in list" :key="index" class="flex items-center gap-2 px-3" :style="{ height: `${ROW}px` }" data-testid="chapter">
            <span class="w-9 shrink-0 text-end text-sm tabular-nums text-muted">{{ index + 1 }}</span>
            <UButton
              :icon="playing === chapter.startMs ? 'nucleo:media-stop' : 'nucleo:media-play'"
              size="sm"
              color="neutral"
              variant="ghost"
              :aria-label="playing === chapter.startMs ? t('listen.stop') : t('chapters.listen', { n: index + 1 })"
              :disabled="!entry.info.sound"
              @click="listen(chapter.startMs)"
            />
            <UInput
              :model-value="wrong[index] ?? formatTime(chapter.startMs)"
              :aria-label="t('chapters.start', { n: index + 1 })"
              :aria-invalid="index in wrong"
              :color="index in wrong ? 'error' : 'primary'"
              :highlight="index in wrong"
              :disabled="index === 0"
              class="w-28 shrink-0 tabular-nums"
              data-testid="chapter-start"
              @change="setStart(index, ($event.target as HTMLInputElement).value)"
            />
            <UInput v-model="chapter.title" :aria-label="t('chapters.name', { n: index + 1 })" class="min-w-0 flex-1" data-testid="chapter-title" />
            <span class="hidden w-28 shrink-0 text-end text-sm tabular-nums text-muted sm:block">{{ formatLength(lengthOf(index)) }}</span>
            <UButton icon="nucleo:trash" size="sm" color="neutral" variant="ghost" :aria-label="t('chapters.remove', { n: index + 1 })" data-testid="remove-chapter" @click="remove(index)" />
          </li>
        </ul>
      </div>
    </div>
    <p v-if="Object.keys(wrong).length" class="flex items-center gap-2 text-sm text-highlighted" role="alert">
      <UIcon name="nucleo:circle-warning" class="size-4 text-error" />{{ t('chapters.wrong', { end: formatTime(entry.info.durationMs) }) }}
    </p>
  </div>
</template>