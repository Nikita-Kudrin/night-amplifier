<script lang="ts">
/** A chip's tint: `plain` and `primary` are text only, without a background. */
export type StatusTone = 'success' | 'warning' | 'error' | 'muted' | 'plain' | 'primary'
</script>

<script setup lang="ts">
/**
 * One chip in the status bar: an icon, one line of text, tinted by its tone. A
 * dismissible one clears on a click anywhere on it, and shows a × to say so.
 */
import StatusIcon from './ui/StatusIcon.vue'
import type {STATUS_ICON_SHAPES} from './ui/StatusIcon.vue'

withDefaults(defineProps<{
  tone?: StatusTone
  /** Shown unless the `icon` slot replaces it. */
  icon?: keyof typeof STATUS_ICON_SHAPES | undefined
  text: string
  dismissible?: boolean
  /** What a click does, in place of the × that only hides the chip. */
  dismissLabel?: string | undefined
}>(), {
  icon: undefined,
  tone: 'muted',
  dismissible: false,
  dismissLabel: undefined,
})

const emit = defineEmits<{dismiss: []}>()
</script>

<template>
  <div
      class="status-item status-chip"
      :class="[`tone-${tone}`, {dismissible}]"
      @click="dismissible && emit('dismiss')"
  >
    <slot name="icon">
      <StatusIcon v-if="icon" :name="icon"/>
    </slot>
    <span class="status-chip-text">{{ text }}</span>
    <button v-if="dismissible && dismissLabel" class="btn-action">{{ dismissLabel }}</button>
    <button v-else-if="dismissible" class="btn-close btn-dismiss" aria-label="Dismiss">&times;</button>
  </div>
</template>

<style scoped>
.status-chip {
  display: flex;
  align-items: center;
  gap: 0.375rem;
  white-space: nowrap;
  padding: 0.25rem 0.5rem;
  border-radius: var(--radius-sm);
  max-width: 300px;
  color: var(--chip-fg);
  background: var(--chip-bg);
}

.status-chip-text {
  overflow: hidden;
  text-overflow: ellipsis;
}

.dismissible {
  cursor: pointer;
}

.tone-success {
  --chip-fg: var(--success);
  --chip-bg: var(--success-bg);
}

.tone-warning {
  --chip-fg: var(--warning);
  --chip-bg: var(--warning-bg);
}

.tone-error {
  --chip-fg: var(--error);
  --chip-bg: var(--error-bg);
}

/* A cancel or a blocker is not a fault: muted, not red. */
.tone-muted {
  --chip-fg: var(--text-secondary);
  --chip-bg: var(--surface-hover);
}

.tone-plain {
  --chip-fg: var(--text-secondary);
  --chip-bg: transparent;
}

.tone-primary {
  --chip-fg: var(--primary);
  --chip-bg: transparent;
}

/* Inherits the chip's click: a stray tap that stops a telescope does no harm. */
.btn-action {
  background: none;
  border: 1px solid currentColor;
  border-radius: var(--radius-sm);
  color: inherit;
  font: inherit;
  padding: 0 0.375rem;
  cursor: pointer;
}

.btn-dismiss {
  opacity: 0.7;
}

.btn-dismiss:hover {
  opacity: 1;
}
</style>
