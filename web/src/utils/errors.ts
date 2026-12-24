/** What a failure says for itself, else `fallback`: a rejection need not be an `Error`, or say anything. */
export function errorMessage(error: unknown, fallback = 'An error occurred'): string {
    const message = typeof error === 'object' && error !== null && 'message' in error ? error.message : undefined
    return typeof message === 'string' && message ? message : fallback
}
