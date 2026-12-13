<script setup lang="ts">
/**
 * Settings: one section component per group, each mirroring its keys of `localSettings`
 * and emitting `apply(key, value)`. The panel owns the one save path and error banner, and
 * is the one writer of the `eyepiece` group (`applyEyepiece`). `ResetSettings` comes last.
 */
import {ref, watch, computed} from 'vue'
import {useError} from '../composables/useError'
import {useApplySettings, useCapabilities, useHasGuideCamera, useSettings} from '../composables/appContext'
import {settingsMirror} from '../utils/settings'
import type {EyepieceFields, SettingApply, SettingKey} from '../utils/settings'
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

/** `eyepiece` fields posted and not yet answered (see `applyEyepiece`). */
let eyepieceInFlight: EyepieceFields = {}
let eyepieceWrites = 0

watch(
    settings,
    (newSettings) => {
      if (!newSettings) return
      const mirror = settingsMirror(newSettings)
      Object.assign(mirror.eyepiece, eyepieceInFlight)
      localSettings.value = mirror
    },
    {immediate: true}
)

async function applySetting(patch: UpdateSettingsRequest) {
  await withErrorHandling(async () => {
    await applySettings(patch)
  })
}

/**
 * The server replaces the `eyepiece` group whole, and two sections edit it (Eyepiece its
 * layout and screen, Processing its tone). Each hands over only the fields it changed, sent
 * over the panel's copy: a section's own stale copy reverted the other's field. Fields still
 * in flight are laid over any answer adopted meanwhile, which an earlier write may predate.
 */
function applyEyepiece(fields: EyepieceFields) {
  const eyepiece = {...localSettings.value.eyepiece, ...fields}
  localSettings.value.eyepiece = eyepiece
  Object.assign(eyepieceInFlight, fields)
  eyepieceWrites++
  return applySetting({eyepiece: {...eyepiece}}).finally(() => {
    if (--eyepieceWrites === 0) eyepieceInFlight = {}
  })
}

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
function applyGroup(...[key, value]: SettingApply) {
  if (key === 'eyepiece') return applyEyepiece(value)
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
        :sensor-correction="localSettings.sensor_correction"
        :denoise="localSettings.denoise"
        :preview-resolution="localSettings.preview_resolution"
        :streaming-resolution="localSettings.streaming_resolution"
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
        :weighting-preset="localSettings.weighting_preset"
        :rejection-method="localSettings.rejection_method"
        :rejection-sigma="localSettings.rejection_sigma"
        :planetary-auto-tracking="localSettings.planetary_auto_tracking"
        :planetary-multi-point-alignment="localSettings.planetary_multi_point_alignment"
        :planetary="stackingType === STACKING_TYPES.PLANETARY"
        :auto-crop="localSettings.auto_crop"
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
