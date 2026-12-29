// How Nuxt UI's components look in every fabula app. Colours and levels are in fabula.css; here is only what
// Nuxt UI decides differently. Class names are literal: Tailwind reads them from this file.
//
// Changed on purpose:
// - Whatever floats is `level-overlay`: in dark mode Nuxt UI gives menus and dialogs the colour of the page,
//   so nothing shows that they lie above it.
// - The page behind a dialog gets darker in both themes. Nuxt UI lays a light grey over it.
// - A chosen tab is a raised piece of the bar, not a white pill in dark mode and a black one in light mode.
// - Filled buttons move away from their text colour under the pointer. Nuxt UI makes them see-through, and
//   white text on them falls below 4.5:1.
// - Text of a notice is plain text; only its icon and frame carry the colour.

const veil = 'bg-(--fabula-veil)'
const floating = 'level-overlay rounded-lg shadow-lg ring ring-default'
/** A field to type or choose in: a well in dark mode, white in light mode. */
const field = { outline: 'bg-field ring-accented hover:ring-(--fabula-line-strong)', subtle: 'bg-field' }
const item = 'before:rounded-sm'
// Nuxt UI writes hints in fields in `text-dimmed`: 3.4:1 in light mode, 4.1:1 in dark mode, too little to read (WCAG asks for 4.5:1)
const hint = 'placeholder:text-muted'

export const fabulaUi = {
  // --- buttons and badges ---------------------------------------------------------------------
  button: {
    compoundVariants: [
      { color: 'primary', variant: 'solid', class: 'hover:bg-(--fabula-accent-hover) active:bg-(--fabula-accent-hover)' },
      { color: 'secondary', variant: 'solid', class: 'hover:bg-(--fabula-secondary-hover) active:bg-(--fabula-secondary-hover)' },
      { color: 'success', variant: 'solid', class: 'hover:bg-(--fabula-success-hover) active:bg-(--fabula-success-hover)' },
      { color: 'info', variant: 'solid', class: 'hover:bg-(--fabula-info-hover) active:bg-(--fabula-info-hover)' },
      { color: 'warning', variant: 'solid', class: 'hover:bg-(--fabula-warning-hover) active:bg-(--fabula-warning-hover)' },
      { color: 'error', variant: 'solid', class: 'hover:bg-(--fabula-error-hover) active:bg-(--fabula-error-hover)' },
      { color: 'neutral', variant: 'outline', class: 'bg-control shadow-xs hover:bg-(--fabula-control-hover) active:bg-(--fabula-control-hover)' },
    ],
  },
  badge: {
    compoundVariants: [
      { color: 'neutral', variant: 'subtle', class: 'bg-elevated text-toned ring-default' },
      { color: 'neutral', variant: 'outline', class: 'text-toned ring-accented' },
    ],
  },

  // --- fields ---------------------------------------------------------------------------------
  input: { slots: { base: hint }, variants: { variant: field } },
  textarea: { slots: { base: hint }, variants: { variant: field } },
  inputNumber: { slots: { base: hint }, variants: { variant: field } },
  inputTags: { slots: { input: hint }, variants: { variant: field } },
  inputMenu: { slots: { base: hint, content: floating, item }, variants: { variant: field } },
  select: { slots: { placeholder: 'text-muted', content: floating, item }, variants: { variant: field } },
  selectMenu: { slots: { placeholder: 'text-muted', content: floating, item }, variants: { variant: field } },
  checkbox: {
    slots: { base: 'bg-field' },
    variants: { variant: { card: { root: 'bg-default level-raised shadow-raised' } } },
  },
  radioGroup: {
    slots: { base: 'bg-field', indicator: 'after:bg-(--fabula-on-accent)' },
    variants: { variant: { card: { item: 'bg-default level-raised shadow-raised' } } },
  },
  switch: { slots: { thumb: 'bg-white shadow-sm' } },
  slider: { slots: { thumb: 'bg-white shadow-sm' } },

  // One setting per row: words left, the control at the right edge, never squeezed.
  formField: { variants: { orientation: { horizontal: { root: 'place-items-center gap-6', wrapper: 'min-w-0 wrap-anywhere', container: 'mt-0 shrink-0' } } } },

  // --- surfaces -------------------------------------------------------------------------------
  card: { variants: { variant: { outline: { root: 'bg-default level-raised shadow-raised' }, subtle: { root: 'bg-default level-raised shadow-raised' } } } },
  pageCard: {
    slots: { title: 'text-[15px]', description: 'text-sm text-muted' },
    variants: { variant: { outline: { root: 'bg-default level-raised shadow-raised' }, subtle: { root: 'bg-default level-raised shadow-raised' } } },
  },
  alert: { slots: { title: 'text-highlighted', description: 'text-toned opacity-100' } },
  // An empty page needs no frame around its nothing.
  empty: { defaultVariants: { variant: 'naked' } },

  // --- what floats ----------------------------------------------------------------------------
  dropdownMenu: { slots: { content: floating, item } },
  contextMenu: { slots: { content: floating, item } },
  popover: { slots: { content: floating } },
  tooltip: { slots: { content: 'level-overlay h-7 rounded-sm shadow-md' } },
  toast: { slots: { root: 'level-overlay shadow-lg' } },
  modal: { slots: { content: 'level-overlay' }, variants: { overlay: { true: { overlay: veil } } } },
  slideover: { slots: { overlay: veil, content: 'level-raised' } },
  drawer: { slots: { overlay: veil, content: 'level-raised' } },

  // --- navigation -----------------------------------------------------------------------------
  tabs: {
    compoundVariants: [
      { color: 'primary', variant: 'pill', class: { indicator: 'bg-(--fabula-chosen) ring ring-default', trigger: 'data-[state=active]:text-highlighted' } },
      { color: 'neutral', variant: 'pill', class: { indicator: 'bg-(--fabula-chosen) ring ring-default', trigger: 'data-[state=active]:text-highlighted' } },
    ],
  },
  navigationMenu: {
    variants: { active: { false: { link: 'text-toned', linkLeadingIcon: 'text-muted' } } },
    compoundVariants: [
      // Entry of the sidebar: the chosen one is a lit row with a mark in the app's colour.
      { orientation: 'vertical', collapsed: false, class: { link: 'px-3 py-2 gap-2.5' } },
      {
        color: 'primary',
        variant: 'pill',
        orientation: 'vertical',
        active: true,
        class: {
          link: 'text-highlighted before:bg-(--fabula-chosen) before:shadow-xs before:ring before:ring-default after:absolute after:start-0 after:inset-y-2.5 after:w-[3px] after:rounded-full after:bg-primary',
        },
      },
    ],
  },

  // Text on the accent where Nuxt UI writes `bg-primary` behind a state (fabula.css covers the plain class).
  calendar: { slots: { cellTrigger: 'data-selected:[--ui-text-inverted:var(--fabula-on-accent)]' } },
  stepper: { slots: { trigger: 'group-data-[state=active]:[--ui-text-inverted:var(--fabula-on-accent)] group-data-[state=completed]:[--ui-text-inverted:var(--fabula-on-accent)]' } },
  timeline: { slots: { indicator: 'group-data-[state=active]:[--ui-text-inverted:var(--fabula-on-accent)] group-data-[state=completed]:[--ui-text-inverted:var(--fabula-on-accent)]' } },

  // --- the window -----------------------------------------------------------------------------
  dashboardSidebar: { slots: { root: 'border-0', body: 'px-3 py-3', footer: 'px-3 py-2' } },
  // The page is a sheet on the shell. What is scrolled away fades below the title instead of being cut; it only
  // takes the padding, so a body without one needs `mask-none`.
  dashboardPanel: {
    slots: {
      root: 'bg-default lg:rounded-tl-xl lg:shadow-(--fabula-sheet-shadow)',
      body: 'mask-[linear-gradient(transparent,black_0.875rem)]',
    },
  },
  dashboardNavbar: { slots: { root: 'border-b-0', title: 'text-lg' } },
}
