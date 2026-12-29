<script setup lang="ts">
// "As loud as other audiobooks": a switch, and what it means for this book once that is measured.
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import type { LoudnessInfo } from '@/bindings/LoudnessInfo'
import { useErrorToast } from '@/composables/useErrorToast'
import { api, IpcError, newJob } from '@/lib/ipc'
import type { Entry } from '@/stores/books'

/** LUFS; the engine calls it `level::USUAL`. */
const USUAL = -18

const { entry } = defineProps<{ entry: Entry }>()
const { t, n } = useI18n()
const showError = useErrorToast()

const on = computed({
  get: () => entry.sound?.loudness != null,
  set: (value) => {
    if (entry.sound) entry.sound.loudness = value ? USUAL : null
  },
})
const channels = computed(() => (entry.sound?.channels === 1 ? 1 : Math.min(entry.info.sound?.channels ?? 1, 2)))

const found = shallowRef<LoudnessInfo | null>(null)
const progress = ref(0)
let job = 0

function stop() {
  if (job) void api.cancel(job)
  job = 0
}

async function measure() {
  stop()
  found.value = null
  progress.value = 0
  const mine = (job = newJob())
  try {
    const answer = await api.loudness(mine, entry.info.id, channels.value, (share) => {
      if (job === mine) progress.value = share
    })
    if (job === mine) found.value = answer
  } catch (error) {
    if (!(error instanceof IpcError && error.kind === 'cancelled')) showError(error)
  } finally {
    if (job === mine) job = 0
  }
}
watch([on, channels, () => entry.info.id], ([active]) => (active ? void measure() : stop()), { immediate: true })
onScopeDispose(stop)

const hint = computed(() => {
  if (!on.value) return t('volume.hint')
  if (!found.value) return t('volume.measuring', { percent: Math.round(progress.value * 100) })
  const { loudness, gain } = found.value
  const values = { loudness: n(loudness, 'tenth'), gain: n(Math.abs(gain), 'tenth') }
  return Math.abs(gain) < 0.5 ? t('volume.fine', values) : gain > 0 ? t('volume.louder', values) : t('volume.quieter', values)
})
</script>

<template>
  <UFormField :label="t('volume.label')" :description="hint" orientation="horizontal">
    <USwitch v-model="on" data-testid="volume" />
  </UFormField>
</template>