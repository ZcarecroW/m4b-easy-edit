<script setup lang="ts">
// The sound a book is to get: format, quality, volume - and listening to it before.
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import type { SoundFormat } from '@/bindings/SoundFormat'
import ListenCard from '@/components/ListenCard.vue'
import VolumeRow from '@/components/VolumeRow.vue'
import { useOutlook } from '@/composables/useOutlook'
import { FORMAT_NAMES, formatRate } from '@/lib/format'
import type { Entry } from '@/stores/books'
import { useSettingsStore } from '@/stores/settings'

const { entry } = defineProps<{ entry: Entry }>()
const { t, locale } = useI18n()
const settings = useSettingsStore()
const outlook = useOutlook(() => entry)

type Choice = 'keep' | 'heAac' | 'aacLc' | 'xheAac'
const formats = computed(() =>
  (['keep', 'heAac', 'aacLc', 'xheAac'] as const).map((value: Choice) => ({
    value,
    label: t(`format.${value}.title`),
    description: t(`format.${value}.text`),
  })),
)
const format = computed<Choice>({
  get: () => (entry.sound?.format as Exclude<Choice, 'keep'>) ?? 'keep',
  set: (value) => {
    entry.sound = value === 'keep' ? null : { ...(entry.sound ?? settings.sound), format: value as SoundFormat }
  },
})

const levels = computed(() =>
  [0, 1, 2, 3].map((value) => ({
    value,
    label: t(`quality.${value}`),
    // The space keeps the height while Rust calculates.
    description: outlook.value ? `${outlook.value.steps[value]} kbit/s` : ' ',
  })),
)
const level = computed({
  // -1: none of them, the bitrate was chosen by hand
  get: () => entry.sound?.level ?? -1,
  set: (value) => {
    if (entry.sound) entry.sound.level = value
  },
})

const channels = computed({
  get: () => (entry.sound?.channels === 1 ? 'mono' : 'stereo'),
  set: (value) => {
    if (entry.sound) entry.sound.channels = value === 'mono' ? 1 : null
  },
})
const channelItems = computed(() => [
  { value: 'stereo', label: t('sound.stereo') },
  { value: 'mono', label: t('sound.mono') },
])

const exact = ref(false)
const bitrates = computed(() => (outlook.value?.bitrates ?? []).map((value) => ({ value, label: `${value} kbit/s` })))
const bitrate = computed({
  get: () => outlook.value?.kbits,
  set: (value) => {
    if (entry.sound && value) Object.assign(entry.sound, { level: null, kbits: value })
  },
})
const rates = computed(() => [
  { value: 0, label: t('quality.automatic', { rate: outlook.value ? formatRate(outlook.value.sampleRate, locale.value) : '' }) },
  ...(outlook.value?.sampleRates ?? []).map((value) => ({ value, label: formatRate(value, locale.value) })),
])
const rate = computed({
  // one this book cannot have counts as "automatic"
  get: () => (outlook.value?.sampleRates.includes(entry.sound?.sampleRate ?? 0) ? entry.sound!.sampleRate! : 0),
  set: (value) => {
    if (entry.sound) entry.sound.sampleRate = value || null
  },
})

/** Remarks about a choice that is possible but not wise. */
const remark = computed(() => {
  if (!outlook.value || !entry.sound) return null
  if (outlook.value.format === 'xheAac' && outlook.value.channels === 2) return t('remark.xheStereo')
  if (outlook.value.bytes > entry.info.fileSize * 0.97) return t('remark.notSmaller', { kbits: entry.info.kbits })
  return null
})
</script>

<template>
  <UAlert
    v-if="entry.info.problem"
    color="warning"
    variant="subtle"
    icon="nucleo:triangle-warning"
    :title="t(`problem.${entry.info.problem.kind}.title`)"
    :description="t(`problem.${entry.info.problem.kind}.text`, { name: entry.info.problem.name })"
    data-testid="sound-problem"
  />
  <div v-else class="space-y-7">
    <section class="space-y-3">
      <h2 id="format-title" class="heading">{{ t('format.title') }}</h2>
      <URadioGroup
        v-model="format"
        :items="formats"
        variant="card"
        aria-labelledby="format-title"
        :ui="{ fieldset: 'grid gap-3 sm:grid-cols-2', item: 'items-start', description: 'text-toned' }"
        data-testid="format"
      />
    </section>

    <template v-if="entry.sound">
      <section class="space-y-3">
        <h2 id="quality-title" class="heading">{{ t('quality.title') }}</h2>
        <div class="surface divide-y divide-default *:px-5 *:py-4">
          <URadioGroup
            v-model="level"
            :items="levels"
            orientation="horizontal"
            variant="card"
            indicator="hidden"
            aria-labelledby="quality-title"
            :ui="{ fieldset: 'grid grid-cols-2 gap-2 sm:grid-cols-4', item: 'justify-center' }"
            data-testid="levels"
          >
            <template #description="{ item }"><span :data-testid="`level-${item.value}`">{{ item.description }}</span></template>
          </URadioGroup>

          <UFormField
            v-if="(entry.info.sound?.channels ?? 1) > 1"
            :label="t('quality.channels')"
            :description="t('quality.channelsHint')"
            orientation="horizontal"
          >
            <UTabs v-model="channels" :items="channelItems" :content="false" size="sm" class="w-44" data-testid="channels" />
          </UFormField>

          <VolumeRow :entry="entry" />

          <div>
            <UButton
              color="neutral"
              variant="link"
              size="sm"
              class="px-0"
              :label="t('quality.exact')"
              :trailing-icon="exact ? 'nucleo:chevron-up' : 'nucleo:chevron-down'"
              :aria-expanded="exact"
              data-testid="exact"
              @click="exact = !exact"
            />
            <div v-if="exact" class="mt-3 grid gap-4 sm:grid-cols-2">
              <UFormField :label="t('quality.bitrate')">
                <USelect v-model="bitrate" :items="bitrates" class="w-full" data-testid="bitrate" />
              </UFormField>
              <UFormField :label="t('quality.rate')">
                <USelect v-model="rate" :items="rates" class="w-full" data-testid="rate" />
              </UFormField>
            </div>
          </div>
        </div>
        <p v-if="outlook" class="text-sm text-muted" data-testid="outlook">
          {{ t('quality.result', { format: FORMAT_NAMES[outlook.format], kbits: outlook.kbits, channels: outlook.channels === 1 ? t('sound.mono') : t('sound.stereo'), rate: formatRate(outlook.sampleRate, locale) }) }}
        </p>
        <p v-if="remark" class="flex items-start gap-2 text-sm text-toned" data-testid="remark">
          <UIcon name="nucleo:circle-info" class="mt-0.5 size-4 shrink-0 text-primary" />{{ remark }}
        </p>
      </section>
    </template>

    <ListenCard :entry="entry" />
  </div>
</template>