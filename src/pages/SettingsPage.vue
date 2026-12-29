<script setup lang="ts">
import { useColorMode } from '@vueuse/core'
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import type { UpdatePolicy } from '@/bindings/UpdatePolicy'
import SettingsCard from '@/components/SettingsCard.vue'
import { useErrorToast } from '@/composables/useErrorToast'
import { useUpdates } from '@/composables/useUpdates'
import { useZoom, ZOOM_STEPS } from '@/composables/useZoom'
import type { LocaleSetting } from '@/i18n'
import { api } from '@/lib/ipc'
import { useSettingsStore } from '@/stores/settings'

const { t } = useI18n()
const router = useRouter()
const settings = useSettingsStore()
// `store` holds the user's choice ('auto' | 'light' | 'dark'); the mode itself is derived.
const colorModeChoice = useColorMode().store
const updates = useUpdates()
const zoom = useZoom()
const showError = useErrorToast()

// Kept by Rust, which also looks for updates while this interface does not exist.
const policy = ref<UpdatePolicy | null>(null)
/** Not a package of the system, which asks for a password. */
const updatesItself = ref(true)
onMounted(async () => {
  try {
    updatesItself.value = (await api.appInfo()).updatesItself
    policy.value = await api.updatePolicy()
    watch(policy, (value) => value && void api.setUpdatePolicy(value).catch(showError), { deep: true })
  } catch (error) {
    showError(error)
  }
})
const intervals = computed(() => [
  { label: t('settings.never'), value: 0 },
  { label: t('settings.everyHours', { n: 6 }), value: 6 },
  { label: t('settings.daily'), value: 24 },
  { label: t('settings.weekly'), value: 168 },
])

const zoomLevels = ZOOM_STEPS.map((value) => ({ label: `${Math.round(value * 100)} %`, value }))
const zoomLevel = computed({
  get: () => settings.zoom,
  set: (value: number) => void zoom.apply(value),
})

const colorModes = computed(() => [
  { label: t('settings.system'), value: 'auto', icon: 'nucleo:monitor' },
  { label: t('settings.light'), value: 'light', icon: 'nucleo:sun' },
  { label: t('settings.dark'), value: 'dark', icon: 'nucleo:moon' },
])

const languages = computed<{ label: string; value: LocaleSetting }[]>(() => [
  { label: t('settings.system'), value: 'system' },
  { label: 'Deutsch', value: 'de' },
  { label: 'English', value: 'en' },
])

const saveModes = computed(() => [
  { label: t('save.beside'), value: 'beside' },
  { label: t('save.replace'), value: 'replace' },
])
</script>

<template>
  <UDashboardPanel id="settings">
    <template #header>
      <UDashboardNavbar :title="t('settings.title')">
        <template #leading>
          <UButton icon="nucleo:chevron-left" color="neutral" variant="ghost" :aria-label="t('settings.back')" data-testid="back" @click="router.push('/')" />
        </template>
      </UDashboardNavbar>
    </template>

    <template #body>
      <div class="mx-auto w-full max-w-3xl space-y-8" data-testid="settings-page">
        <SettingsCard :title="t('settings.appearance')">
          <UFormField :label="t('settings.colorMode')" orientation="horizontal">
            <USelect v-model="colorModeChoice" :items="colorModes" class="w-48" data-testid="color-mode" />
          </UFormField>
          <UFormField :label="t('settings.language')" orientation="horizontal">
            <USelect v-model="settings.locale" :items="languages" class="w-48" data-testid="language" />
          </UFormField>
          <UFormField :label="t('settings.zoom')" :description="t('settings.zoomHint')" orientation="horizontal">
            <USelect v-model="zoomLevel" :items="zoomLevels" class="w-48" data-testid="zoom" />
          </UFormField>
        </SettingsCard>

        <SettingsCard :title="t('settings.saving')">
          <UFormField :label="t('settings.saveMode')" :description="t('settings.saveModeHint')" orientation="horizontal">
            <USelect v-model="settings.saveMode" :items="saveModes" class="w-48" data-testid="settings-save-mode" />
          </UFormField>
        </SettingsCard>

        <SettingsCard :title="t('settings.updates')">
          <template v-if="policy">
            <UFormField :label="t('settings.updateAtStart')" orientation="horizontal">
              <USwitch v-model="policy.atStart" data-testid="update-at-start" />
            </UFormField>
            <UFormField :label="t('settings.updateEvery')" :description="t('settings.updateEveryHint')" orientation="horizontal">
              <USelect v-model="policy.everyHours" :items="intervals" class="w-48" data-testid="update-every" />
            </UFormField>
            <UFormField :label="t('settings.updateInstall')" :description="updatesItself ? t('settings.updateInstallHint') : t('settings.updateInstallNot')" orientation="horizontal">
              <USwitch v-model="policy.install" :disabled="!updatesItself" data-testid="update-install" />
            </UFormField>
          </template>
          <div>
            <UButton
              icon="nucleo:refresh"
              color="neutral"
              variant="outline"
              :loading="updates.state.value.state === 'checking'"
              :label="t('settings.checkUpdates')"
              data-testid="check-updates"
              @click="updates.check"
            />
          </div>
        </SettingsCard>
      </div>
    </template>
  </UDashboardPanel>
</template>