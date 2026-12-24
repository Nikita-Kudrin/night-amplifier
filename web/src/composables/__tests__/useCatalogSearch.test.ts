import {describe, it, expect, vi, beforeEach, afterEach} from 'vitest'
import {getCatalogClass, messierLabel, useCatalogSearch as originalUseCatalogSearch} from '../useCatalogSearch'
import { mount } from '@vue/test-utils'
import type {VueWrapper} from '@vue/test-utils'
import {catalogEntry} from '../../test/fixtures'
import type {CatalogEntry} from '../api.types'

let currentApp: VueWrapper | null = null;
function useCatalogSearch() {
    let result!: ReturnType<typeof originalUseCatalogSearch>;
    currentApp = mount({
        setup() {
            result = originalUseCatalogSearch()
            return () => {}
        }
    })
    return result
}

vi.mock('../api', async (importOriginal) =>
    (await import('../../test/mockApi')).mockApi(await importOriginal(), {
        searchCatalog: vi.fn(),
    }))

import {searchCatalog} from '../api'

describe('getCatalogClass', () => {
    it('returns category-blue for Messier objects', () => {
        expect(getCatalogClass('messier')).toBe('category-blue')
        expect(getCatalogClass('Messier')).toBe('category-blue')
        expect(getCatalogClass('MESSIER')).toBe('category-blue')
    })

    it('returns category-orange for NGC objects', () => {
        expect(getCatalogClass('ngc')).toBe('category-orange')
        expect(getCatalogClass('NGC')).toBe('category-orange')
    })

    it('returns category-purple for IC objects', () => {
        expect(getCatalogClass('ic')).toBe('category-purple')
        expect(getCatalogClass('IC')).toBe('category-purple')
    })

    it('returns tone-muted for unknown types', () => {
        expect(getCatalogClass('unknown')).toBe('tone-muted')
        expect(getCatalogClass(undefined)).toBe('tone-muted')
        expect(getCatalogClass(null)).toBe('tone-muted')
    })
})

describe('messierLabel', () => {
    it('labels an object whose designation is from another catalog', () => {
        expect(messierLabel({designation: 'NGC 6121', messier: 'M4'})).toBe('M4')
    })

    it('adds nothing when the designation is already the Messier number', () => {
        expect(messierLabel({designation: 'M 40', messier: 'M40'})).toBeNull()
    })

    it('adds nothing for objects outside the Messier catalog', () => {
        expect(messierLabel({designation: 'NGC 6302'})).toBeNull()
    })
})

describe('useCatalogSearch', () => {
    beforeEach(() => {
        vi.useFakeTimers()
        vi.clearAllMocks()
    })

    afterEach(() => {
        vi.useRealTimers()
        if (currentApp) {
            currentApp.unmount()
            currentApp = null
        }
    })

    it('provides reactive search state', () => {
        const {searchQuery, searchResults, searching, showResults} = useCatalogSearch()
        expect(searchQuery.value).toBe('')
        expect(searchResults.value).toEqual([])
        expect(searching.value).toBe(false)
        expect(showResults.value).toBe(false)
    })

    it('does not search for queries shorter than 2 characters', async () => {
        const {searchQuery} = useCatalogSearch()
        searchQuery.value = 'M'
        await vi.runAllTimersAsync()
        expect(searchCatalog).not.toHaveBeenCalled()
    })

    it('searches after debounce delay', async () => {
        const mockResults = [catalogEntry({designation: 'M31', name: 'Andromeda Galaxy'})]
        vi.mocked(searchCatalog).mockResolvedValue(mockResults)

        const {searchQuery, searchResults, showResults} = useCatalogSearch()
        searchQuery.value = 'M31'

        // Should not have searched yet
        expect(searchCatalog).not.toHaveBeenCalled()

        // Fast forward past debounce delay
        await vi.runAllTimersAsync()

        expect(searchCatalog).toHaveBeenCalledWith('M31')
        expect(searchResults.value).toEqual(mockResults)
        expect(showResults.value).toBe(true)
    })

    it('sets searching to true during search', async () => {
        let resolveSearch!: (results: CatalogEntry[]) => void
        vi.mocked(searchCatalog).mockImplementation(
            () => new Promise((resolve) => {
                resolveSearch = resolve
            })
        )

        const {searchQuery, searching} = useCatalogSearch()
        searchQuery.value = 'M42'

        await vi.runAllTimersAsync()

        expect(searching.value).toBe(true)

        resolveSearch([])
        await vi.runAllTimersAsync()

        expect(searching.value).toBe(false)
    })

    it('clears results when clearSearch is called', async () => {
        const mockResults = [catalogEntry({designation: 'M31'})]
        vi.mocked(searchCatalog).mockResolvedValue(mockResults)

        const {searchQuery, searchResults, showResults, clearSearch} = useCatalogSearch()
        searchQuery.value = 'M31'
        await vi.runAllTimersAsync()

        expect(searchResults.value).toEqual(mockResults)
        expect(showResults.value).toBe(true)

        clearSearch()

        expect(searchResults.value).toEqual([])
        expect(showResults.value).toBe(false)
    })

    it('hideResults sets showResults to false', () => {
        const {showResults, hideResults} = useCatalogSearch()
        showResults.value = true
        hideResults()
        expect(showResults.value).toBe(false)
    })

    it('revealResults shows results if there are any', async () => {
        const mockResults = [catalogEntry({designation: 'M31'})]
        vi.mocked(searchCatalog).mockResolvedValue(mockResults)

        const {searchQuery, showResults, hideResults, revealResults} = useCatalogSearch()
        searchQuery.value = 'M31'
        await vi.runAllTimersAsync()

        hideResults()
        expect(showResults.value).toBe(false)

        revealResults()
        expect(showResults.value).toBe(true)
    })

    it('revealResults does nothing if no results', () => {
        const {showResults, revealResults} = useCatalogSearch()
        revealResults()
        expect(showResults.value).toBe(false)
    })

    it('handles search errors gracefully', async () => {
        vi.mocked(searchCatalog).mockRejectedValue(new Error('Network error'))

        const {searchQuery, searchResults, searching} = useCatalogSearch()
        searchQuery.value = 'M31'
        await vi.runAllTimersAsync()

        expect(searchResults.value).toEqual([])
        expect(searching.value).toBe(false)
    })

    it('searches a two-character query typed right after a one-character one', async () => {
        vi.mocked(searchCatalog).mockResolvedValue([catalogEntry({designation: 'NGC 6121', messier: 'M4'})])

        const {searchQuery, searchResults} = useCatalogSearch()
        searchQuery.value = 'M'
        await vi.runAllTimersAsync()
        searchQuery.value = 'M4'
        await vi.runAllTimersAsync()

        expect(searchCatalog).toHaveBeenCalledTimes(1)
        expect(searchCatalog).toHaveBeenCalledWith('M4')
        expect(searchResults.value).toEqual([catalogEntry({designation: 'NGC 6121', messier: 'M4'})])
    })

    it('searches a two-character query typed into a cleared field', async () => {
        vi.mocked(searchCatalog).mockResolvedValue([])

        const {searchQuery} = useCatalogSearch()
        searchQuery.value = 'M31'
        await vi.runAllTimersAsync()
        searchQuery.value = ''
        await vi.runAllTimersAsync()
        searchQuery.value = 'M4'
        await vi.runAllTimersAsync()

        expect(searchCatalog).toHaveBeenLastCalledWith('M4')
        expect(searchCatalog).toHaveBeenCalledTimes(2)
    })

    it('setQueryWithoutSearch shows the text without searching, and the next edit searches', async () => {
        vi.mocked(searchCatalog).mockResolvedValue([])

        const {searchQuery, setQueryWithoutSearch} = useCatalogSearch()
        setQueryWithoutSearch('NGC 6121')
        await vi.runAllTimersAsync()

        expect(searchQuery.value).toBe('NGC 6121')
        expect(searchCatalog).not.toHaveBeenCalled()

        searchQuery.value = 'NGC 612'
        await vi.runAllTimersAsync()
        expect(searchCatalog).toHaveBeenCalledWith('NGC 612')
    })

    it('setQueryWithoutSearch with the text already in the box does not swallow the next edit', async () => {
        vi.mocked(searchCatalog).mockResolvedValue([catalogEntry({designation: 'Mel 22', name: 'Pleiades'})])

        const {searchQuery, setQueryWithoutSearch} = useCatalogSearch()
        searchQuery.value = 'Pleiades'
        await vi.runAllTimersAsync()
        expect(searchCatalog).toHaveBeenCalledTimes(1)

        // Same value: Vue never runs the watcher for this assignment
        setQueryWithoutSearch('Pleiades')
        await vi.runAllTimersAsync()

        searchQuery.value = 'Pleiade'
        await vi.runAllTimersAsync()
        expect(searchCatalog).toHaveBeenCalledTimes(2)
        expect(searchCatalog).toHaveBeenLastCalledWith('Pleiade')
    })

    it('drops a response that arrives after the search was cleared', async () => {
        let resolveSearch!: (results: CatalogEntry[]) => void
        vi.mocked(searchCatalog).mockImplementation(() => new Promise((resolve) => {
            resolveSearch = resolve
        }))

        const {searchQuery, searchResults, showResults, searching, setQueryWithoutSearch} = useCatalogSearch()
        searchQuery.value = 'M31'
        await vi.runAllTimersAsync()
        expect(searching.value).toBe(true)

        setQueryWithoutSearch('Andromeda Galaxy')
        resolveSearch([catalogEntry({designation: 'NGC 224'})])
        await vi.runAllTimersAsync()

        expect(searchResults.value).toEqual([])
        expect(showResults.value).toBe(false)
        expect(searching.value).toBe(false)
    })

    it('drops an older response that arrives after a newer one', async () => {
        const pending: ((results: CatalogEntry[]) => void)[] = []
        vi.mocked(searchCatalog).mockImplementation(() => new Promise((resolve) => pending.push(resolve)))

        const {searchQuery, searchResults} = useCatalogSearch()
        searchQuery.value = 'M3'
        await vi.runAllTimersAsync()
        searchQuery.value = 'M31'
        await vi.runAllTimersAsync()

        pending[1]([catalogEntry({designation: 'NGC 224'})])
        await vi.runAllTimersAsync()
        pending[0]([catalogEntry({designation: 'NGC 5272'})])
        await vi.runAllTimersAsync()

        expect(searchResults.value).toEqual([catalogEntry({designation: 'NGC 224'})])
    })

    it('picking a target while a newer query is still debouncing sends nothing', async () => {
        vi.mocked(searchCatalog).mockResolvedValue([])

        const {searchQuery, setQueryWithoutSearch} = useCatalogSearch()
        searchQuery.value = 'M31'
        vi.advanceTimersByTime(100)
        setQueryWithoutSearch('Andromeda Galaxy')
        await vi.runAllTimersAsync()

        expect(searchCatalog).not.toHaveBeenCalled()
    })

    it('a suppression armed by a same-value pick does not skip that value later', async () => {
        vi.mocked(searchCatalog).mockResolvedValue([])

        const {searchQuery, setQueryWithoutSearch} = useCatalogSearch()
        searchQuery.value = 'Pleiades'
        await vi.runAllTimersAsync()
        // Same value: the watcher never runs, so the suppression stays armed
        setQueryWithoutSearch('Pleiades')
        searchQuery.value = ''
        await vi.runAllTimersAsync()
        searchQuery.value = 'Pleiades'
        await vi.runAllTimersAsync()

        expect(vi.mocked(searchCatalog).mock.calls.map(([query]) => query)).toEqual(['Pleiades', 'Pleiades'])
    })

    it('an error from a superseded request does not clear newer results', async () => {
        const pending: {resolve: (results: CatalogEntry[]) => void, reject: (error: Error) => void}[] = []
        vi.mocked(searchCatalog).mockImplementation(() => new Promise((resolve, reject) => pending.push({resolve, reject})))

        const {searchQuery, searchResults, searching} = useCatalogSearch()
        searchQuery.value = 'M3'
        await vi.runAllTimersAsync()
        searchQuery.value = 'M31'
        await vi.runAllTimersAsync()

        pending[1].resolve([catalogEntry({designation: 'NGC 224'})])
        await vi.runAllTimersAsync()
        pending[0].reject(new Error('late failure'))
        await vi.runAllTimersAsync()

        expect(searchResults.value).toEqual([catalogEntry({designation: 'NGC 224'})])
        expect(searching.value).toBe(false)
    })

    it('cancels pending search when query changes', async () => {
        vi.mocked(searchCatalog).mockResolvedValue([])

        const {searchQuery} = useCatalogSearch()
        searchQuery.value = 'M31'

        // Change query before debounce completes
        vi.advanceTimersByTime(100)
        searchQuery.value = 'M42'
        await vi.runAllTimersAsync()

        // Should only have searched once for M42
        expect(searchCatalog).toHaveBeenCalledTimes(1)
        expect(searchCatalog).toHaveBeenCalledWith('M42')
    })
})
