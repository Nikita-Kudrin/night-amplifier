<script setup lang="ts">
/**
 * A select that also takes typed text: pick an option, or type and press Enter (or leave
 * the field). Closed, it shows `display`; focused, the field holds `editValue` to edit.
 * Typing sends nothing until Enter or blur; Escape closes the list and puts the value to edit
 * back, keeping focus. `selected` (the current option) is `aria-selected`; the keyboard
 * highlight is `aria-activedescendant` alone.
 */
import {computed, nextTick, ref, useTemplateRef} from 'vue'
import {useListbox} from '../../composables/useListbox'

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

const input = useTemplateRef<HTMLInputElement>('input')
const open = ref(false)
const focused = ref(false)
const text = ref('')
const edited = ref(false)

const {listId, pick, handleKey, dropHighlight, fieldAttrs, optionAttrs} = useListbox({
  items: () => props.options,
  open,
  keyOf: (option) => option.id,
  disabled: (option) => option.disabled ?? false,
  choose(option) {
    edited.value = false
    close()
    input.value?.blur()
    emit('select', option.id)
  },
})

const shown = computed(() => (focused.value ? text.value : props.display))

/** Selects after the render, which writes `editValue` into the field. */
async function onFocus() {
  focused.value = true
  open.value = true
  text.value = props.editValue
  edited.value = false
  await nextTick()
  if (focused.value) input.value?.select()
}

function onInput(event: Event) {
  text.value = (event.target as HTMLInputElement).value
  edited.value = true
  dropHighlight()
}

function close() {
  open.value = false
  focused.value = false
}

/** Leaving the field submits what was typed, as Enter would. */
function onBlur() {
  const typed = edited.value ? text.value : ''
  edited.value = false
  close()
  if (typed.trim()) emit('submit', typed)
}

function onKeydown(event: KeyboardEvent) {
  if (handleKey(event)) return
  if (event.key === 'Enter') submitTyped(event)
  if (event.key === 'Escape') {
    event.preventDefault()
    onEscape()
  }
}

function submitTyped(event: KeyboardEvent) {
  event.preventDefault()
  if (!edited.value || !text.value.trim()) return
  const typed = text.value
  edited.value = false
  close()
  input.value?.blur()
  emit('submit', typed)
}

function onEscape() {
  open.value = false
  text.value = props.editValue
  edited.value = false
}

function toggle() {
  if (open.value) return input.value?.blur()
  if (focused.value) open.value = true
  else input.value?.focus()
}
</script>

<template>
  <div class="combo" :class="{open}">
    <div class="combo-field">
      <input
          ref="input"
          class="input input-dense combo-input"
          type="text"
          spellcheck="false"
          v-bind="fieldAttrs"
          :aria-label="label"
          :placeholder="placeholder"
          :disabled="disabled"
          :value="shown"
          @focus="onFocus"
          @blur="onBlur"
          @input="onInput"
          @keydown="onKeydown"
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
    <ul v-show="open" :id="listId" class="dropdown-menu combo-list" role="listbox" :aria-label="label">
      <li
          v-for="(option, index) in options"
          v-bind="optionAttrs(index)"
          :key="option.id"
          class="dropdown-item combo-option"
          :aria-selected="option.id === selected"
          :aria-disabled="option.disabled || undefined"
          @mousedown.prevent="pick(index)"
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
  list-style: none;
}

.combo-option {
  display: flex;
  justify-content: space-between;
  gap: 0.5rem;
  font-size: var(--fs-sm);
}

.combo-detail {
  color: var(--text-muted);
  white-space: nowrap;
}
</style>
