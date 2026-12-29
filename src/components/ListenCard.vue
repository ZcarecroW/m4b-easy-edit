<script setup lang="ts">
// The same passage as it is and as it would become. Both run side by side in Rust (player.rs), so switching stays at
// the same word.
import { computed, onScopeDispose, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useErrorToast } from '@/composables/useErrorToast'
import { formatTime } from '@/lib/format'
import { api } from '@/lib/ipc'
import type { Entry } from '@/stores/books'

const LENGTH = 20_000

const { entry } = defineProps<{ entry: Entry }>()
const { t } = useI18n()
const showError = useErrorToast()

const last = computed(() => Math.max(0, entry.info.durationMs - LENGTH))
/** Not the very beginning: that is often music or silence. */
const start = ref(0)
watch(() => entry.info.id, () => (start.value = Math.round(last.value * 0.1)), { immediate: true })

const chapter = computed(() => entry.chapters.findLast((c) => c.startMs <= start.value)?.title ?? '')

const state = ref<'silent' | 'preparing' | 'playing'>('silent')
const position = ref(0)
const version = ref<'before' | 'after'>('after')
const versions = computed(() => [
  { value: 'before', label: t('listen.before') },
  { value: 'after', label: t('listen.after'), disabled: !entry.sound },
])
const heard = computed({
  get: () => (entry.sound ? version.value : 'before'),
  set: (value) => (version.value = value),
})
watch(heard, (value) => {
  if (state.value === 'playing') void api.listenTo(value === 'after')
})

let turn = 0
async function play() {
  const mine = ++turn
  const converted = heard.value === 'after'
  state.value = 'preparing'
  position.value = 0
  try {
    await api.listen(
      { book: entry.info.id, sound: entry.sound, startMs: start.value, lengthMs: LENGTH, converted },
      (now) => {
        if (mine !== turn) return
        // switched while it was being prepared
        if (state.value === 'preparing' && converted !== (heard.value === 'after')) void api.listenTo(!converted)
        state.value = 'playing'
        position.value = now.positionMs
      },
    )
  } catch (error) {
    if (mine === turn) showError(error)
  } finally {
    if (mine === turn) state.value = 'silent'
  }
}
function stop() {
  turn++
  state.value = 'silent'
  void api.stopListening()
}
/** What is heard has to be what is chosen. */
watch([() => entry.info.id, () => entry.sound, start], () => state.value !== 'silent' && stop(), { deep: true })
onScopeDispose(() => state.value !== 'silent' && stop())
</script>

<template>
  <section class="space-y-3">
    <h2 class="heading">{{ t('listen.title') }}</h2>
    <div class="surface space-y-4 p-5">
      <div class="flex flex-wrap items-center gap-4">
        <UButton
          :icon="state === 'playing' ? 'nucleo:media-stop' : 'nucleo:media-play'"
          color="neutral"
          variant="outline"
          :loading="state === 'preparing'"
          :label="state === 'playing' ? t('listen.stop') : state === 'preparing' ? t('listen.preparing') : t('listen.play')"
          data-testid="listen"
          @click="state === 'playing' ? stop() : play()"
        />
        <UTabs v-model="heard" :items="versions" :content="false" size="sm" class="w-52" data-testid="version" />
        <p class="min-w-0 flex-1 truncate text-sm text-muted">{{ entry.sound ? t('listen.hint') : t('listen.onlyOriginal') }}</p>
      </div>
      <div class="flex items-center gap-4">
        <span class="w-20 shrink-0 text-sm tabular-nums text-toned" data-testid="listen-time">{{ formatTime(state === 'playing' ? start + position : start).replace(/\.\d$/, '') }}</span>
        <USlider v-model="start" :min="0" :max="Math.max(last, 1)" :step="1000" :aria-label="t('listen.position')" class="flex-1" data-testid="position" />
        <span class="w-56 shrink-0 truncate text-end text-sm text-muted">{{ chapter }}</span>
      </div>
    </div>
  </section>
</template>