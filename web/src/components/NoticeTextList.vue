<script setup lang="ts">
/** A component's licence texts, picked out of the answer's shared `texts` by index, each under its licence's name. */
import LicenseText from './LicenseText.vue'
import type {NoticeText} from '../composables/api.types'

defineProps<{
  indices: readonly number[]
  texts: readonly NoticeText[]
}>()
</script>

<template>
  <div class="notice-texts">
    <section v-for="index in indices" :key="index" class="notice-text">
      <h4 v-if="texts[index].heading" class="notice-text-heading">{{ texts[index].heading }}</h4>
      <LicenseText :text="texts[index].body"/>
    </section>
  </div>
</template>

<style scoped>
.notice-texts {
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}

.notice-text-heading {
  margin: 0 0 0.375rem;
  font-size: var(--fs-sm);
  font-weight: 600;
  color: var(--text-secondary);
}
</style>
