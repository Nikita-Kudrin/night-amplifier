<script setup lang="ts">
import BaseIcon from './BaseIcon.vue'

/**
 * The chevron that folds a section: down while open, turned left while folded.
 * `v-model` is whether it is folded. Its click bubbles on, so `useClickOutside` popovers
 * close when a panel folds; inside a header that folds on click itself, bind only
 * `:model-value` and let the header fold, or one click folds twice.
 */
const collapsed = defineModel<boolean>({default: false})

withDefaults(defineProps<{
  title?: string
  size?: number
}>(), {
  title: 'Toggle section',
  size: 12,
})
</script>

<template>
  <button
      type="button"
      class="collapse-toggle"
      :title="title"
      :aria-expanded="!collapsed"
      @click="collapsed = !collapsed"
  >
    <BaseIcon name="chevron" :class="{collapsed}" :size="size"/>
  </button>
</template>
