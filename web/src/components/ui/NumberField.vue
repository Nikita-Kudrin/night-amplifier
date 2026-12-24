<script setup lang="ts">
/**
 * A typed number, committed on change. It shows `modelValue`, what is in force: a value
 * that is no number (emptied, or failing `valid`) reads it again and commits nothing, and
 * so does one the server took differently or refused, once `commit` settles.
 */
const props = withDefaults(defineProps<{
  modelValue: number
  /** Takes the typed number; a promise is waited for before the value in force shows again. */
  commit: (value: number) => unknown
  valid?: (value: number) => boolean
  min?: number | undefined
  max?: number | undefined
  step?: number | undefined
  title?: string | undefined
}>(), {
  valid: () => true,
  min: undefined,
  max: undefined,
  step: undefined,
  title: undefined,
})

async function handleChange(event: Event) {
  const input = event.target as HTMLInputElement
  const typed = input.value
  const value = typed === '' ? NaN : Number(typed)
  if (Number.isFinite(value) && props.valid(value)) {
    await props.commit(value)
    // Typed on meanwhile: that edit is newer, and commits itself.
    if (input.value !== typed) return
  }
  // By hand: a value that did not change redraws nothing.
  input.value = String(props.modelValue)
}
</script>

<template>
  <input
      type="number"
      :value="modelValue"
      :min="min"
      :max="max"
      :step="step"
      :title="title"
      @change="handleChange"
  />
</template>
