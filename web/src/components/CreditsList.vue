<script setup lang="ts">
/** The Credits cards by category, each with its own licence texts folded under it. */
import {BaseDisclosure} from './ui'
import NoticeTextList from './NoticeTextList.vue'
import type {CreditEntryGroup, NoticeText} from '../composables/api.types'

defineProps<{
  groups: readonly CreditEntryGroup[]
  /** The answer's shared licence texts, which each card picks by index. */
  texts: readonly NoticeText[]
}>()
</script>

<template>
  <div class="credits">
    <section v-for="group in groups" :key="group.title" class="credit-group">
      <h3 class="credit-group-title">{{ group.title }}</h3>
      <ul class="credit-list">
        <li v-for="credit in group.credits" :key="credit.name" class="credit-card">
          <div class="credit-head">
            <a class="credit-name" :href="credit.url" target="_blank" rel="noopener noreferrer">{{ credit.name }}</a>
            <span v-for="licence in credit.licences" :key="licence" class="credit-licence">{{ licence }}</span>
          </div>
          <div class="credit-by">{{ credit.by }}</div>
          <div class="credit-use">{{ credit.used_for }}</div>
          <blockquote v-if="credit.acknowledgement" class="credit-acknowledgement">
            {{ credit.acknowledgement }}
          </blockquote>
          <BaseDisclosure v-if="credit.texts.length" class="credit-licence-fold" title="License" lazy compact>
            <NoticeTextList :indices="credit.texts" :texts="texts"/>
          </BaseDisclosure>
        </li>
      </ul>
    </section>
  </div>
</template>

<style scoped>
.credits {
  display: flex;
  flex-direction: column;
  gap: 1.25rem;
}

.credit-group-title {
  margin: 0 0 0.5rem;
  font-size: var(--fs-lg);
  font-weight: 600;
  color: var(--text-primary);
}

.credit-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.credit-card {
  /* A long URL in an acknowledgement breaks rather than widening the tab. */
  overflow-wrap: anywhere;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  padding: 0.75rem 1rem;
}

.credit-head {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 0.5rem;
}

.credit-name {
  font-weight: 600;
  font-size: var(--fs-lg);
}

.credit-licence {
  font-size: var(--fs-sm);
  color: var(--text-muted);
  background: var(--surface-hover);
  padding: 0.1rem 0.4rem;
  border-radius: var(--radius-md);
}

.credit-by {
  color: var(--text-secondary);
  font-size: var(--fs-base);
  margin-top: 0.25rem;
}

.credit-use {
  color: var(--text-primary);
  font-size: var(--fs-base);
  margin-top: 0.25rem;
}

.credit-acknowledgement {
  margin: 0.5rem 0 0;
  padding-left: 0.75rem;
  border-left: 2px solid var(--border);
  color: var(--text-secondary);
  font-size: var(--fs-sm);
  line-height: 1.5;
}

.credit-licence-fold {
  margin-top: 0.5rem;
}
</style>
