<script setup lang="ts">
/**
 * Settings → Reset: every value on this tab back at its default, once confirmed. The server
 * decides the defaults (`POST /api/settings/reset`), since a Pro build's differ from the
 * generated ones; the answer is adopted like any write, so every section follows it.
 */
import {ref} from 'vue'
import {useResetSettings} from '../composables/appContext'
import {runDirectly} from '../composables/useError'
import type {ErrorHandler} from '../composables/useError'
import {BaseModal} from './ui'

const props = withDefaults(defineProps<{
  /** Runs the reset, reporting a failure to the panel. */
  guard?: ErrorHandler
}>(), {
  guard: runDirectly,
})

const resetSettings = useResetSettings()

const confirming = ref(false)
const resetting = ref(false)

async function confirmReset() {
  confirming.value = false
  resetting.value = true
  try {
    await props.guard(resetSettings)
  } finally {
    resetting.value = false
  }
}
</script>

<template>
  <div class="settings-section">
    <h3 class="section-title">Reset</h3>

    <div class="control-group">
      <button
          class="btn btn-sm btn-danger"
          data-test="reset-settings"
          :disabled="resetting"
          @click="confirming = true"
      >
        Reset settings
      </button>
    </div>

    <Teleport to="body">
      <BaseModal
          v-if="confirming"
          title="Reset settings?"
          max-width="420px"
          @close="confirming = false"
      >
        <p class="confirm-text">
          Every setting on this tab goes back to its default. Your simulated cameras, cooler,
          dew heater and binning, equipment, and the capture controls are kept.
        </p>
        <template #footer>
          <button class="btn btn-sm btn-secondary" data-test="reset-cancel" @click="confirming = false">
            Cancel
          </button>
          <button class="btn btn-sm btn-danger" data-test="reset-confirm" @click="confirmReset">
            Reset
          </button>
        </template>
      </BaseModal>
    </Teleport>
  </div>
</template>

<style scoped>
.confirm-text {
  margin: 0;
  line-height: 1.5;
}
</style>
