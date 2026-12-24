<script setup lang="ts">
import {computed} from 'vue'
import {useAstapInstall} from '../composables/useAstapInstall'
import InstallStageIndicator from './ui/InstallStageIndicator.vue'
import InstallProgressBar from './ui/InstallProgressBar.vue'
import DatabaseSelector from './ui/DatabaseSelector.vue'
import type {StageRow} from './ui/InstallStageIndicator.vue'
import { BaseModal, BaseSpinner } from './ui'
import type {AstapStatus} from '../composables/api.types'

const emit = defineEmits<{close: []; installed: []}>()

const {
  loading, installing, error, status, databases, selectedDatabases,
  installProgress, stageCompletion,
  canInstall, hasUninstalledDatabases, progressText, overallProgressText, progressPercent,
  loadStatus, startInstall,
} = useAstapInstall({onComplete: handleInstalled})

function handleInstalled(installed: AstapStatus | null) {
  if (installed?.ready) emit('installed')
}

// Overlay-specific computed
const stages = computed(() => {
  const result: StageRow[] = []

  if (!status.value?.binary_installed) {
    result.push({
      label: 'ASTAP CLI',
      completed: stageCompletion.value.cliCompleted,
      active: !stageCompletion.value.cliCompleted,
      showSpinner: !stageCompletion.value.cliCompleted && installProgress.value.component === 'ASTAP CLI',
    })
  }

  for (const dbId of selectedDatabases.value) {
    const dbComponent = `${dbId} Database`
    const isCompleted = stageCompletion.value.completedDatabases.has(dbComponent)
    result.push({
      label: `${dbId} Database`,
      completed: isCompleted,
      active: (status.value?.binary_installed || stageCompletion.value.cliCompleted) && !isCompleted,
      showSpinner: installProgress.value.component === dbComponent,
    })
  }

  return result
})

const installButtonText = computed(() => {
  return status.value?.ready ? 'Download Selected' : 'Install ASTAP'
})
</script>

<template>
  <BaseModal 
    title="Manage Star Databases"
    max-width="480px"
    :persistent="installing"
    :show-close-button="!installing"
    @close="emit('close')"
  >
    <template #default>
      <!-- Loading state -->
      <div v-if="loading" class="loading-state">
        <BaseSpinner size="md" />
        <p>Checking installation status...</p>
      </div>

      <!-- Error state -->
      <div v-else-if="error && !installing" class="error-state">
        <div class="error-icon">!</div>
        <p class="error-message">{{ error }}</p>
        <button class="btn btn-primary" @click="loadStatus">Retry</button>
      </div>

      <!-- Installation in progress -->
      <div v-else-if="installing" class="installing-state">
        <InstallStageIndicator :stages="stages"/>

        <InstallProgressBar
            :progress-text="progressText"
            :progress-percent="progressPercent"
            :overall-progress-text="overallProgressText"
            hint="This may take several minutes depending on your connection."
        />
      </div>

      <!-- Ready to install / manage databases -->
      <div v-else>
        <p class="dialog-intro">
          Download additional star databases to support different fields of view.
        </p>

        <div v-if="hasUninstalledDatabases" class="database-section">
          <h3 class="eyebrow">Select Star Databases</h3>
          <DatabaseSelector
              v-model="selectedDatabases"
              :databases="databases"
              hint="Choose based on your telescope's field of view. You can install multiple databases."
          />
        </div>
        <div v-else class="all-installed-message">
          All available databases are installed.
        </div>
      </div>
    </template>

    <template v-if="!loading && !installing && !error" #footer>
      <button class="btn btn-ghost" @click="emit('close')">
        {{ status?.ready ? 'Close' : 'Cancel' }}
      </button>
      <button
          v-if="hasUninstalledDatabases"
          class="btn btn-primary"
          :disabled="!canInstall"
          @click="startInstall"
      >
        {{ installButtonText }}
      </button>
    </template>
  </BaseModal>
</template>

<style scoped>
/* Over the global .loading-state / .error-state layout */
.installing-state {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  min-height: 200px;
  text-align: center;
  gap: 1rem;
}

.error-icon {
  width: 48px;
  height: 48px;
  border-radius: 50%;
  background: var(--error);
  color: var(--on-primary);
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 1.5rem;
  font-weight: bold;
}

.error-message {
  margin: 0;
}

.database-section {
  margin-bottom: 1.25rem;
}

.database-section .eyebrow {
  margin-bottom: 0.75rem;
}

.all-installed-message {
  color: var(--success);
  font-size: var(--fs-base);
  text-align: center;
  padding: 1.5rem 0;
}
</style>
