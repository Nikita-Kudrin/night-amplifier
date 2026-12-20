<script setup lang="ts">
/** One licence text in its own scroll box, as the EULA gate and About show it. */
defineProps<{
  text: string
  id?: string
}>()
</script>

<template>
  <pre :id="id" class="license-text">{{ text }}</pre>
</template>

<style scoped>
.license-text {
  --license-text-height: 250px;
  margin: 0;
  /* The notice is set at 72 columns: room for a line in a Credits card on a desktop. */
  padding: 0.75rem;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  color: var(--text-secondary);
  font-family: var(--font-mono);
  font-size: var(--fs-xs);
  white-space: pre-wrap;
  word-break: break-word;
  max-height: var(--license-text-height);
  overflow-y: auto;
  line-height: 1.6;
}

@media (max-width: 768px) {
  .license-text {
    --license-text-height: 180px;
  }
}
</style>
