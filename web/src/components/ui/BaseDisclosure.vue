<script setup lang="ts">
/**
 * A section folded by default. Native `<details>`, so the keyboard, screen readers and the
 * browser's find-in-page (which opens the section holding a match) come with it. `lazy` keeps
 * the body out of the DOM until the first open, for Pro's 334 KB third-party notice; once
 * rendered it stays, so folding and reopening costs nothing. `#extra` follows the title in
 * the summary (a component's licence ids).
 */
import {ref, watch} from 'vue'

const open = defineModel<boolean>('open', {default: false})

const props = defineProps<{
  title: string
  lazy?: boolean
  /** A row in a long list: body-sized text rather than a heading's. */
  compact?: boolean
}>()

const rendered = ref(open.value || !props.lazy)
watch(open, (isOpen) => {
  if (isOpen) rendered.value = true
})

function onToggle(event: Event) {
  open.value = (event.target as HTMLDetailsElement).open
}
</script>

<template>
  <details class="base-disclosure" :class="{compact}" :open="open" @toggle="onToggle">
    <summary class="disclosure-summary">
      <svg
          class="disclosure-chevron"
          aria-hidden="true"
          viewBox="0 0 24 24"
          width="14"
          height="14"
          fill="none"
          stroke="currentColor"
          stroke-width="2"
      >
        <path d="M6 9l6 6 6-6"/>
      </svg>
      <span class="disclosure-title">{{ title }}</span>
      <slot name="extra"/>
    </summary>
    <div v-if="rendered" class="disclosure-body">
      <slot/>
    </div>
  </details>
</template>

<style scoped>
.disclosure-summary {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.5rem;
  list-style: none;
  cursor: pointer;
  font-size: var(--fs-lg);
  font-weight: 600;
  color: var(--text-primary);
  border-radius: var(--radius-xs);
}

.compact > .disclosure-summary {
  font-size: var(--fs-base);
  font-weight: 500;
  gap: 0.375rem;
}

.disclosure-summary::-webkit-details-marker {
  display: none;
}

.disclosure-chevron {
  flex-shrink: 0;
  color: var(--text-muted);
  transform: rotate(-90deg);
  transition: transform var(--transition-normal);
}

.base-disclosure[open] > .disclosure-summary .disclosure-chevron {
  transform: none;
}

.disclosure-summary:hover .disclosure-chevron {
  color: var(--text-primary);
}

.disclosure-body {
  margin-top: 0.5rem;
}
</style>
