<script setup lang="ts">
/**
 * A switch with its label. `locked` is a Pro feature without the licence: the switch stays
 * visible, disabled and marked, and reads off whatever is saved, since the feature is not
 * running. The saved value is never touched, so a licence brings the observer's choice back.
 */
import {computed} from 'vue'
import BaseInfoIcon from './BaseInfoIcon.vue'
import BaseProLock from './BaseProLock.vue'

const props = withDefaults(defineProps<{
  modelValue?: boolean
  label?: string
  size?: 'small' | 'normal'
  help?: string
  disabled?: boolean
  /** Whether the feature is unavailable; `proFeature` names it on the lock. */
  locked?: boolean
  proFeature?: string
}>(), {
  modelValue: false,
  label: '',
  size: 'normal',
  help: '',
  disabled: false,
  locked: false,
  proFeature: '',
})

const checked = computed(() => props.modelValue && !props.locked)
const inert = computed(() => props.disabled || props.locked)

const emit = defineEmits<{'update:modelValue': [value: boolean]}>()

import { useScrollProtect } from '../../composables/useScrollProtect'

const { blockIfScrolling } = useScrollProtect()

function handleChange(event: Event) {
  if (blockIfScrolling(event, checked.value)) return
  emit('update:modelValue', (event.target as HTMLInputElement).checked)
}
</script>

<template>
  <label class="toggle-label" :class="{ 'toggle-small': size === 'small', 'toggle-disabled': inert }">
    <input
        type="checkbox"
        :checked="checked"
        :disabled="inert"
        class="toggle"
        @change="handleChange"
    />
    <span v-if="label" class="toggle-text">
      {{ label }}
      <BaseInfoIcon v-if="help" :message="help"/>
      <BaseProLock v-if="locked && proFeature" :feature="proFeature"/>
      <slot name="label-extra"></slot>
    </span>
    <slot v-else/>
  </label>
</template>

<style scoped>
.toggle-label {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  cursor: pointer;
}

.toggle {
  width: 36px;
  height: 20px;
  appearance: none;
  background: var(--surface-elevated);
  border-radius: 10px;
  position: relative;
  cursor: pointer;
  transition: background var(--transition-normal);
  flex-shrink: 0;
}

.toggle::before {
  content: '';
  position: absolute;
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: var(--text-muted);
  top: 3px;
  left: 3px;
  transition: transform var(--transition-normal),
  background var(--transition-normal);
}

.toggle:checked {
  background: var(--primary);
}

.toggle:checked::before {
  transform: translateX(16px);
  background: var(--on-primary);
}

.toggle-text {
  font-size: var(--fs-md);
  color: var(--text-primary);
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
}

/* Small variant */
.toggle-small .toggle {
  width: 32px;
  height: 18px;
}

.toggle-small .toggle::before {
  width: 12px;
  height: 12px;
}

.toggle-small .toggle:checked::before {
  transform: translateX(14px);
}

.toggle-small .toggle-text {
  font-size: var(--fs-xs);
  font-weight: 500;
  color: var(--text-secondary);
  letter-spacing: 0.03em;
}

.toggle-disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.toggle-disabled .toggle {
  cursor: not-allowed;
}
</style>
