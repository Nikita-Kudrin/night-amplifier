/**
 * Where the server answers. REST calls go through `api.ts` under `API_BASE`; the sockets
 * and the viewer pages are named here so a route is spelled once.
 */
import type {CameraRole} from '../composables/api.types'

export const API_BASE = '/api'

export const WS = {
    STREAM: '/ws/stream',
    GUEST: '/ws/guest',
    EYEPIECE: '/ws/eyepiece',
    EVENTS: '/ws/events',
} as const

export const PAGES = {
    GUEST: '/guest',
    EYEPIECE: '/eyepiece',
} as const

/** The pages `EyepieceView` renders: `/guest` and `/eyepiece`. */
export function isEyepiecePage(path: string): boolean {
    return path === PAGES.GUEST || path === PAGES.EYEPIECE
}

/** `/`'s image socket for one camera; the source is fixed per socket. */
export function liveStreamEndpoint(source: CameraRole): string {
    return source === 'guide' ? `${WS.STREAM}?source=guide` : WS.STREAM
}

/** The socket a viewer page shows: lossless on `/eyepiece`, JPEG on `/guest`. */
export function eyepieceStreamEndpoint(path: string): string {
    return path === PAGES.EYEPIECE ? WS.EYEPIECE : WS.GUEST
}
