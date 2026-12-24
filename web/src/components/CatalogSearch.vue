<script setup lang="ts">
/**
 * Push-To's object search: the query field, its result list, and Cancel while a solve or a
 * GoTo runs. Emits `select(designation)` for a picked object, which with a telescope
 * connected sends it there, and `cancel` for both.
 *
 * A pick puts the object's name in the field without searching for it again; see
 * `useCatalogSearch` for why that is decided by value rather than by a flag.
 */
import {useTemplateRef} from 'vue'
import {useCatalogSearch, getCatalogClass, messierLabel} from '../composables/useCatalogSearch'
import {useClickOutside} from '../composables/useClickOutside'
import {useListbox} from '../composables/useListbox'
import {BaseSpinner} from './ui'
import type {CatalogEntry} from '../composables/api.types'

withDefaults(defineProps<{
  /** A solve or a GoTo is running: the field is locked and Cancel is offered. */
  busy?: boolean
}>(), {
  busy: false,
})

const emit = defineEmits<{select: [designation: string]; cancel: []}>()

const {searchQuery, searchResults, searching, showResults, setQueryWithoutSearch, hideResults, revealResults} =
    useCatalogSearch()

function select(entry: CatalogEntry) {
  setQueryWithoutSearch(entry.name || entry.designation)
  emit('select', entry.designation)
}

const {listId, active, pick, handleKey, fieldAttrs, optionAttrs} = useListbox({
  items: () => searchResults.value,
  open: showResults,
  keyOf: (entry) => entry.designation,
  choose: select,
})

const containerRef = useTemplateRef<HTMLElement>('container')
useClickOutside([containerRef], hideResults)
</script>

<template>
  <div ref="container" class="search-container">
    <input
        v-model="searchQuery"
        type="text"
        placeholder="Search Messier, NGC, Stars..."
        class="input search-input"
        aria-label="Search the catalog"
        v-bind="fieldAttrs"
        :disabled="busy"
        @focus="revealResults"
        @keydown="handleKey"
        @keydown.esc="hideResults"
    />
    <div v-if="searching || busy" class="search-spinner-wrapper">
      <BaseSpinner size="sm" />
    </div>
    <button
        v-if="busy"
        class="btn-cancel-solve"
        title="Cancel: stop solving, and the telescope if it is moving"
        @click="emit('cancel')"
    >
      Cancel
    </button>

    <div
        v-if="showResults && searchResults.length > 0"
        :id="listId"
        class="dropdown-menu search-results"
        role="listbox"
        aria-label="Search results"
    >
      <div
          v-for="(entry, index) in searchResults"
          v-bind="optionAttrs(index)"
          :key="entry.designation"
          class="dropdown-item search-result-item"
          :aria-selected="index === active"
          @click="pick(index)"
      >
        <div class="result-main">
          <span v-if="messierLabel(entry)" class="pill catalog-badge badge-messier category-blue">
            {{ messierLabel(entry) }}
          </span>
          <span :class="['pill catalog-badge', getCatalogClass(entry.catalog_type)]">
            {{ entry.designation }}
          </span>
          <span class="result-name">{{ entry.name }}</span>
        </div>
        <div v-if="entry.matched_name" class="result-matched">Matched: {{ entry.matched_name }}</div>
        <div class="result-details">
          <span class="result-type">{{ entry.object_type }}</span>
          <span class="result-constellation">{{ entry.constellation }}</span>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.search-container {
  position: relative;
}

.search-input {
  padding: 0.5rem;
  font-size: var(--fs-md);
  border-radius: var(--radius-md);
}

.search-spinner-wrapper {
  position: absolute;
  right: 0.5rem;
  top: 50%;
  transform: translateY(-50%);
  display: flex;
  align-items: center;
}

.result-main {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  margin-bottom: 0.125rem;
}

.catalog-badge {
  font-size: var(--fs-2xs);
  font-weight: 600;
}

.result-name {
  font-size: var(--fs-sm);
  color: var(--text-primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.result-matched {
  font-size: var(--fs-2xs);
  color: var(--text-secondary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  margin-bottom: 0.125rem;
}

.result-details {
  display: flex;
  gap: 0.5rem;
  font-size: var(--fs-2xs);
  color: var(--text-muted);
}

.btn-cancel-solve {
  position: absolute;
  right: 2rem;
  top: 50%;
  transform: translateY(-50%);
  background: var(--surface);
  border: 1px solid var(--border);
  color: var(--text-muted);
  font-size: var(--fs-2xs);
  padding: 0.2rem 0.5rem;
  border-radius: var(--radius-sm);
  cursor: pointer;
  z-index: var(--z-raised);
}

.btn-cancel-solve:hover {
  background: var(--surface-hover);
  color: var(--error);
  border-color: var(--error);
}
</style>
