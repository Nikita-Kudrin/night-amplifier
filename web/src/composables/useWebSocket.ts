import {ref, toValue} from 'vue'
import type {MaybeRefOrGetter} from 'vue'
import {tryOnScopeDispose} from './lifecycle'
import {WS_RECONNECT} from '../constants'
import {errorMessage} from '../utils/errors'

/** Sent closing a socket that answered nothing for its liveness window: `CLOSE_UNRESPONSIVE` on the server. */
export const WS_CLOSE_UNRESPONSIVE = 4000
const UNRESPONSIVE_REASON = 'No answer to ping'

/** What a browser socket hands `onmessage`: text, or binary as a `Blob` (the default `binaryType`) or `ArrayBuffer`. */
export type SocketData = ArrayBuffer | Blob | string

/** A socket's end: the browser's `CloseEvent`, or the one `dropDead` reports for a socket it gave up on. */
export type SocketClose = Pick<CloseEvent, 'code' | 'reason'>

export interface WebSocketOptions<Data extends SocketData = SocketData> {
    autoConnect?: boolean
    reconnect?: boolean
    reconnectInterval?: number
    maxReconnectInterval?: number
    /** May return a promise: a rejection is logged, as nobody else awaits it. */
    onMessage?: ((event: MessageEvent<Data>) => unknown) | null
    onOpen?: (() => void) | null
    onClose?: ((event: SocketClose) => void) | null
    onError?: ((event: Event) => void) | null
    livenessTimeout?: number | null
    /** How binary messages arrive; the browser's default is `blob`. */
    binaryType?: BinaryType
}

/**
 * WebSocket connection manager composable
 * @param path - WebSocket path (e.g., '/ws/events')
 * @param options - Connection options. `Data` narrows what `onMessage` is handed, for a
 *   socket the server only ever sends text on.
 * @returns WebSocket state and methods
 */
export function useWebSocket<Data extends SocketData = SocketData>(
    path: MaybeRefOrGetter<string>,
    options: WebSocketOptions<Data> = {},
) {
    const {
        autoConnect = true,
        reconnect = true,
        reconnectInterval = WS_RECONNECT.interval,
        maxReconnectInterval = WS_RECONNECT.maxInterval,
        onMessage = null,
        onOpen = null,
        onClose = null,
        onError = null,
        // How long a pinged socket may answer nothing before it is dropped as dead; `null`
        // never drops one. Any message answers, so a socket whose single message takes
        // longer to arrive than this — a big frame on weak Wi-Fi — needs a longer window.
        livenessTimeout = 2 * WS_RECONNECT.pingInterval,
        binaryType,
    } = options

    const connected = ref(false)
    const error = ref<string | null>(null)
    const reconnectAttempts = ref(0)

    let ws: WebSocket | null = null
    let reconnectTimer: ReturnType<typeof setTimeout> | undefined
    let pingTimer: ReturnType<typeof setInterval> | undefined
    let livenessTimer: ReturnType<typeof setTimeout> | undefined

    /**
     * Get the WebSocket URL
     */
    function getUrl() {
        const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:'
        const host = window.location.host
        // Resolved per connect, not captured once: the live view swaps between the
        // imaging and guide sources on one socket by changing this.
        return `${protocol}//${host}${toValue(path)}`
    }

    /**
     * Connect to WebSocket
     */
    function connect() {
        if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) {
            return
        }

        error.value = null

        try {
            // Held locally as well as in `ws` so every handler below can tell whether it
            // still speaks for the current connection. Without that, the socket closed by
            // `disconnect()` — or by the live view swapping camera sources — fires
            // `onclose` after its replacement is already open, and schedules a reconnect
            // that opens a second socket nobody asked for. Harmless while retries were
            // capped at ten; not once they are unbounded.
            const socket = new WebSocket(getUrl())
            if (binaryType) socket.binaryType = binaryType
            ws = socket

            socket.onopen = () => {
                if (ws !== socket) return
                connected.value = true
                reconnectAttempts.value = 0
                startPing()
                onOpen?.()
            }

            socket.onclose = (event) => {
                if (ws !== socket) return
                lost(event)
            }

            socket.onerror = (event) => {
                if (ws !== socket) return
                error.value = 'WebSocket error'
                onError?.(event)
            }

            socket.onmessage = (event: MessageEvent<Data>) => {
                if (ws !== socket) return
                clearTimeout(livenessTimer)
                livenessTimer = undefined
                if (event.data === 'pong') {
                    return // Ignore ping responses
                }
                const handled: unknown = onMessage?.(event)
                if (handled instanceof Promise) handled.catch((e: unknown) => console.error('Socket message handler failed:', e))
            }
        } catch (e) {
            error.value = errorMessage(e)
            if (reconnect) {
                scheduleReconnect()
            }
        }
    }

    /** The current socket is gone: tell the caller, and reconnect if asked to. */
    function lost(event: SocketClose) {
        connected.value = false
        stopPing()
        onClose?.(event)
        if (reconnect) {
            scheduleReconnect()
        }
    }

    /**
     * A socket whose peer vanished (a server host asleep, a Wi-Fi handover) can stay OPEN
     * for minutes before the browser notices, and the page sits on stale state. Unanswered
     * for `livenessTimeout`, it is dropped as dead and replaced, and the new socket syncs.
     * The close code tells the server why, which logs it with the frame that was in flight.
     */
    function dropDead() {
        const socket = ws
        // Cleared first, so the late `onclose` of the abandoned socket is ignored.
        ws = null
        socket?.close(WS_CLOSE_UNRESPONSIVE, UNRESPONSIVE_REASON)
        lost({code: WS_CLOSE_UNRESPONSIVE, reason: UNRESPONSIVE_REASON})
    }

    /**
     * Disconnect from WebSocket
     */
    function disconnect() {
        clearTimeout(reconnectTimer)
        stopPing()

        if (ws) {
            const socket = ws
            // Cleared before closing, so the socket's own `onclose` sees itself
            // superseded and does not schedule a reconnect against a deliberate close.
            ws = null
            socket.close()
        }

        connected.value = false
    }

    /**
     * Send a message
     * @param data - Data to send
     * @returns Whether the socket was open and the data went out.
     *   Callers that have to know a message arrived — the viewport report, whose
     *   loss silently pins a stream to the server's smallest tier — must check
     *   this rather than assume a call is a delivery.
     */
    function send(data: SocketData): boolean {
        if (!ws || ws.readyState !== WebSocket.OPEN) {
            return false
        }
        ws.send(data)
        return true
    }

    /**
     * Delay before retry `attempt` (1-based): doubles from `reconnectInterval` up to a
     * `maxReconnectInterval` ceiling.
     */
    function backoffDelay(attempt: number) {
        return Math.min(reconnectInterval * 2 ** (attempt - 1), maxReconnectInterval)
    }

    /**
     * Schedule a reconnection attempt. Never gives up.
     *
     * The attempt count used to be capped: a client unreachable for thirty seconds stayed
     * dead until reloaded — no keyboard to do that on the kiosk running `/eyepiece`,
     * so a restarted server left it black till morning. The backoff ceiling (not a cap) is
     * what keeps a server down till morning from being polled every second instead.
     */
    function scheduleReconnect() {
        clearTimeout(reconnectTimer)
        reconnectAttempts.value++
        reconnectTimer = setTimeout(connect, backoffDelay(reconnectAttempts.value))
    }

    /**
     * Start ping interval to keep connection alive
     */
    function startPing() {
        stopPing()
        pingTimer = setInterval(() => {
            if (!send('ping') || livenessTimeout == null) return
            livenessTimer ??= setTimeout(dropDead, livenessTimeout)
        }, WS_RECONNECT.pingInterval)
    }

    /**
     * Stop ping interval
     */
    function stopPing() {
        clearInterval(pingTimer)
        clearTimeout(livenessTimer)
        livenessTimer = undefined
    }

    // Auto-connect if enabled
    if (autoConnect) {
        connect()
    }

    tryOnScopeDispose(disconnect)

    return {
        connected,
        error,
        reconnectAttempts,
        connect,
        disconnect,
        send,
    }
}

export type WebSocketConnection = ReturnType<typeof useWebSocket>
