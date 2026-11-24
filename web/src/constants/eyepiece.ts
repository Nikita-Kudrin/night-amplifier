/** The viewer pages (`/guest`, `/eyepiece`): their tone controls, stream size and zoom. */
import type {EyepieceStreamResolution} from '../composables/api.types'
import {PREVIEW_RESOLUTION_OPTIONS} from './imageQuality'
import {serverDefault, serverLimits} from './serverSettings'
import type {Option} from './tables'

/** Black level (`eyepiece.intensity`), which the renderer clamps where it reads it. */
export const BLACK_LEVEL_LIMITS = {
    min: 0.0,
    max: 1.0,
    step: 0.05,
    default: serverDefault('eyepiece.intensity'),
} as const

/**
 * The darkening half is anchored to the sky, so its reach is only meaningful against
 * where the sky actually renders: the server stops it where the spatial darkening
 * saturates (`BLACK_FLOOR_RANGE`). The lifting half stops at 15%, short of the server's.
 */
export const BLACK_FLOOR_LIMITS = serverLimits('eyepiece.black_floor', {max: 0.15, step: 0.005})

/**
 * The one RGB8+LZ4 size every client of `/eyepiece` receives. No 1080p: the
 * server's `EyepieceStreamResolution` refuses it.
 */
export const EYEPIECE_STREAM_RESOLUTION_OPTIONS = PREVIEW_RESOLUTION_OPTIONS.filter(
    (opt): opt is Exclude<typeof opt, {value: 'hd1080'}> => opt.value !== 'hd1080'
) satisfies readonly Option<EyepieceStreamResolution>[]

// `/guest` zooms up to 2x and never out past the screen; `/eyepiece` does not zoom.
export const EYEPIECE_ZOOM = {
    max: 2,
    wheelSensitivity: 0.001,
}
