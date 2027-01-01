import {computed, readonly, ref} from 'vue'
import {listCameras} from './api'
import {findCamera} from './appContext'
import {onEvents, resyncOn} from './useEventStream'
import {CAMERA_PHASES} from '../constants'
import {CAMERA_ROLE_VALUES} from './api.types'
import type {Camera, CameraPhase, CameraRole} from './api.types'
import type {CameraPhaseEntry, CameraStatusUpdatedEvent} from './api.events'
import type {EventHandlers} from './events/handlers'
import type {EventStream} from './useEventStream'

/** A cooled camera's latest status sample, as `camera_status_updated` reports it. */
export type CameraStatus = Pick<CameraStatusUpdatedEvent, 'temperature_c' | 'cooler_on' | 'dew_heater_on'> & {
    cooler_power: number | null
    target_temp_c: number | null
}

/**
 * A connected camera, by role and name: the role tells two bodies of one model apart,
 * which the name cannot, and status, phase and warm-up are held per body.
 */
export type CameraKey = `${CameraRole}:${string}`

export const cameraKey = (role: CameraRole, name: string): CameraKey => `${role}:${name}`

/** A listed camera's key, or null while it is not connected and so has no role. */
export function keyOf(camera: {readonly name: string; readonly role?: CameraRole | null} | null | undefined): CameraKey | null {
    return camera?.role ? cameraKey(camera.role, camera.name) : null
}

/** By camera: a camera the map does not hold is not connected, or has said nothing yet. */
export type ByCamera<T> = Partial<Record<CameraKey, T>>

function withoutKey<T>(map: ByCamera<T>, key: CameraKey): ByCamera<T> {
    if (!(key in map)) return map
    const next = {...map}
    delete next[key]
    return next
}

/**
 * The camera list, the selection, and each camera's live status and lifecycle phase.
 * `loading` says whether the first load is still running, which fetches the list itself.
 */
export function createCameraStore({loading = () => false}: {loading?: () => boolean} = {}) {
    const cameras = ref<Camera[]>([])
    let listed = false
    const selectedCameraId = ref<string | null>(null)
    // Latest live camera status, per camera (cooled cameras)
    const cameraStatus = ref<ByCamera<CameraStatus>>({})
    // Camera lifecycle phase, per camera: 'idle' | 'precooling' | 'capturing' |
    // 'guiding' | 'warming_up' | 'recovering'. Seeded from the camera list and the server's
    // `camera_phases` snapshot, then kept current by `camera_phase_changed` events: built from
    // events alone, a page opened mid-session — or a phone waking up — had no phases and
    // offered "Start guide" for a loop that was running (2026-09-20).
    const cameraPhase = ref<ByCamera<CameraPhase>>({})
    // When a warm-up is cut short at the latest (ms since epoch), per camera.
    const warmupEndsAt = ref<ByCamera<number>>({})
    // When each camera's phase last came from an event, so a camera-list response that left
    // the server before that event cannot overwrite it.
    const phaseEventAt = new Map<CameraKey, number>()

    const selectedCamera = computed(() => findCamera(cameras.value, selectedCameraId.value))
    const mainCamera = computed(() => cameras.value.find((c) => c.connected && c.role === 'main') || null)
    const guideCamera = computed(() => cameras.value.find((c) => c.connected && c.role === 'guide') || null)
    const hasGuideCamera = computed(() => guideCamera.value !== null)
    /**
     * Which camera the settings panel is editing. The selection means "the camera being
     * configured", not "the capture target" — a capture always runs on the imaging camera,
     * which the backend resolves for itself.
     */
    const selectedCameraRole = computed<CameraRole>(() => selectedCamera.value?.role || 'main')

    /**
     * `discover: false` reads what the server's last enumeration found instead of
     * enumerating the USB bus again.
     */
    async function refreshCameras({discover = true}: {discover?: boolean} = {}): Promise<Camera[]> {
        try {
            const requestedAt = Date.now()
            cameras.value = await listCameras({discover})
            listed = true
            seedCameraPhases(cameras.value, requestedAt)
            // Drop a selection whose camera has gone, so the settings panel never edits a
            // camera that is no longer there.
            if (selectedCameraId.value && !cameras.value.some((c) => c.id === selectedCameraId.value && c.connected)) {
                selectedCameraId.value = null
            }
            // Auto-select the imaging camera when nothing is selected; a guide camera is a
            // deliberate choice, never the default one.
            if (!selectedCameraId.value) {
                const preferred =
                    cameras.value.find((c) => c.connected && c.role === 'main') ||
                    cameras.value.find((c) => c.connected)
                if (preferred) {
                    selectedCameraId.value = preferred.id
                }
            }
            return cameras.value
        } catch (e) {
            console.error('Failed to load cameras:', e)
            throw e
        }
    }

    function updateCameraStatus(role: CameraRole, name: string, status: CameraStatus) {
        cameraStatus.value = {...cameraStatus.value, [cameraKey(role, name)]: status}
    }

    /**
     * A camera's phase from a `camera_phase_changed` event. A camera that disconnected is
     * dropped, so nothing mistakes stale state for a live camera. `warmupRemainingS` is the
     * seconds a warm-up has left at the latest.
     */
    function updateCameraPhase(role: CameraRole, name: string, phase: CameraPhase, warmupRemainingS?: number | null) {
        const key = cameraKey(role, name)
        const now = Date.now()
        phaseEventAt.set(key, now)
        if (phase !== CAMERA_PHASES.WARMING_UP) {
            warmupEndsAt.value = withoutKey(warmupEndsAt.value, key)
        } else if (warmupRemainingS != null) {
            warmupEndsAt.value = {...warmupEndsAt.value, [key]: now + warmupRemainingS * 1000}
        }
        if (phase === CAMERA_PHASES.DISCONNECTED) {
            cameraPhase.value = withoutKey(cameraPhase.value, key)
        } else {
            cameraPhase.value = {...cameraPhase.value, [key]: phase}
        }
    }

    /** A disconnect names the camera only; whichever role it held, its phase is gone. */
    function forgetCamera(name: string) {
        for (const role of CAMERA_ROLE_VALUES) updateCameraPhase(role, name, CAMERA_PHASES.DISCONNECTED)
    }

    /**
     * Replace every phase with the server's `camera_phases` snapshot, sent when the event
     * socket connects and after it fell behind. Newer than anything held, so it wins outright.
     */
    function replaceCameraPhases(entries: CameraPhaseEntry[]) {
        const now = Date.now()
        for (const key of Object.keys(cameraPhase.value) as CameraKey[]) phaseEventAt.set(key, now)
        const phases: ByCamera<CameraPhase> = {}
        const warmups: ByCamera<number> = {}
        for (const entry of entries) {
            const key = cameraKey(entry.role, entry.name)
            phaseEventAt.set(key, now)
            if (entry.phase === CAMERA_PHASES.DISCONNECTED) continue
            phases[key] = entry.phase
            if (entry.warmup_remaining_s != null) warmups[key] = now + entry.warmup_remaining_s * 1000
        }
        cameraPhase.value = phases
        warmupEndsAt.value = warmups
    }

    /**
     * Take phases from a camera-list response, except for cameras an event has updated since
     * the request went out: the event is newer.
     */
    function seedCameraPhases(list: Camera[], requestedAt: number) {
        const stale = (key: CameraKey) => (phaseEventAt.get(key) ?? -Infinity) < requestedAt
        const phases: ByCamera<CameraPhase> = {}
        const warmups: ByCamera<number> = {}
        for (const [key, phase] of Object.entries(cameraPhase.value) as [CameraKey, CameraPhase][]) {
            if (!stale(key)) phases[key] = phase
        }
        for (const [key, endsAt] of Object.entries(warmupEndsAt.value) as [CameraKey, number][]) {
            if (!stale(key)) warmups[key] = endsAt
        }
        for (const camera of list) {
            const key = keyOf(camera)
            if (!key || !camera.connected || !camera.phase || !stale(key)) continue
            if (camera.phase === CAMERA_PHASES.DISCONNECTED) continue
            phases[key] = camera.phase
            if (camera.warmup_remaining_s != null) {
                warmups[key] = requestedAt + camera.warmup_remaining_s * 1000
            }
        }
        cameraPhase.value = phases
        warmupEndsAt.value = warmups
    }

    /** An asynchronously discovered camera, added once by id. */
    function addDiscoveredCamera(camera: Camera) {
        if (!cameras.value.some((c) => c.id === camera.id)) {
            cameras.value = [...cameras.value, camera]
        }
    }

    let listing: Promise<void> | null = null
    let relist = false
    let relistDiscovers = false

    /**
     * The list again for an event, one request at a time: asked during one, it reads once
     * more after it, since that answer may predate the event, enumerating if any of the
     * askers wanted that. `refreshCameras` logs a failure; an event has no caller to hand it to.
     */
    function refreshQuietly({discover = true}: {discover?: boolean} = {}) {
        relist = true
        relistDiscovers ||= discover
        listing ??= (async () => {
            while (relist) {
                const enumerate = relistDiscovers
                relist = false
                relistDiscovers = false
                await refreshCameras({discover: enumerate}).catch(() => {})
            }
            listing = null
        })()
        return listing
    }

    const handlers = {
        camera_status_updated(event) {
            updateCameraStatus(event.role, event.name, {
                temperature_c: event.temperature_c,
                cooler_power: event.cooler_power ?? null,
                cooler_on: event.cooler_on,
                dew_heater_on: event.dew_heater_on,
                target_temp_c: event.target_temp_c ?? null,
            })
        },
        camera_phase_changed(event) {
            updateCameraPhase(event.role, event.name, event.phase, event.warmup_remaining_s)
        },
        camera_phases(event) {
            replaceCameraPhases(event.cameras)
        },
        // Any client's connect, this page's included: the list is the only place a new
        // camera's id and role reach, so another tab once showed no guide camera at all.
        camera_connected: () => refreshQuietly(),
        camera_disconnected(event) {
            forgetCamera(event.name)
            void refreshQuietly()
        },
        camera_discovered(event) {
            addDiscoveredCamera(event.camera)
        },
    } satisfies EventHandlers

    /**
     * Subscribes to `stream` (`useEventStream()`); the caller's scope owns it. A sync lists
     * the cameras again, since a connect or disconnect may have been missed meanwhile; the
     * first only when nothing has listed them yet or is listing them. Without enumerating:
     * a sync follows every reconnect and lag of every page, and each enumeration opens
     * every idle QHY/ZWO device for seconds, mid-capture too.
     */
    function connectEvents(stream: EventStream) {
        onEvents(stream, handlers)
        resyncOn(stream, () => refreshQuietly({discover: false}), {skipFirst: () => listed || loading()})
    }

    return {
        cameras: readonly(cameras),
        cameraStatus: readonly(cameraStatus),
        cameraPhase: readonly(cameraPhase),
        warmupEndsAt: readonly(warmupEndsAt),
        selectedCameraId: readonly(selectedCameraId),
        // The selected camera's id, writable: the camera list selects by setting it.
        selection: selectedCameraId,
        selectedCamera,
        selectedCameraRole,
        mainCamera,
        guideCamera,
        hasGuideCamera,
        refreshCameras,
        updateCameraStatus,
        updateCameraPhase,
        replaceCameraPhases,
        addDiscoveredCamera,
        handlers,
        connectEvents,
    }
}
