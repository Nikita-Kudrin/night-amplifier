<script setup lang="ts">
withDefaults(defineProps<{
  type?: 'error' | 'warning' | 'info' | 'success'
  dismissible?: boolean
  /** Dialog size: roomier, with a rule in its own colour. */
  bordered?: boolean
}>(), {
  type: 'error',
  dismissible: true,
  bordered: false,
})

const emit = defineEmits<{dismiss: []}>()
</script>

<template>
  <div class="alert" :class="[`alert-${type}`, `tone-${type === 'info' ? 'primary' : type}`, {bordered}]">
    <slot/>
    <button v-if="dismissible" class="btn-close" @click="emit('dismiss')">&times;</button>
  </div>
</template>

<style scoped>
/* Uses global .btn-close from main.css */

.alert {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0.375rem 0.5rem;
  border-radius: var(--radius-sm);
  margin-bottom: 0.375rem;
  font-size: var(--fs-sm);
  gap: 0.5rem;
  color: var(--tone-fg);
  background: var(--tone-bg);
}

.alert.bordered {
  padding: 0.75rem 1rem;
  margin-bottom: 0;
  border: 1px solid var(--tone-border);
  border-radius: var(--radius-md);
  font-size: var(--fs-base);
}
</style>
