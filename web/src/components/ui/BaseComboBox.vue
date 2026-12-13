<script setup lang="ts">
/**
 * A select that also takes typed text: pick an option, or type and press Enter (or leave
 * the field). Closed, it shows `display`; focused, the field holds `editValue` to edit.
 * Typing sends nothing until Enter or blur; Escape closes the list and puts the value to edit
 * back, keeping focus. `selected` (the current option) is `aria-selected`; the keyboard
 * highlight is `aria-activedescendant` alone.
 */
import {computed, nextTick, ref, useId, useTemplateRef, watch} from 'vue'

export interface ComboOption {
  id: string
  label: string
  /** A second, quieter line. */
  detail?: string
  /** Listed but not selectable. */
  disabled?: boolean
}

const props = withDefaults(defineProps<{
  /** Accessible name of the field. */
  label: string
  /** What the closed box shows. */
  display: string
  /** What the field holds to edit once focused. */
  editValue?: string
  options: readonly ComboOption[]
  /** Id of the current option, if one is. */
  selected?: string | undefined
  placeholder?: string
  disabled?: boolean
}>(), {
  editValue: '',
  selected: undefined,
  placeholder: '',
  disabled: false,
})

const emit = defineEmits<{
  select: [id: string]
  submit: [text: string]
}>()

const listId = useId()
const input = useTemplateRef<HTMLInputElement>('input')
const open = ref(false)
const focused = ref(false)
const text = ref('')
const edited = ref(false)
const active = ref(-1)

const shown = computed(() => (focused.value ? text.value : props.display))
const optionId = (index: number) => `${listId}-${index}`

/** Selects after the render, which writes `editValue` into the field. */
async function onFocus() {
  focused.value = true
  open.value = true
  text.value = props.editValue
  edited.value = false
  active.value = -1
  await nextTick()
  if (focused.value) input.value?.select()
}

function onInput(event: Event) {
  text.value = (event.target as HTMLInputElement).value
  edited.value = true
  active.value = -1
}

function close() {
  open.value = false
  focused.value = false
  active.value = -1
}

/** Leaving the field submits what was typed, as Enter would. */
function onBlur() {
  const typed = edited.value ? text.value : ''
  edited.value = false
  close()
  if (typed.trim()) emit('submit', typed)
}

function choose(index: number) {
  const option = props.options[index]
  if (!option || option.disabled) return
  edited.value = false
  close()
  input.value?.blur()
  emit('select', option.id)
}

/** With nothing highlighted, Down starts at the first enabled option and Up at the last. */
function move(step: 1 | -1) {
  open.value = true
  const count = props.options.length
  const from = active.value >= 0 ? active.value : step === 1 ? -1 : count
  for (let i = 1; i <= count; i++) {
    const next = (from + step * i + count) % count
    if (!props.options[next]?.disabled) {
      active.value = next
      return
    }
  }
}

function onEnter(event: KeyboardEvent) {
  if (event.isComposing) return
  event.preventDefault()
  if (active.value >= 0) return choose(active.value)
  if (!edited.value || !text.value.trim()) return
  const typed = text.value
  edited.value = false
  close()
  input.value?.blur()
  emit('submit', typed)
}

function onEscape() {
  open.value = false
  active.value = -1
  text.value = props.editValue
  edited.value = false
}

function toggle() {
  if (open.value) return input.value?.blur()
  if (focused.value) open.value = true
  else input.value?.focus()
}

/** Keeps the highlight on the same option when the list changes, or drops it if gone or disabled. */
watch(() => props.options, (options, previous) => {
  const id = previous[active.value]?.id
  active.value = options.findIndex((option) => option.id === id && !option.disabled)
})
</script>

<template>
  <div class="combo" :class="{open}">
    <div class="combo-field">
      <input
          ref="input"
          class="input input-dense combo-input"
          type="text"
          role="combobox"
          autocomplete="off"
          spellcheck="false"
          :aria-label="label"
          :aria-expanded="open"
          :aria-controls="listId"
          :aria-activedescendant="active >= 0 ? optionId(active) : undefined"
          :placeholder="placeholder"
          :disabled="disabled"
          :value="shown"
          @focus="onFocus"
          @blur="onBlur"
          @input="onInput"
          @keydown.down.prevent="move(1)"
          @keydown.up.prevent="move(-1)"
          @keydown.enter="onEnter"
          @keydown.esc.prevent="onEscape"
      />
      <button
          type="button"
          class="combo-toggle"
          tabindex="-1"
          :aria-label="`${label}: choices`"
          :disabled="disabled"
          @mousedown.prevent="toggle"
      >▾</button>
    </div>
    <ul v-show="open" :id="listId" class="combo-list" role="listbox" :aria-label="label">
      <li
          v-for="(option, index) in options"
          :id="optionId(index)"
          :key="option.id"
          class="combo-option"
          :class="{active: index === active, disabled: option.disabled}"
          role="option"
          :aria-selected="option.id === selected"
          :aria-disabled="option.disabled || undefined"
          @mousedown.prevent="choose(index)"
      >
        <span class="combo-label">{{ option.label }}</span>
        <span v-if="option.detail" class="combo-detail">{{ option.detail }}</span>
      </li>
    </ul>
  </div>
</template>

<style scoped>
.combo {
  position: relative;
  flex: 1;
  min-width: 0;
}

.combo-field {
  display: flex;
  align-items: stretch;
}

.combo-input {
  flex: 1;
  min-width: 0;
  border-top-right-radius: 0;
  border-bottom-right-radius: 0;
}

.combo-toggle {
  padding: 0 0.5rem;
  color: var(--text-secondary);
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-left: none;
  border-radius: 0 var(--radius-sm) var(--radius-sm) 0;
  cursor: pointer;
}

.combo-list {
  position: absolute;
  z-index: var(--z-dropdown);
  top: calc(100% + 2px);
  left: 0;
  right: 0;
  max-height: 14rem;
  overflow-y: auto;
  margin: 0;
  padding: 0.25rem 0;
  list-style: none;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-md);
}

.combo-option {
  display: flex;
  justify-content: space-between;
  gap: 0.5rem;
  padding: 0.375rem 0.5rem;
  font-size: var(--fs-sm);
  color: var(--text-primary);
  cursor: pointer;
}

.combo-option.active,
.combo-option:hover {
  background: var(--surface-hover);
}

.combo-option.disabled {
  color: var(--text-muted);
  cursor: default;
}

.combo-option.disabled:hover {
  background: none;
}

.combo-detail {
  color: var(--text-muted);
  white-space: nowrap;
}
</style>
