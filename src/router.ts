import { createRouter, createWebHashHistory } from 'vue-router'

// Hash history: works with Tauri's custom protocol without any server-side fallback.
export const router = createRouter({
  history: createWebHashHistory(),
  routes: [
    { path: '/', name: 'book', component: () => import('@/pages/BookPage.vue') },
    { path: '/settings', name: 'settings', component: () => import('@/pages/SettingsPage.vue') },
  ],
})
