import { save as chooseFile } from '@tauri-apps/plugin-dialog'
import { useI18n } from 'vue-i18n'
import type { SaveTarget } from '@/bindings/SaveTarget'
import { useConfirm } from '@/composables/useConfirm'
import { FORMAT_NAMES } from '@/lib/format'
import { api } from '@/lib/ipc'
import { type Entry, outcome, pending, useBooksStore } from '@/stores/books'
import { useSettingsStore } from '@/stores/settings'

/** Saving one book or all of them, where the user has set it. */
export function useSaveBooks() {
  const { t } = useI18n()
  const books = useBooksStore()
  const settings = useSettingsStore()
  const confirm = useConfirm()

  /** What stands in brackets behind the name of a new file: "HE-AAC 48" */
  async function suffix(entry: Entry): Promise<string> {
    if (!entry.sound) return t('save.suffix')
    const { format, kbits } = await api.outlook(entry.info.id, entry.sound)
    return `${FORMAT_NAMES[format].replace(' v2', '')} ${kbits}`
  }

  async function target(entry: Entry): Promise<SaveTarget> {
    return settings.saveMode === 'replace' ? { kind: 'replace' } : { kind: 'beside', suffix: await suffix(entry) }
  }

  /** Cancelling is no error. */
  const quietly = (work: Promise<void>) => work.catch(() => undefined)

  const save = async (entry: Entry) => quietly(books.save(entry, await target(entry)))

  async function saveAs(entry: Entry) {
    const path = await chooseFile({
      title: t('save.as'),
      defaultPath: await api.suggestedPath(entry.info.id, await suffix(entry)),
      filters: [{ name: t('open.filter'), extensions: ['m4b', 'm4a'] }],
    })
    if (path) await quietly(books.save(entry, { kind: 'file', path }))
  }

  const sameSound = (a: Entry, b: Entry) => JSON.stringify(a.sound) === JSON.stringify(b.sound)

  /** The books [`saveAll`] would save; not those that are saved like this already. */
  const allFor = (entry: Entry) =>
    books.entries.filter((e) => (entry.sound && e.info.sound ? !(sameSound(e, entry) && outcome(e).saved) : pending(e)))

  /** Every book that has something to save, all of them with the sound chosen for this one. */
  async function saveAll(entry: Entry) {
    const all = allFor(entry)
    const n = all.length
    if (
      settings.saveMode === 'replace' &&
      !(await confirm({ title: t('save.allTitle', { n }), description: t('save.allText'), confirmLabel: t('save.allOk', { n }) }))
    )
      return
    if (entry.sound) for (const other of all) if (other.info.sound) other.sound = { ...entry.sound }
    await books.saveAll(all, target)
  }

  return { save, saveAs, saveAll, allFor }
}