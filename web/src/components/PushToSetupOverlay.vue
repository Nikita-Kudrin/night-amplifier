<script setup lang="ts">
import {ref, computed} from 'vue'
import AstapInstaller from './AstapInstaller.vue'
import CatalogInstaller from './CatalogInstaller.vue'
import { BaseModal } from './ui'

const emit = defineEmits<{close: []; installed: []}>()

// State
const installingAstap = ref(false)
const installingCatalog = ref(false)
const astapReady = ref(false)
const catalogReady = ref(false)

// Computed
const isFullySetup = computed(() => astapReady.value && catalogReady.value)
const anyInstalling = computed(() => installingAstap.value || installingCatalog.value)

// Methods
function onAstapInstalled() {
  astapReady.value = true
  checkAllInstalled()
}

function onCatalogInstalled() {
  catalogReady.value = true
  checkAllInstalled()
}

function checkAllInstalled() {
  if (astapReady.value && catalogReady.value) {
    emit('installed')
    // Don't auto-close immediately to let user see success state
  }
}
</script>

<template>
  <BaseModal
    title="GoTo / Push-To Setup"
    max-width="480px"
    :persistent="anyInstalling"
    :show-close-button="!anyInstalling"
    @close="emit('close')"
  >
    <template #default>
      <p class="dialog-intro">
        GoTo and Push-To need the ASTAP plate solver and the target catalogs.
      </p>

      <!-- Section 1: ASTAP Plate Solver -->
      <AstapInstaller
          @installed="onAstapInstalled"
          @state-change="installingAstap = $event"
      />

      <!-- Section 2: Objects Catalog -->
      <CatalogInstaller
          @installed="onCatalogInstalled"
          @state-change="installingCatalog = $event"
      />
    </template>

    <template v-if="!anyInstalling" #footer>
      <button class="btn btn-ghost" @click="emit('close')">
        {{ isFullySetup ? 'Done' : 'Cancel' }}
      </button>
    </template>
  </BaseModal>
</template>
