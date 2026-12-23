<script setup lang="ts">
/**
 * Settings → "INDI server": one box chooses Automatic, Off, a server Detect found, or a
 * typed `host:port`. Mode, host and port go out in one save (`save`), so the server never
 * holds a manual mode with the old port, and a typed server is sent as `manual` explicitly.
 */
import {computed, ref, watch} from 'vue'
import {BaseComboBox, BaseInfoIcon} from './ui'
import type {ComboOption} from './ui/BaseComboBox.vue'
import {detectIndiServers, testIndiServer} from '../composables/api'
import {useCapabilities, useEventStreamContext} from '../composables/appContext'
import {HELP_TEXTS} from '../constants'
import {formatHostPort, parseHostPort} from '../utils/hostPort'
import type {
  DetectedIndiServer,
  IndiProbeOutcome,
  Settings,
  UpdateSettingsRequest,
} from '../composables/api.types'

export type IndiPatch = Pick<UpdateSettingsRequest, 'indi_server_mode' | 'indi_server_host' | 'indi_server_port'>

const props = defineProps<{
  /** The panel's settings mirror (`settingsMirror`). */
  settings: Settings
  /** Saves mode, host and port together. */
  save: (patch: IndiPatch) => Promise<unknown>
}>()

const HELP = HELP_TEXTS
const AUTO = 'auto'
const OFF = 'off'
const SERVER = 'server:'

const stream = useEventStreamContext()
const {gotoMount} = useCapabilities()
const detection = computed(() => stream?.indiDetection.value ?? {state: 'idle' as const})

const mode = computed(() => props.settings.indi_server_mode)
const server = computed(() => formatHostPort(props.settings.indi_server_host, props.settings.indi_server_port))

const display = computed(() => {
  if (mode.value === 'off') return 'Off'
  if (mode.value === 'manual') return server.value
  const status = detection.value
  switch (status.state) {
    case 'running': return 'Automatic — searching…'
    case 'found': return `Automatic — ${formatHostPort(status.host, status.port)}`
    case 'not_found': return 'Automatic — none found'
    default: return 'Automatic'
  }
})

const detected = ref<DetectedIndiServer[]>([])
const detecting = ref(false)
const detectNote = ref<string | null>(null)
const scanNetwork = ref(false)
const testing = ref(false)
const testNote = ref<string | null>(null)
const inputError = ref<string | null>(null)

function devices(outcome: Extract<IndiProbeOutcome, {kind: 'verified'}>): string {
  const {cameras} = outcome
  // Community cannot use one, so it is not told of any.
  const telescopes = gotoMount.value ? outcome.telescopes : 0
  const named = [
    cameras === 1 ? '1 camera' : cameras > 1 ? `${cameras} cameras` : null,
    telescopes === 1 ? '1 telescope' : telescopes > 1 ? `${telescopes} telescopes` : null,
  ].filter((text) => text !== null)
  return named.length ? named.join(', ') : gotoMount.value ? 'no camera or telescope' : 'no camera'
}

function describe(outcome: IndiProbeOutcome): string {
  switch (outcome.kind) {
    case 'verified': return devices(outcome)
    case 'unverified': return 'no driver running'
    case 'not_indi': return 'not an INDI server'
    case 'unreachable': return 'unreachable'
  }
}

const options = computed<ComboOption[]>(() => [
  {id: AUTO, label: 'Automatic (detect at startup)'},
  {id: OFF, label: 'Off'},
  ...detected.value.map((found, index) => ({
    id: `${SERVER}${index}`,
    label: formatHostPort(found.host, found.port),
    detail: describe(found.outcome),
    disabled: found.outcome.kind !== 'verified',
  })),
])

const selected = computed(() => {
  if (mode.value !== 'manual') return mode.value === 'off' ? OFF : AUTO
  const {indi_server_host: host, indi_server_port: port} = props.settings
  const index = detected.value.findIndex((found) => found.host === host && found.port === port)
  return index < 0 ? undefined : `${SERVER}${index}`
})

/** Bumped whenever the server changes: a Test answer from an older run is dropped, not shown under the new one. */
let testRun = 0

function forgetTest() {
  testRun++
  testing.value = false
  testNote.value = null
}

watch([mode, server], forgetTest)

function choose(id: string) {
  inputError.value = null
  forgetTest()
  if (id === AUTO || id === OFF) return props.save({indi_server_mode: id})
  const found = detected.value[Number(id.slice(SERVER.length))]
  if (!found) return
  return props.save({indi_server_mode: 'manual', indi_server_host: found.host, indi_server_port: found.port})
}

function typed(text: string) {
  forgetTest()
  const parsed = parseHostPort(text)
  if ('error' in parsed) {
    inputError.value = parsed.error
    return
  }
  inputError.value = null
  return props.save({indi_server_mode: 'manual', indi_server_host: parsed.host, indi_server_port: parsed.port})
}

function failure(e: unknown): string {
  return e instanceof Error ? e.message : String(e)
}

async function detect() {
  detecting.value = true
  detectNote.value = null
  try {
    const result = await detectIndiServers({scanNetwork: scanNetwork.value})
    detected.value = result.servers
    const usable = result.servers.filter((s) => s.outcome.kind === 'verified').length
    detectNote.value = usable === 0
        ? 'No INDI server found'
        : `Found ${usable === 1 ? '1 server' : `${usable} servers`}: choose one in the list`
    if (result.timed_out) detectNote.value += ' (stopped at the time limit; some may be missing)'
  } catch (e) {
    detectNote.value = `Detect failed: ${failure(e)}`
  } finally {
    detecting.value = false
  }
}

function proved(outcome: IndiProbeOutcome): string {
  switch (outcome.kind) {
    case 'verified': return `INDI server: ${outcome.devices.join(', ')} (${devices(outcome)})`
    case 'unverified': return 'The port is open, but no INDI driver answered'
    case 'not_indi': return 'Something other than INDI answered'
    case 'unreachable': return 'Could not reach the server'
  }
}

async function test() {
  const run = ++testRun
  testing.value = true
  testNote.value = null
  let note: string
  try {
    const probe = await testIndiServer(props.settings.indi_server_host, props.settings.indi_server_port)
    note = proved(probe.outcome)
  } catch (e) {
    note = `Test failed: ${failure(e)}`
  }
  if (run !== testRun) return
  testNote.value = note
  testing.value = false
}
</script>

<template>
  <div class="settings-section">
    <h3 class="section-title">INDI server</h3>

    <div class="control-group">
      <div class="control-label">
        <span>Server <BaseInfoIcon :message="HELP.indi_server"/></span>
      </div>
      <div class="indi-row">
        <BaseComboBox
            label="INDI server"
            :display="display"
            :edit-value="mode === 'manual' ? server : ''"
            :options="options"
            :selected="selected"
            placeholder="Type host or host:port…"
            @select="choose"
            @submit="typed"
        />
        <button class="btn btn-sm" type="button" :disabled="detecting" @click="detect">
          {{ detecting ? 'Detecting…' : 'Detect' }}
        </button>
        <button class="btn btn-sm" type="button" :disabled="mode !== 'manual' || testing" @click="test">
          {{ testing ? 'Testing…' : 'Test' }}
        </button>
      </div>
      <p v-if="inputError" class="indi-note indi-error" role="alert">{{ inputError }}</p>
      <div role="status">
        <p v-if="testNote" class="indi-note indi-test">{{ testNote }}</p>
        <p v-if="detectNote" class="indi-note indi-detect">{{ detectNote }}</p>
      </div>
      <label class="indi-scan">
        <input v-model="scanNetwork" type="checkbox"/>
        Scan local network
        <BaseInfoIcon :message="HELP.indi_scan_network"/>
      </label>
    </div>
  </div>
</template>

<style scoped>
.indi-row {
  display: flex;
  gap: 0.375rem;
  align-items: stretch;
}

.indi-note {
  margin: 0.25rem 0 0;
  font-size: var(--fs-xs);
  color: var(--text-secondary);
}

.indi-error {
  color: var(--error);
}

.indi-scan {
  display: flex;
  align-items: center;
  gap: 0.375rem;
  margin-top: 0.375rem;
  font-size: var(--fs-sm);
  color: var(--text-secondary);
}
</style>
