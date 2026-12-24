<script setup lang="ts">
/**
 * Settings: one section component per group, each mirroring its keys of `localSettings`
 * and emitting `apply(key, value)`. The panel owns the one save path and error banner, and
 * is the one writer of the groups the server replaces whole (`useGroupWrites`).
 * `ResetSettings` comes last.
 */
import {ref, watch, computed} from 'vue'
import {useError} from '../composables/useError'
import {useApplySettings, useCapabilities, useHasGuideCamera, useSettings} from '../composables/appContext'
import {useGroupWrites} from '../composables/useGroupWrites'
import {isGroupApply, settingsMirror} from '../utils/settings'
import type {SettingApply, SettingKey} from '../utils/settings'
import {STACKING_TYPES} from '../constants'
import {BasePanel, BaseAlert} from './ui'
import AdvancedSettings from './AdvancedSettings.vue'
import CoolerControl from './CoolerControl.vue'
import DaylightBalanceStatus from './DaylightBalanceStatus.vue'
import DewHeaterControl from './DewHeaterControl.vue'
import EyepieceSettings from './EyepieceSettings.vue'
import ImageQualitySettings from './ImageQualitySettings.vue'
import IndiSettings from './IndiSettings.vue'
import type {IndiPatch} from './IndiSettings.vue'
import ProcessingSettings from './ProcessingSettings.vue'
import ReconnectSettings from './ReconnectSettings.vue'
import ResetSettings from './ResetSettings.vue'
import StackingSettings from './StackingSettings.vue'
import StorageSettings from './StorageSettings.vue'
import type {Settings, UpdateSettingsRequest} from '../composables/api.types'

const settings = useSettings()
const applySettings = useApplySettings()
const hasGuideCamera = useHasGuideCamera()
const {
  backgroundSubtraction,
  saturationBoost,
  denoise: denoiseAvailable,
  aiDenoise: aiDenoiseAvailable,
  advancedRejection,
  advancedPlanetary,
} = useCapabilities()

const {error, clearError, withErrorHandling} = useError()

/**
 * Read straight from the server settings rather than the local mirror: the mode is
 * toggled from the capture panel, and the mirror only refreshes on a save from here.
 */
const focusMode = computed(() => settings.value?.focus_mode ?? false)

/** Chosen on the capture panel; the server omits it only before its first answer. */
const stackingType = computed(() => settings.value?.stacking_type ?? STACKING_TYPES.DEEP_SKY)

const localSettings = ref(settingsMirror(null))

async function applySetting(patch: UpdateSettingsRequest) {
  await withErrorHandling(async () => {
    await applySettings(patch)
  })
}

const groups = useGroupWrites(localSettings, applySetting)

watch(
    settings,
    (newSettings) => {
      if (newSettings) localSettings.value = groups.overlay(settingsMirror(newSettings))
    },
    {immediate: true}
)

/** The panel's own copy of one setting, set to the value a section sent with its key. */
function keepLocal<K extends SettingKey>(key: K, value: Settings[K]) {
  localSettings.value[key] = value
}

/** The INDI server's mode, host and port: one save, the panel's copy kept in step. */
function applyIndi(patch: IndiPatch) {
  if (patch.indi_server_mode) keepLocal('indi_server_mode', patch.indi_server_mode)
  if (patch.indi_server_host != null) keepLocal('indi_server_host', patch.indi_server_host)
  if (patch.indi_server_port != null) keepLocal('indi_server_port', patch.indi_server_port)
  return applySetting(patch)
}

/** Persist a setting a section edited, keeping the panel's own copy in step. */
function applyGroup(...args: SettingApply) {
  if (isGroupApply(args)) return groups.write(...args)
  const [key, value] = args
  keepLocal(key, value)
  return applySetting({[key]: value})
}
</script>

<template>
  <BasePanel title="Settings">
    <BaseAlert v-if="error" type="error" @dismiss="clearError">
      {{ error }}
    </BaseAlert>

    <CoolerControl/>
    <DewHeaterControl/>
    <DaylightBalanceStatus/>

    <ImageQualitySettings
        :settings="localSettings"
        :focus-mode="focusMode"
        :denoise-available="denoiseAvailable"
        :ai-denoise-available="aiDenoiseAvailable"
        @apply="applyGroup"
    />

    <ProcessingSettings
        :settings="localSettings"
        :focus-mode="focusMode"
        :planetary="stackingType === STACKING_TYPES.PLANETARY"
        :background-subtraction-available="backgroundSubtraction"
        :saturation-boost-available="saturationBoost"
        @apply="applyGroup"
    />

    <StorageSettings :settings="localSettings" :has-guide-camera="hasGuideCamera" @apply="applyGroup"/>

    <ReconnectSettings :settings="localSettings" @apply="applyGroup"/>

    <IndiSettings :settings="localSettings" :save="applyIndi"/>

    <EyepieceSettings :eyepiece="localSettings.eyepiece" @apply="applyGroup"/>

    <StackingSettings
        v-if="localSettings.stacking"
        :settings="localSettings"
        :planetary="stackingType === STACKING_TYPES.PLANETARY"
        :deep-sky="stackingType === STACKING_TYPES.DEEP_SKY"
        :advanced-rejection-available="advancedRejection"
        :advanced-planetary-available="advancedPlanetary"
        @apply="applyGroup"
    />

    <AdvancedSettings
        :settings="localSettings"
        :focus-mode="focusMode"
        :ai-denoise-available="aiDenoiseAvailable"
        :save="applyGroup"
        :guard="withErrorHandling"
        @apply="applyGroup"
    />

    <ResetSettings :guard="withErrorHandling"/>
  </BasePanel>
</template>
