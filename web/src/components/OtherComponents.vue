<script setup lang="ts">
/**
 * What no Credits card names, grouped as the notice groups it ("Rust crates", "Web interface"):
 * each group folded, each component in it with its own folded licence texts. Then the notice's
 * notes about no component in particular (the disclaimer), each folded too.
 */
import {computed} from 'vue'
import {BaseDisclosure} from './ui'
import NoticeTextList from './NoticeTextList.vue'
import LicenseText from './LicenseText.vue'
import type {ComponentGroup, NoticeText} from '../composables/api.types'

const props = defineProps<{
  groups: readonly ComponentGroup[]
  notes: readonly number[]
  /** The answer's shared licence texts, picked by index. */
  texts: readonly NoticeText[]
}>()

const count = computed(() => props.groups.reduce((sum, group) => sum + group.components.length, 0))
</script>

<template>
  <section v-if="count || notes.length" class="other-components">
    <h3 v-if="count" class="other-title">Other open-source components ({{ count }})</h3>

    <BaseDisclosure
        v-for="group in groups"
        :key="group.title"
        class="component-group"
        :title="`${group.title} (${group.components.length})`"
        lazy
    >
      <p v-if="group.intro" class="component-intro">{{ group.intro }}</p>
      <ul class="component-list">
        <li v-for="component in group.components" :key="`${component.name} ${component.version}`">
          <BaseDisclosure
              class="component"
              :title="component.version ? `${component.name} ${component.version}` : component.name"
              lazy
              compact
          >
            <template #extra>
              <span v-for="licence in component.licences" :key="licence" class="pill tone-muted component-licence">
                {{ licence }}
              </span>
            </template>
            <NoticeTextList :indices="component.texts" :texts="texts"/>
          </BaseDisclosure>
        </li>
      </ul>
    </BaseDisclosure>

    <BaseDisclosure v-for="note in notes" :key="note" class="notice-note" :title="texts[note].heading" lazy>
      <LicenseText :text="texts[note].body"/>
    </BaseDisclosure>
  </section>
</template>

<style scoped>
.other-components {
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}

.other-title {
  margin: 0;
  font-size: var(--fs-lg);
  font-weight: 600;
  color: var(--text-primary);
}

.component-intro {
  margin: 0 0 0.5rem;
  color: var(--text-secondary);
  font-size: var(--fs-sm);
  line-height: 1.5;
}

.component-list {
  list-style: none;
  margin: 0;
  padding: 0 0 0 1.25rem;
  display: flex;
  flex-direction: column;
  gap: 0.375rem;
}

.component {
  /* A long scoped npm name breaks rather than widening the tab. */
  overflow-wrap: anywhere;
}

.component-licence {
  font-size: var(--fs-xs);
}
</style>
