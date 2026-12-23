<script setup lang="ts">
/**
 * The telescope mount: connect one, and from then on choosing a target sends it there. What
 * it is doing is the server's to say (`mount_status`); this only asks.
 */
import {computed, ref} from 'vue'
import {useError} from '../composables/useError'
import {
  connectTelescope,
  disconnectTelescope,
  listTelescopes,
  setTelescopeSite,
  stopTelescope,
  unparkTelescope,
} from '../composables/api'
import type {MountDevice, MountPort} from '../composables/api.types'
import {useApplySettings, useEventStreamContext, useSettings} from '../composables/appContext'
import {HELP_TEXTS, MIN_ALTITUDE_LIMITS} from '../constants'
import {parseHostPort} from '../utils/hostPort'
import {BaseAlert, BaseInfoIcon, BaseSpinner, BaseToggle} from './ui'

const eventStream = useEventStreamContext()
if (!eventStream) throw new Error('TelescopeSection needs the provided event stream')
const {mount} = eventStream
const settings = useSettings()
const applySettings = useApplySettings()
const {error, clearError, setError, withErrorHandling} = useError()

const busy = ref(false)
/** Offered when the server has several; one is connected without asking. */
const choices = ref<MountDevice[]>([])

const connected = computed(() => mount.value.link === 'connected')
const linkText = computed(() => {
  switch (mount.value.link) {
    case 'connecting': return 'Connecting…'
    case 'reconnecting': return 'Connection lost, trying again…'
    case 'connected': return mount.value.parked ? 'Parked' : 'Connected'
    case 'disconnected': return ''
  }
})

async function whileBusy(operation: () => Promise<unknown>) {
  busy.value = true
  await withErrorHandling(operation)
  busy.value = false
}

/** The telescope a failed connect was for: how to reach it is asked then, and only then. */
const unreached = ref<string | null>(null)
const portKind = ref<MountPort['kind']>('serial')
const serialPath = ref('/dev/ttyUSB0')
const address = ref('')

async function connect(device: string, port?: MountPort) {
  choices.value = []
  unreached.value = device
  await connectTelescope(device, port)
  unreached.value = null
}

function find() {
  return whileBusy(async () => {
    const telescopes = await listTelescopes()
    const [only] = telescopes
    if (!only) {
      setError('The INDI server runs no telescope driver. Start your mount\'s driver first.')
    } else if (telescopes.length > 1) {
      choices.value = telescopes
    } else {
      await connect(only.name)
    }
  })
}

const choose = (device: string) => whileBusy(() => connect(device))

function tryPort() {
  const device = unreached.value
  if (!device) return undefined
  if (portKind.value === 'serial') {
    return whileBusy(() => connect(device, {kind: 'serial', path: serialPath.value.trim()}))
  }
  const parsed = parseHostPort(address.value)
  if ('error' in parsed) return setError(parsed.error)
  return whileBusy(() => connect(device, {kind: 'network', host: parsed.host, port: parsed.port}))
}

const latitude = ref<number | ''>('')
const longitude = ref<number | ''>('')
const placed = computed(() => latitude.value !== '' && longitude.value !== '')

function saveSite() {
  if (latitude.value === '' || longitude.value === '') return undefined
  const [north, east] = [latitude.value, longitude.value]
  return whileBusy(() => setTelescopeSite(north, east))
}

const sync = computed(() => settings.value?.mount.sync ?? true)
const minAltitude = computed(() => settings.value?.mount.min_altitude_deg ?? MIN_ALTITUDE_LIMITS.default)

function saveSync(on: boolean) {
  return withErrorHandling(() => applySettings({mount_sync: on}))
}

function saveMinAltitude(event: Event) {
  const input = event.target as HTMLInputElement
  const value = input.valueAsNumber
  if (Number.isNaN(value)) {
    input.value = String(minAltitude.value)
    return undefined
  }
  return withErrorHandling(() => applySettings({mount_min_altitude_deg: value}))
}
</script>

<template>
  <div class="telescope-section" data-test="telescope">
    <div class="telescope-header">
      <h3 class="eyebrow">Telescope <BaseInfoIcon :message="HELP_TEXTS.telescope_mount"/></h3>
      <span v-if="linkText" class="link-state">{{ linkText }}</span>
    </div>

    <BaseAlert v-if="error" type="error" @dismiss="clearError">{{ error }}</BaseAlert>

    <template v-if="mount.link === 'disconnected'">
      <button v-if="!choices.length" class="btn btn-sm connect-telescope" :disabled="busy" @click="find">
        <BaseSpinner v-if="busy" size="xs"/>
        {{ busy ? 'Connecting…' : 'Connect telescope' }}
      </button>
      <ul v-else class="telescope-list">
        <li v-for="telescope in choices" :key="telescope.name" class="telescope-row">
          <span class="telescope-name">{{ telescope.name }}</span>
          <button class="btn btn-sm" :disabled="busy" @click="choose(telescope.name)">Connect</button>
        </li>
      </ul>

      <form v-if="unreached && !busy" class="telescope-port" @submit.prevent="tryPort">
        <p class="telescope-note">
          How is {{ unreached }} connected? <BaseInfoIcon :message="HELP_TEXTS.telescope_port"/>
        </p>
        <div class="telescope-row">
          <select v-model="portKind" class="input input-dense port-kind" aria-label="Connection">
            <option value="serial">USB</option>
            <option value="network">Network</option>
          </select>
          <input
              v-if="portKind === 'serial'" v-model="serialPath" class="input input-dense" type="text"
              aria-label="USB port"
          />
          <input
              v-else v-model="address" class="input input-dense" type="text" placeholder="192.168.4.1:4030"
              aria-label="Address and port"
          />
          <button class="btn btn-sm" type="submit">Try again</button>
        </div>
      </form>
    </template>

    <template v-else>
      <div class="telescope-row">
        <span class="telescope-name">{{ mount.device }}</span>
        <button v-if="connected && mount.parked" class="btn btn-sm unpark" :disabled="busy" @click="whileBusy(unparkTelescope)">
          Unpark
        </button>
        <!-- It may have been on its way when the link went: the server sends this once it is back. -->
        <button v-if="mount.link === 'reconnecting'" class="btn btn-sm stop" :disabled="busy" @click="whileBusy(stopTelescope)">
          Stop
        </button>
        <button class="btn btn-sm btn-danger" :disabled="busy" @click="whileBusy(disconnectTelescope)">Disconnect</button>
      </div>

      <p v-if="connected && !mount.can_slew" class="telescope-note">
        It reports where it points but cannot move itself: follow the arrow.
      </p>
      <p v-if="mount.notice" class="telescope-note telescope-notice" role="status">{{ mount.notice }}</p>

      <form v-if="connected && mount.needs_site" class="telescope-site" @submit.prevent="saveSite">
        <div class="telescope-row">
          <input
              v-model.number="latitude" class="input input-dense" type="number" step="any" min="-90" max="90"
              placeholder="Latitude" aria-label="Latitude, degrees north"
          />
          <input
              v-model.number="longitude" class="input input-dense" type="number" step="any" min="-180" max="180"
              placeholder="Longitude" aria-label="Longitude, degrees east"
          />
          <button class="btn btn-sm" type="submit" :disabled="busy || !placed">Set</button>
          <BaseInfoIcon :message="HELP_TEXTS.telescope_site"/>
        </div>
      </form>

      <template v-if="connected && mount.can_slew">
        <div class="telescope-row">
          <span class="telescope-option">Correct the mount's alignment <BaseInfoIcon :message="HELP_TEXTS.telescope_sync"/></span>
          <BaseToggle :model-value="sync" size="small" @update:model-value="saveSync"/>
        </div>
        <label class="telescope-row">
          <span class="telescope-option">Lowest target <BaseInfoIcon :message="HELP_TEXTS.telescope_min_altitude"/></span>
          <span class="min-altitude">
            <input
                class="input input-dense" type="number" :min="MIN_ALTITUDE_LIMITS.min" :max="MIN_ALTITUDE_LIMITS.max"
                :step="MIN_ALTITUDE_LIMITS.step"
                :value="minAltitude" @change="saveMinAltitude"
            />
            <span class="input-unit">°</span>
          </span>
        </label>
      </template>
    </template>
  </div>
</template>

<style scoped>
.telescope-section {
  display: flex;
  flex-direction: column;
  gap: 0.375rem;
}

.telescope-header,
.telescope-row {
  display: flex;
  align-items: center;
  gap: 0.375rem;
}

.telescope-header .eyebrow {
  flex: 1;
  margin-bottom: 0;
}

.link-state,
.telescope-note {
  font-size: var(--fs-xs);
  color: var(--text-secondary);
}

.telescope-note,
.telescope-list {
  margin: 0;
}

.telescope-notice {
  color: var(--warning);
}

.telescope-list {
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
  padding: 0;
  list-style: none;
}

.telescope-name,
.telescope-option {
  flex: 1;
  min-width: 0;
  font-size: var(--fs-sm);
}

.telescope-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.telescope-port,
.telescope-site {
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
}

.telescope-row .input {
  flex: 1;
  min-width: 0;
}

.telescope-row .port-kind {
  flex: 0 0 auto;
  width: auto;
}

.telescope-row .min-altitude {
  display: flex;
  align-items: center;
  gap: 0.25rem;
  flex: 0 0 5rem;
}

.input-unit {
  font-size: var(--fs-sm);
  color: var(--text-secondary);
}
</style>
