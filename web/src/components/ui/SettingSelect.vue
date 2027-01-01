<script setup lang="ts" generic="T extends string | number">
/**
 * A settings row: label, help, and a compact select. A Pro option (`pro: true`) stays
 * listed but disabled and marked while `locked`, with the lock beside the label — Pro
 * controls stay visible and locked, never hidden. A saved Pro option reads as the first
 * free one meanwhile, which is what runs; the saved value is kept for a licence.
 */
import {computed} from 'vue'
import BaseInfoIcon from './BaseInfoIcon.vue'
import BaseProLock from './BaseProLock.vue'
import type {Option} from '../../constants/tables'

const model = defineModel<NoInfer<T>>({required: true})

const props = withDefaults(defineProps<{
  label: string
  help?: string
  /** The choices, in order. */
  options: readonly Option<T>[]
  id?: string | undefined
  /** Whether the Pro options are unavailable; `proFeature` names them on the lock. */
  locked?: boolean
  proFeature?: string
  disabled?: boolean
  selectClass?: string | unknown[] | Record<string, boolean>
}>(), {
  help: '',
  id: undefined,
  locked: false,
  proFeature: '',
  disabled: false,
  selectClass: '',
})

/** The chosen option's value. */
const emit = defineEmits<{change: [value: T]}>()

const shown = computed({
  get() {
    const chosen = props.options.find((opt) => opt.value === model.value)
    if (!props.locked || !chosen?.pro) return model.value
    return props.options.find((opt) => !opt.pro)?.value ?? model.value
  },
  set(value) {
    model.value = value
  },
})

/** A `<select>` holds every value as a string; the option it names has the value itself. */
function emitChange(event: Event) {
  const value = (event.target as HTMLSelectElement).value
  const chosen = props.options.find((opt) => String(opt.value) === value)
  if (chosen) emit('change', chosen.value)
}
</script>

<template>
  <div class="control-row">
    <label class="control-label control-label-inline" :for="id">
      {{ label }}
      <BaseProLock v-if="locked && proFeature" :feature="proFeature"/>
      <BaseInfoIcon v-if="help" :message="help"/>
    </label>
    <select
        :id="id"
        v-model="shown"
        class="select select-compact"
        :class="selectClass"
        :disabled="disabled"
        @change="emitChange"
    >
      <option
          v-for="opt in options"
          :key="opt.value"
          :value="opt.value"
          :disabled="opt.disabled || (opt.pro && locked)"
          :title="opt.title"
      >
        {{ opt.label }}{{ opt.pro && locked ? ' 🔒' : '' }}
      </option>
    </select>
  </div>
</template>
