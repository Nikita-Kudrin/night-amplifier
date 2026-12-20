<script setup lang="ts">
/** The EULA gate's texts: the core licence and, when there is one, the third-party notices, never folded. */
import LicenseText from './LicenseText.vue'

withDefaults(defineProps<{
  core: string
  thirdParty?: string
  coreTitle?: string
  /** Prefixes the two texts' ids (`<prefix>-core-license`, `<prefix>-third-party`). */
  idPrefix?: string
}>(), {
  thirdParty: '',
  coreTitle: 'NightAmplifier License',
  idPrefix: 'license',
})
</script>

<template>
  <div class="licenses-container">
    <div class="license-block">
      <h3 class="license-heading">{{ coreTitle }}</h3>
      <LicenseText :id="`${idPrefix}-core-license`" :text="core"/>
    </div>

    <div v-if="thirdParty" class="license-block">
      <h3 class="license-heading">Third-Party Software</h3>
      <LicenseText :id="`${idPrefix}-third-party`" :text="thirdParty"/>
    </div>
  </div>
</template>

<style scoped>
.licenses-container {
  display: flex;
  flex-direction: column;
  gap: 1rem;
}

.license-heading {
  margin: 0 0 0.5rem;
  font-size: var(--fs-lg);
  font-weight: 600;
  color: var(--text-primary);
}
</style>
